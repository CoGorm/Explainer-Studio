//! Router, state and handlers.

use crate::api;
use crate::files::{self, status, WebSource};
use crate::jobs::Jobs;
use crate::store::{ServerEvent, Store};
use crate::ServeOptions;
use axum::extract::{Path as UrlPath, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::Next;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post, put};
use axum::{Json, Router};
use futures_util::StreamExt;
use std::convert::Infallible;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{broadcast, watch};
use serde::Serialize;
use xp_core::{list_packages, read_manifest, Package, PackageSummary};

/// Shared server state. Cheap to clone.
#[derive(Clone)]
pub struct AppState {
    inner: Arc<Inner>,
}

struct Inner {
    store: Arc<Store>,
    jobs: Jobs,
    web: WebSource,
    /// Used for the CSP when a request has no usable Host header.
    default_host: String,
    shutdown: watch::Receiver<bool>,
    _shutdown_tx: Option<watch::Sender<bool>>,
}

impl AppState {
    /// State for `opts`, with its own event channel and a shutdown signal that never fires.
    pub fn new(opts: &ServeOptions) -> Self {
        let (tx, rx) = watch::channel(false);
        Self::build(opts, rx, Some(tx))
    }

    pub(crate) fn with_shutdown(opts: &ServeOptions, shutdown: watch::Receiver<bool>) -> Self {
        Self::build(opts, shutdown, None)
    }

    fn build(opts: &ServeOptions, shutdown: watch::Receiver<bool>, keep: Option<watch::Sender<bool>>) -> Self {
        let (library_events, _) = broadcast::channel(64);
        let (app_events, _) = broadcast::channel(256);
        let config_dir = opts
            .config_dir
            .clone()
            .or_else(|| std::env::var_os("XP_CONFIG_DIR").filter(|v| !v.is_empty()).map(PathBuf::from))
            .unwrap_or_else(|| {
                dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("explainers")
            });
        let store = Arc::new(Store {
            library: opts.library.clone(),
            workspace: opts.workspace.clone(),
            root: opts.root.clone(),
            config_dir,
            library_events,
            app_events,
            index_lock: Default::default(),
            notes_lock: Default::default(),
            settings_lock: Default::default(),
        });
        let jobs = Jobs::load(store.clone(), crate::jobs::programs(opts.xp_exe.clone(), opts.claude_exe.clone()));
        AppState {
            inner: Arc::new(Inner {
                store,
                jobs,
                web: match &opts.web_dir {
                    Some(d) => WebSource::Dir(d.clone()),
                    None => WebSource::Embedded,
                },
                default_host: crate::host_port(&opts.host, opts.port),
                shutdown,
                _shutdown_tx: keep,
            }),
        }
    }

    /// Sender for `event: library` notifications (the watcher publishes here).
    pub fn events(&self) -> broadcast::Sender<Vec<String>> {
        self.inner.store.library_events.clone()
    }

    /// Sender for the other typed events (`notes`, `job`).
    pub fn app_events(&self) -> broadcast::Sender<ServerEvent> {
        self.inner.store.app_events.clone()
    }

    /// Start the job worker (runs queued jobs left from a previous run). Needs a tokio runtime;
    /// otherwise the worker starts with the first job request.
    pub fn start_jobs(&self) {
        self.inner.jobs.ensure_worker();
    }

    pub(crate) fn store(&self) -> Arc<Store> {
        self.inner.store.clone()
    }

    pub(crate) fn jobs(&self) -> Jobs {
        self.inner.jobs.clone()
    }

    fn find_package_dir(&self, slug: &str) -> Option<(PathBuf, &'static str)> {
        self.inner.store.find_package_dir(slug)
    }
}

/// The full HTTP router.
pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/", get(index))
        .route("/app/{*path}", get(app_file))
        .route("/stage.html", get(stage))
        .route("/runtime/v1/{*path}", get(runtime_file))
        .route("/p/{slug}/{*path}", get(package_file))
        .route("/api/library", get(api_library))
        .route("/api/p/{slug}", get(api_package))
        .route("/api/events", get(api_events))
        .route("/api/health", get(api_health))
        .route("/api/folders", get(api::get_folders).post(api::create_folder).delete(api::delete_folder))
        .route("/api/p/{slug}/folder", put(api::set_package_folder))
        .route("/api/p/{slug}/notes", get(api::get_notes).post(api::add_note))
        .route("/api/p/{slug}/notes/{id}", patch(api::patch_note).delete(api::delete_note))
        .route("/api/p/{slug}/manifest", put(api::put_manifest))
        .route("/api/p/{slug}/validate", get(api::validate))
        .route("/api/p/{slug}/scene/{file}", get(api::scene_file))
        .route("/api/voices", get(api::voices))
        .route("/api/settings", get(api::get_settings).put(api::put_settings))
        .route("/api/jobs", get(api::list_jobs).post(api::create_job))
        .route("/api/jobs/{id}", get(api::get_job))
        .route("/api/jobs/{id}/log", get(api::job_log))
        .route("/api/jobs/{id}/cancel", post(api::cancel_job))
        .fallback(|| async { status(StatusCode::NOT_FOUND, "not found") })
        .layer(axum::middleware::from_fn(origin_guard))
        .layer(axum::middleware::map_response(add_cors))
        .with_state(state)
}

/// Write routes under /api accept only same-origin requests (or ones without an Origin header,
/// like curl and the CLI), so other websites cannot drive the local server.
async fn origin_guard(req: Request, next: Next) -> Response {
    let m = req.method();
    let write = !(m == Method::GET || m == Method::HEAD || m == Method::OPTIONS);
    if write && req.uri().path().starts_with("/api/") {
        if let Some(origin) = req.headers().get(header::ORIGIN) {
            let host = req.headers().get(header::HOST).and_then(|h| h.to_str().ok());
            let ok = match (origin.to_str().ok(), host) {
                (Some(o), Some(h)) => o == format!("http://{h}"),
                _ => false,
            };
            if !ok {
                return json_error(StatusCode::FORBIDDEN, "cross-origin write requests are not allowed");
            }
        }
    }
    next.run(req).await
}

async fn add_cors(mut r: Response) -> Response {
    r.headers_mut()
        .entry(header::ACCESS_CONTROL_ALLOW_ORIGIN)
        .or_insert(HeaderValue::from_static("*"));
    r
}

async fn web(state: &AppState, rel: &str) -> Response {
    if files::safe_rel(rel).is_none() {
        return status(StatusCode::BAD_REQUEST, "bad path");
    }
    match files::web_asset(&state.inner.web, rel).await {
        Some(data) => files::bytes_response(rel, data),
        None => status(StatusCode::NOT_FOUND, "not found"),
    }
}

async fn index(State(s): State<AppState>) -> Response {
    web(&s, "player/index.html").await
}

async fn app_file(State(s): State<AppState>, UrlPath(path): UrlPath<String>) -> Response {
    web(&s, &format!("player/{path}")).await
}

async fn runtime_file(State(s): State<AppState>, UrlPath(path): UrlPath<String>) -> Response {
    web(&s, &format!("runtime/v1/{path}")).await
}

/// The request's Host header if it looks like a plain host[:port], else the server's own.
fn request_host(s: &AppState, headers: &HeaderMap) -> String {
    headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .filter(|h| {
            !h.is_empty()
                && h.len() <= 255
                && h.bytes().all(|b| b.is_ascii_alphanumeric() || b".-:[]_".contains(&b))
        })
        .map(str::to_string)
        .unwrap_or_else(|| s.inner.default_host.clone())
}

pub fn stage_csp(host: &str) -> String {
    let h = format!("http://{host}");
    format!(
        "default-src 'none'; script-src 'self' {h} 'unsafe-inline'; style-src 'unsafe-inline' 'self' {h}; \
         img-src 'self' {h} data: blob:; font-src 'self' {h} data:; media-src 'self' {h}; connect-src 'none'"
    )
}

pub fn legacy_csp(host: &str) -> String {
    let h = format!("http://{host}");
    let src = format!("'self' {h} 'unsafe-inline' data: blob:");
    format!(
        "default-src {src}; script-src {src} 'unsafe-eval'; style-src {src}; img-src {src}; \
         font-src {src}; media-src {src}; worker-src {src}; connect-src 'none'"
    )
}

async fn stage(State(s): State<AppState>, headers: HeaderMap) -> Response {
    let mut r = web(&s, "player/stage.html").await;
    if r.status().is_success() {
        if let Ok(v) = HeaderValue::from_str(&stage_csp(&request_host(&s, &headers))) {
            r.headers_mut().insert(header::CONTENT_SECURITY_POLICY, v);
        }
    }
    r
}

async fn package_file(
    State(s): State<AppState>,
    UrlPath((slug, path)): UrlPath<(String, String)>,
    headers: HeaderMap,
) -> Response {
    if !xp_core::is_valid_id(&slug) || files::safe_rel(&path).is_none() {
        return status(StatusCode::BAD_REQUEST, "bad path");
    }
    let Some((dir, _)) = s.find_package_dir(&slug) else {
        return status(StatusCode::NOT_FOUND, "no such package");
    };
    let Some(file) = files::join_safe(&dir, &path) else {
        return status(StatusCode::BAD_REQUEST, "bad path");
    };
    let mut extra = Vec::new();
    if path.ends_with(".html") || path.ends_with(".htm") {
        if let Ok(m) = read_manifest(&dir) {
            if m.is_legacy() {
                let entry = m.legacy.as_ref().map(|l| l.entry.as_str()).unwrap_or("index.html");
                if entry.trim_start_matches("./") == path {
                    extra.push((header::CONTENT_SECURITY_POLICY, legacy_csp(&request_host(&s, &headers))));
                }
            }
        }
    }
    files::file_response(&file, &headers, &extra).await
}

#[derive(Serialize)]
struct LibraryItem {
    #[serde(flatten)]
    summary: PackageSummary,
    jobs: usize,
}

fn library_list(s: &AppState) -> Vec<LibraryItem> {
    let mut out: Vec<PackageSummary> = Vec::new();
    for (root, src) in s.inner.store.roots() {
        for pkg in list_packages(&root) {
            // Folder name is the slug the URLs use; skip shadowed library entries.
            let folder = pkg.dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            if out.iter().any(|p| p.slug == folder || p.slug == pkg.manifest.slug) {
                continue;
            }
            let mut sum = pkg.summary(src);
            sum.slug = folder;
            out.push(sum);
        }
    }
    out.sort_by(|a, b| a.slug.cmp(&b.slug));
    let index = s.inner.store.index();
    let jobs = s.inner.jobs.active_counts();
    out.into_iter()
        .map(|mut summary| {
            summary.folder = index.folder_of(&summary.slug).to_string();
            let jobs = jobs.get(&summary.slug).copied().unwrap_or(0);
            LibraryItem { summary, jobs }
        })
        .collect()
}

async fn api_library(State(s): State<AppState>) -> Response {
    match tokio::task::spawn_blocking(move || library_list(&s)).await {
        Ok(list) => Json(list).into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

fn json_error(code: StatusCode, msg: &str) -> Response {
    (code, Json(serde_json::json!({ "error": msg }))).into_response()
}

async fn api_package(State(s): State<AppState>, UrlPath(slug): UrlPath<String>) -> Response {
    let res = tokio::task::spawn_blocking(move || {
        let (dir, src) = s.find_package_dir(&slug)?;
        Some((Package::load(&dir).map(|p| (p.timeline(), p)), src))
    })
    .await;
    match res {
        Ok(None) => json_error(StatusCode::NOT_FOUND, "no such package"),
        Ok(Some((Ok((tl, pkg)), src))) => {
            let (timeline, timeline_error) = match tl {
                Ok(t) => (t, None),
                Err(e) => (None, Some(format!("{e:#}"))),
            };
            let mut body = serde_json::json!({
                "manifest": pkg.manifest,
                "timeline": timeline,
                "source": src,
            });
            if let Some(e) = timeline_error {
                body["timelineError"] = e.into();
            }
            Json(body).into_response()
        }
        Ok(Some((Err(e), _))) => json_error(StatusCode::UNPROCESSABLE_ENTITY, &format!("{e:#}")),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

async fn api_events(State(s): State<AppState>) -> impl IntoResponse {
    let rx = s.inner.store.library_events.subscribe();
    let app_rx = s.inner.store.app_events.subscribe();
    let mut shutdown = s.inner.shutdown.clone();
    let library = tokio_stream::wrappers::BroadcastStream::new(rx).filter_map(|msg| async move {
        let slugs = msg.ok()?;
        let data = serde_json::json!({ "slugs": slugs }).to_string();
        Some(Ok::<_, Infallible>(Event::default().event("library").data(data)))
    });
    let other = tokio_stream::wrappers::BroadcastStream::new(app_rx).filter_map(|msg| async move {
        let ev = msg.ok()?;
        Some(Ok::<_, Infallible>(Event::default().event(ev.name()).data(ev.data())))
    });
    let stream = futures_util::stream::select(library, other)
        .take_until(async move {
            // A dropped sender means nobody will signal shutdown: keep streaming.
            if shutdown.wait_for(|v| *v).await.is_err() {
                std::future::pending::<()>().await;
            }
        });
    let mut r = Sse::new(stream)
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(15)).text("ping"))
        .into_response();
    r.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    r
}

async fn api_health() -> Response {
    Json(serde_json::json!({ "ok": true, "version": env!("CARGO_PKG_VERSION") })).into_response()
}
