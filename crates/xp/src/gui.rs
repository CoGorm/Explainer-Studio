//! Starting the background server and opening the player in a browser app window.

use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use xp_core::Locations;

pub const DEFAULT_PORT: u16 = 7420;
const HOST: &str = "127.0.0.1";

/// Browsers tried in order (after `$XP_BROWSER`); all accept `--app=URL`.
const BROWSERS: &[&str] = &[
    "google-chrome",
    "google-chrome-stable",
    "chromium",
    "chromium-browser",
    "brave-browser",
    "microsoft-edge",
];

/// Player URL: the library (`/#/`) or a package (`/#/play/<slug>`).
pub fn player_url(port: u16, slug: Option<&str>) -> String {
    match slug {
        Some(s) => format!("http://{HOST}:{port}/#/play/{s}"),
        None => format!("http://{HOST}:{port}/#/"),
    }
}

/// Make sure a server runs on `port`, then open the GUI.
pub fn open(locs: &Locations, port: u16, slug: Option<&str>) -> Result<()> {
    ensure_server(locs, port)?;
    let url = player_url(port, slug);
    open_browser(&url)?;
    println!("{url}");
    Ok(())
}

/// Start `xp serve` detached if nothing answers on `port`, and wait up to 5 s for it.
pub fn ensure_server(locs: &Locations, port: u16) -> Result<()> {
    if xp_serve::is_running(HOST, port) {
        return Ok(());
    }
    let log = log_path(locs);
    let out = std::fs::File::create(&log).with_context(|| format!("creating {}", log.display()))?;
    let err = out.try_clone()?;
    let exe = std::env::current_exe().context("locating the xp binary")?;
    let mut cmd = Command::new(exe);
    cmd.args(["serve", "--port", &port.to_string(), "--host", HOST])
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(err);
    detach(&mut cmd);
    cmd.spawn().context("starting xp serve")?;
    eprintln!("started xp serve on port {port} (log: {})", log.display());
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if xp_serve::is_running(HOST, port) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    bail!("xp serve did not come up on port {port} within 5 s; see {}", log.display())
}

fn log_path(locs: &Locations) -> PathBuf {
    let dir = locs.workspace.join(".xp");
    if locs.workspace.is_dir() && std::fs::create_dir_all(&dir).is_ok() {
        dir.join("serve.log")
    } else {
        std::env::temp_dir().join("xp-serve.log")
    }
}

/// Run the child in its own process group so it outlives this command and its Ctrl-C.
fn detach(cmd: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    #[cfg(not(unix))]
    let _ = cmd;
}

/// Open `url` in a Chromium-family app window, falling back to the system opener.
pub fn open_browser(url: &str) -> Result<()> {
    let from_env = std::env::var("XP_BROWSER").ok().filter(|s| !s.trim().is_empty());
    let candidates = from_env.iter().map(String::as_str).chain(BROWSERS.iter().copied());
    for b in candidates {
        let Some(path) = find_program(b) else { continue };
        let mut cmd = Command::new(path);
        cmd.arg(format!("--app={url}"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        detach(&mut cmd);
        if cmd.spawn().is_ok() {
            return Ok(());
        }
    }
    let opener = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    let mut cmd = Command::new(opener);
    cmd.arg(url).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    detach(&mut cmd);
    cmd.spawn()
        .map(drop)
        .with_context(|| format!("no Chromium-family browser found and {opener} failed; open {url} yourself"))
}

/// Find a program by name (or path) on `$PATH`.
pub fn find_program(name: &str) -> Option<PathBuf> {
    let p = Path::new(name);
    if p.components().count() > 1 {
        return p.is_file().then(|| p.to_path_buf());
    }
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|d| d.join(name))
        .find(|c| c.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls() {
        assert_eq!(player_url(7420, None), "http://127.0.0.1:7420/#/");
        assert_eq!(player_url(8000, Some("tcp")), "http://127.0.0.1:8000/#/play/tcp");
    }
}
