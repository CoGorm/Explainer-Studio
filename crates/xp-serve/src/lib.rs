//! xp-serve: local HTTP server (API, SSE, embedded player and runtime).
//!
//! PUBLIC API CONTRACT (the CLI depends on exactly these items; keep the signatures).

mod api;
mod files;
mod jobs;
mod server;
mod store;
pub mod watch;

pub use files::{content_type, safe_rel};
pub use jobs::{Job, JobState};
pub use server::{legacy_csp, router, stage_csp, AppState};
pub use store::ServerEvent;

use anyhow::Context;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct ServeOptions {
    pub host: String,
    pub port: u16,
    pub library: PathBuf,
    /// Also serve packages from the workspace (workspace wins on slug clash).
    pub workspace: Option<PathBuf>,
    /// Serve web/ from disk instead of the embedded copy (development, hot edits).
    pub web_dir: Option<PathBuf>,
    /// Repo root (`Locations.root`): working directory for jobs, and `tts/lexicon.json`.
    pub root: Option<PathBuf>,
    /// Where `gui.json` lives. Default: `$XP_CONFIG_DIR`, else `~/.config/explainers`.
    pub config_dir: Option<PathBuf>,
    /// Program for gen/build/publish jobs. Default: `$XP_JOB_EXE`, else this executable.
    #[doc(hidden)]
    pub xp_exe: Option<PathBuf>,
    /// Program for revise jobs. Default: `$XP_CLAUDE_EXE`, else `claude`.
    #[doc(hidden)]
    pub claude_exe: Option<PathBuf>,
}

impl Default for ServeOptions {
    fn default() -> Self {
        ServeOptions {
            host: "127.0.0.1".into(),
            port: 7420,
            library: PathBuf::from("library"),
            workspace: None,
            web_dir: None,
            root: None,
            config_dir: None,
            xp_exe: None,
            claude_exe: None,
        }
    }
}

/// Run the server until Ctrl-C. Prints the URL on startup.
pub async fn serve(opts: ServeOptions) -> anyhow::Result<()> {
    std::fs::create_dir_all(&opts.library)
        .with_context(|| format!("creating library {}", opts.library.display()))?;
    if let Some(w) = &opts.workspace {
        std::fs::create_dir_all(w).with_context(|| format!("creating workspace {}", w.display()))?;
    }

    let addr = host_port(&opts.host, opts.port);
    let listener = match tokio::net::TcpListener::bind((opts.host.as_str(), opts.port)).await {
        Ok(l) => l,
        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => anyhow::bail!(
            "cannot listen on {addr}: the port is already in use. Another xp server may be running \
             (`xp gui` reuses an existing server); otherwise choose another port with --port."
        ),
        Err(e) => return Err(anyhow::anyhow!(e).context(format!("cannot listen on {addr}"))),
    };

    let (shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(false);
    let state = AppState::with_shutdown(&opts, shutdown_rx);
    state.start_jobs();
    let mut roots = vec![opts.library.clone()];
    roots.extend(opts.workspace.clone());
    let _watch = match watch::start(&roots, state.events()) {
        Ok(h) => Some(h),
        Err(e) => {
            eprintln!("warning: file watching disabled: {e:#}");
            None
        }
    };

    println!(
        "xp serving http://{addr}  (library: {}, workspace: {})",
        opts.library.display(),
        opts.workspace.as_ref().map(|w| w.display().to_string()).unwrap_or_else(|| "off".into())
    );

    let app = router(state);
    let signal = async move {
        let _ = tokio::signal::ctrl_c().await;
        let _ = shutdown_tx.send(true);
    };
    let server = axum::serve(listener, app).with_graceful_shutdown(signal);
    server.await.context("server error")?;
    Ok(())
}

/// `host:port`, bracketing IPv6 literals.
pub(crate) fn host_port(host: &str, port: u16) -> String {
    if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

/// True if an xp server answers GET /api/health on this port.
pub fn is_running(host: &str, port: u16) -> bool {
    use std::io::{Read, Write};
    use std::net::{TcpStream, ToSocketAddrs};
    let timeout = Duration::from_millis(300);
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let Ok(addrs) = (host, port).to_socket_addrs() else { return false };
    for addr in addrs {
        let Ok(mut s) = TcpStream::connect_timeout(&addr, timeout) else { continue };
        let _ = s.set_read_timeout(Some(timeout));
        let _ = s.set_write_timeout(Some(timeout));
        let req = format!(
            "GET /api/health HTTP/1.0\r\nHost: {}\r\nConnection: close\r\n\r\n",
            host_port(host, port)
        );
        if s.write_all(req.as_bytes()).is_err() {
            continue;
        }
        let mut buf = Vec::new();
        let mut chunk = [0u8; 1024];
        while buf.len() < 16 * 1024 {
            match s.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(n) => buf.extend_from_slice(&chunk[..n]),
            }
        }
        if String::from_utf8_lossy(&buf).contains("\"ok\":true") {
            return true;
        }
    }
    false
}
