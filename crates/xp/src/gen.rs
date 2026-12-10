//! `xp gen`: run the `/explainer` skill headless through `claude -p` and show progress.

use crate::Quality;
use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, ExitCode, Stdio};
use xp_core::claude::{describe, tool_result_texts, ALLOWED_TOOLS};
use xp_core::progress::signal_lines;
use xp_core::Locations;


/// Arguments for `claude` (never `--bare`: the skill and agents must load).
pub fn claude_args(topic: &str, quality: Quality) -> Vec<String> {
    vec![
        "-p".into(),
        format!("/explainer --quality {} {topic}", quality.as_str()),
        "--permission-mode".into(),
        "acceptEdits".into(),
        "--allowedTools".into(),
        ALLOWED_TOOLS.into(),
        "--output-format".into(),
        "stream-json".into(),
        "--verbose".into(),
    ]
}

/// Quote an argument for display as a POSIX shell word.
fn shell_quote(s: &str) -> String {
    if !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_./=:,".contains(c)) {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

pub fn run(locs: &Locations, topic: &str, quality: Quality, dry_run: bool) -> Result<ExitCode> {
    let args = claude_args(topic, quality);
    let cwd = match &locs.root {
        Some(r) => r.clone(),
        None => {
            if !dry_run {
                eprintln!("warning: repo root not found (set XP_ROOT); running in the current directory");
            }
            std::env::current_dir()?
        }
    };
    if dry_run {
        let cmd: Vec<String> = std::iter::once("claude".to_string())
            .chain(args.iter().map(|a| shell_quote(a)))
            .collect();
        println!("cd {} && {}", shell_quote(&cwd.to_string_lossy()), cmd.join(" "));
        return Ok(ExitCode::SUCCESS);
    }
    let mut child = Command::new("claude")
        .args(&args)
        .current_dir(&cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .context("starting `claude` (is Claude Code installed and on PATH?)")?;
    let stdout = child.stdout.take().context("no stdout from claude")?;
    let mut final_result = None;
    for line in BufReader::new(stdout).lines() {
        let line = line?;
        let Ok(ev) = serde_json::from_str::<Value>(&line) else {
            if !line.trim().is_empty() {
                println!("{line}");
            }
            continue;
        };
        for l in describe(&ev) {
            println!("{l}");
        }
        // Re-print progress and slug lines from tool results (e.g. `xp progress`) for the job runner.
        for text in tool_result_texts(&ev) {
            for l in signal_lines(&text) {
                println!("{l}");
            }
        }
        if ev["type"] == "result" {
            final_result = Some(ev);
        }
    }
    let status = child.wait()?;
    if let Some(res) = final_result {
        if let Err(e) = record_run(locs, topic, quality, &res) {
            eprintln!("warning: could not record usage: {e:#}");
        }
    }
    Ok(if status.success() { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}

/// Append the run's usage to `workspace/.xp/runs.jsonl`.
fn record_run(locs: &Locations, topic: &str, quality: Quality, res: &Value) -> Result<()> {
    let dir = locs.workspace.join(".xp");
    std::fs::create_dir_all(&dir)?;
    let time = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let rec = json!({
        "time": time,
        "topic": topic,
        "quality": quality.as_str(),
        "sessionId": res["session_id"],
        "isError": res["is_error"],
        "subtype": res["subtype"],
        "durationMs": res["duration_ms"],
        "numTurns": res["num_turns"],
        "totalCostUsd": res["total_cost_usd"],
        "usage": res["usage"],
    });
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("runs.jsonl"))?;
    writeln!(f, "{rec}")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_never_bare() {
        let a = claude_args("how TCP works", Quality::Best);
        assert_eq!(a[1], "/explainer --quality best how TCP works");
        assert!(!a.iter().any(|x| x == "--bare"));
        assert!(a.contains(&"stream-json".to_string()));
    }

    #[test]
    fn reprints_signals() {
        let ev = json!({"type":"user","message":{"content":[
            {"type":"tool_result","content":"slug: tcp\nXP-PROGRESS {\"stage\":\"Researching\"}\nother"}]}});
        let lines: Vec<String> = tool_result_texts(&ev).iter().flat_map(|t| signal_lines(t)).collect();
        assert_eq!(lines, vec!["slug: tcp", "XP-PROGRESS {\"stage\":\"Researching\"}"]);
    }

    #[test]
    fn quoting() {
        assert_eq!(shell_quote("acceptEdits"), "acceptEdits");
        assert_eq!(shell_quote("it's"), "'it'\\''s'");
    }
}
