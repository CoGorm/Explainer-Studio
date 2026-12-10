//! Client for TTS sidecars speaking the JSON-lines protocol (tts/protocol.md).

use crate::engine::EngineDir;
use anyhow::{anyhow, bail, Context, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::Duration;

fn env_secs(name: &str, default: u64) -> Duration {
    Duration::from_secs(std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(default))
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hello {
    pub op: String,
    pub protocol: u32,
    pub engine: String,
    pub backend: String,
    pub sample_rate: u32,
}

#[derive(Debug, Clone)]
pub struct SynthResult {
    pub id: String,
    pub ok: bool,
    pub seconds: f64,
    pub error: Option<String>,
}

/// The command used to start a sidecar for an engine and backend.
pub fn sidecar_command(engine: &EngineDir, backend: &str) -> Result<Command> {
    let bc = engine.config.backend_config(backend);
    if bc.runtime.as_deref() == Some("ggml") && bc.binary.is_none() {
        bail!("engine '{}' backend '{backend}' has runtime ggml but no binary", engine.config.name);
    }
    let mut cmd = if let Some(bin) = bc.binary.as_deref() {
        let local = engine.dir.join(bin);
        let prog: PathBuf = if local.is_file() {
            local
        } else if let Some(p) = crate::util::which(bin) {
            p
        } else {
            bail!(
                "engine '{}' backend '{backend}' needs the binary '{bin}' (not in {} or on PATH); \
                 see {}/README.md",
                engine.config.name,
                engine.dir.display(),
                engine.dir.display()
            );
        };
        let mut c = Command::new(prog);
        c.args(&bc.args);
        c
    } else {
        let mut c = Command::new("uv");
        c.arg("run").arg("--project").arg(&engine.dir);
        if let Some(extra) = &bc.extra {
            c.arg("--extra").arg(extra);
        }
        c.arg("xp-tts");
        c
    };
    cmd.current_dir(&engine.dir);
    cmd.envs(&bc.env);
    cmd.env("XP_TTS_BACKEND", backend);
    if let Some(d) = &bc.dtype {
        cmd.env("XP_TTS_DTYPE", d);
    }
    cmd.env("XP_CACHE", crate::util::cache_dir());
    Ok(cmd)
}

pub struct Sidecar {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<std::io::Result<String>>,
    pub hello: Hello,
}

impl Sidecar {
    pub fn start(engine: &EngineDir, backend: &str) -> Result<Self> {
        let cmd = sidecar_command(engine, backend)?;
        Self::spawn(cmd, &engine.config.name)
    }

    pub fn spawn(mut cmd: Command, name: &str) -> Result<Self> {
        cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit());
        let mut child = cmd
            .spawn()
            .with_context(|| format!("starting TTS sidecar for '{name}' ({cmd:?}); is uv installed?"))?;
        let stdout = child.stdout.take().context("sidecar stdout")?;
        let stdin = child.stdin.take();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let stop = line.is_err();
                if tx.send(line).is_err() || stop {
                    break;
                }
            }
        });
        let mut sc = Sidecar {
            child,
            stdin,
            lines: rx,
            hello: Hello { op: String::new(), protocol: 0, engine: String::new(), backend: String::new(), sample_rate: 0 },
        };
        // First run may install the environment and download models: be generous.
        let v = sc
            .recv(env_secs("XP_TTS_HELLO_TIMEOUT", 1800))
            .with_context(|| format!("waiting for hello from the '{name}' sidecar"))?;
        let hello: Hello = serde_json::from_value(v.clone())
            .map_err(|e| anyhow!("bad hello from '{name}' sidecar: {e}: {v}"))?;
        if hello.op != "hello" {
            bail!("expected hello from '{name}' sidecar, got {v}");
        }
        if hello.protocol != 1 {
            bail!("'{name}' sidecar speaks protocol {}, xp speaks 1", hello.protocol);
        }
        sc.hello = hello;
        Ok(sc)
    }

    fn recv(&mut self, timeout: Duration) -> Result<Value> {
        loop {
            match self.lines.recv_timeout(timeout) {
                Ok(Ok(line)) => {
                    let line = line.trim();
                    if line.is_empty() {
                        continue;
                    }
                    return serde_json::from_str(line)
                        .map_err(|e| anyhow!("sidecar wrote a non-protocol line ({e}): {line}"));
                }
                Ok(Err(e)) => bail!("reading sidecar stdout: {e}"),
                Err(RecvTimeoutError::Timeout) => {
                    let _ = self.child.kill();
                    bail!("sidecar timed out after {}s", timeout.as_secs())
                }
                Err(RecvTimeoutError::Disconnected) => {
                    let status = self.child.wait().ok();
                    bail!(
                        "sidecar exited{} (see its log above)",
                        status.map(|s| format!(" with {s}")).unwrap_or_default()
                    )
                }
            }
        }
    }

    pub fn send(&mut self, req: &Value) -> Result<()> {
        let stdin = self.stdin.as_mut().context("sidecar stdin closed")?;
        let mut line = serde_json::to_string(req)?;
        line.push('\n');
        stdin.write_all(line.as_bytes()).context("writing to sidecar")?;
        stdin.flush()?;
        Ok(())
    }

    pub fn synth_request(id: &str, text: &str, voice: &str, pace: f64, out: &Path) -> Value {
        json!({"op": "synth", "id": id, "text": text, "voice": voice, "pace": pace, "out": out})
    }

    /// Read the next synth response.
    pub fn recv_synth(&mut self) -> Result<SynthResult> {
        let v = self.recv(env_secs("XP_TTS_SYNTH_TIMEOUT", 900))?;
        Ok(SynthResult {
            id: v.get("id").and_then(Value::as_str).unwrap_or_default().to_string(),
            ok: v.get("ok").and_then(Value::as_bool).unwrap_or(false),
            seconds: v.get("seconds").and_then(Value::as_f64).unwrap_or(0.0),
            error: v.get("error").and_then(Value::as_str).map(str::to_string),
        })
    }

    /// Synthesize one clip (request then response).
    pub fn synth(&mut self, id: &str, text: &str, voice: &str, pace: f64, out: &Path) -> Result<SynthResult> {
        self.send(&Self::synth_request(id, text, voice, pace, out))?;
        self.recv_synth()
    }

    pub fn voices(&mut self) -> Result<Vec<String>> {
        self.send(&json!({"op": "voices"}))?;
        let v = self.recv(Duration::from_secs(120))?;
        if v.get("ok").and_then(Value::as_bool) != Some(true) {
            bail!("voices failed: {v}");
        }
        Ok(serde_json::from_value(v.get("voices").cloned().unwrap_or(Value::Null))?)
    }

    /// Send quit and wait for a clean exit (kill after a grace period).
    pub fn quit(mut self) -> Result<()> {
        self.shutdown()
    }

    fn shutdown(&mut self) -> Result<()> {
        if self.stdin.is_some() {
            let _ = self.send(&json!({"op": "quit"}));
            self.stdin = None; // close stdin: EOF also ends the loop
        }
        for _ in 0..500 {
            if let Some(st) = self.child.try_wait()? {
                if !st.success() {
                    bail!("sidecar exited with {st}");
                }
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        Ok(())
    }
}

impl Drop for Sidecar {
    fn drop(&mut self) {
        if let Ok(None) = self.child.try_wait() {
            let _ = self.shutdown();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::EngineConfig;

    fn engine(toml: &str) -> EngineDir {
        EngineDir { dir: PathBuf::from("/tmp/eng"), config: EngineConfig::parse(toml).unwrap() }
    }

    fn args(c: &Command) -> Vec<String> {
        c.get_args().map(|a| a.to_string_lossy().into_owned()).collect()
    }

    #[test]
    fn command_includes_extra_and_env() {
        let e = engine(
            "name='q'\ndefault_voice='v'\nbackends=['rocm','cpu']\n[backend.rocm]\nextra='rocm'\ndtype='bf16'\nenv={MIOPEN_FIND_MODE='FAST'}\n[backend.cpu]\n",
        );
        let c = sidecar_command(&e, "rocm").unwrap();
        assert_eq!(c.get_program(), "uv");
        assert_eq!(args(&c), ["run", "--project", "/tmp/eng", "--extra", "rocm", "xp-tts"]);
        let envs: Vec<(String, String)> = c
            .get_envs()
            .filter_map(|(k, v)| Some((k.to_string_lossy().into_owned(), v?.to_string_lossy().into_owned())))
            .collect();
        assert!(envs.contains(&("XP_TTS_BACKEND".into(), "rocm".into())));
        assert!(envs.contains(&("MIOPEN_FIND_MODE".into(), "FAST".into())));
        assert!(envs.contains(&("XP_TTS_DTYPE".into(), "bf16".into())));
        assert_eq!(c.get_current_dir(), Some(Path::new("/tmp/eng")));
        let c = sidecar_command(&e, "cpu").unwrap();
        assert_eq!(args(&c), ["run", "--project", "/tmp/eng", "xp-tts"]);
    }

    #[test]
    fn ggml_binary_must_exist() {
        let e = engine(
            "name='q'\ndefault_voice='v'\nbackends=['vulkan']\n[backend.vulkan]\nruntime='ggml'\nbinary='definitely-not-here-xp'\n",
        );
        assert!(sidecar_command(&e, "vulkan").is_err());
    }

    /// A fake sidecar in POSIX sh exercising the client end to end.
    #[cfg(unix)]
    #[test]
    fn talks_protocol() {
        let script = r#"
echo '{"op":"hello","protocol":1,"engine":"fake","backend":"cpu","sampleRate":24000}'
echo 'log line' >&2
while IFS= read -r line; do
  case "$line" in
    *'"op":"quit"'*) exit 0 ;;
    *'"op":"voices"'*) echo '{"ok":true,"voices":["a","b"]}' ;;
    *'"id":"bad"'*) echo '{"id":"bad","ok":false,"error":"nope"}' ;;
    *) echo '{"id":"x","ok":true,"seconds":1.25}' ;;
  esac
done
"#;
        let mut cmd = Command::new("sh");
        cmd.arg("-c").arg(script);
        let mut sc = Sidecar::spawn(cmd, "fake").unwrap();
        assert_eq!(sc.hello.sample_rate, 24000);
        assert_eq!(sc.voices().unwrap(), ["a", "b"]);
        let r = sc.synth("x", "hi", "v", 1.0, Path::new("/tmp/x.wav")).unwrap();
        assert!(r.ok);
        assert_eq!(r.seconds, 1.25);
        let r = sc.synth("bad", "hi", "v", 1.0, Path::new("/tmp/x.wav")).unwrap();
        assert!(!r.ok);
        assert_eq!(r.error.as_deref(), Some("nope"));
        sc.quit().unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn reports_early_exit() {
        let mut cmd = Command::new("sh");
        cmd.arg("-c").arg("echo boom >&2; exit 3");
        let err = Sidecar::spawn(cmd, "fake").err().unwrap();
        assert!(format!("{err:#}").contains("exited"), "{err:#}");
    }
}
