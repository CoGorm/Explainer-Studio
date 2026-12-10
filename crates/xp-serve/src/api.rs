//! App API v2 handlers (CONTRACT section 9): folders, notes, script editing, settings, jobs.

use crate::jobs::{JobError, QUALITIES};
use crate::server::AppState;
use crate::store::{to_value, ServerEvent, Store};
use axum::body::Body;
use axum::extract::{Path as UrlPath, Query, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::path::PathBuf;
use xp_core::notes::{locate, timeline_or_estimate, Note, NotesFile};
use xp_core::util::{now_secs, short_id, write_atomic, write_json_atomic};
use xp_core::{Package, MANIFEST_FILE};

pub(crate) struct ApiError(StatusCode, Value);

impl ApiError {
    pub fn new(code: StatusCode, msg: impl std::fmt::Display) -> Self {
        ApiError(code, json!({ "error": msg.to_string() }))
    }
    fn bad(msg: impl std::fmt::Display) -> Self {
        Self::new(StatusCode::BAD_REQUEST, msg)
    }
    fn not_found(msg: impl std::fmt::Display) -> Self {
        Self::new(StatusCode::NOT_FOUND, msg)
    }
    fn internal(e: anyhow::Error) -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}"))
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(self.1)).into_response()
    }
}

impl From<JobError> for ApiError {
    fn from(e: JobError) -> Self {
        match e {
            JobError::Bad(m) => ApiError::bad(m),
            JobError::NotFound => ApiError::not_found("no such job"),
            JobError::Conflict(m) => ApiError::new(StatusCode::CONFLICT, m),
        }
    }
}

type ApiResult = Result<Response, ApiError>;

/// Run blocking file work off the async threads.
async fn blocking(f: impl FnOnce() -> ApiResult + Send + 'static) -> Response {
    match tokio::task::spawn_blocking(f).await {
        Ok(Ok(r)) => r,
        Ok(Err(e)) => e.into_response(),
        Err(e) => ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    }
}

/// Parse a JSON body leniently (any content type), answering 400 on bad JSON.
fn parse_body<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, ApiError> {
    serde_json::from_slice(body).map_err(|e| ApiError::bad(format!("invalid JSON body: {e}")))
}

fn package_dir(store: &Store, slug: &str) -> Result<PathBuf, ApiError> {
    store.find_package_dir(slug).map(|(d, _)| d).ok_or_else(|| ApiError::not_found("no such package"))
}

// ---------- folders ----------

#[derive(Deserialize)]
struct PathBody {
    path: String,
}

#[derive(Deserialize)]
struct FolderBody {
    folder: String,
}

pub(crate) async fn get_folders(State(s): State<AppState>) -> Response {
    let store = s.store();
    blocking(move || Ok(Json(json!({ "folders": store.index().all_folders() })).into_response())).await
}

pub(crate) async fn create_folder(State(s): State<AppState>, body: axum::body::Bytes) -> Response {
    let store = s.store();
    blocking(move || {
        let b: PathBody = parse_body(&body)?;
        let f = xp_core::library::normalize_folder(&b.path).map_err(ApiError::bad)?;
        if f.is_empty() {
            return Err(ApiError::bad("folder path is empty"));
        }
        let folders = store
            .with_index(|ix| {
                ix.create_folder(&f)?;
                Ok(ix.all_folders())
            })
            .map_err(ApiError::internal)?;
        store.library_changed(vec![]);
        Ok((StatusCode::CREATED, Json(json!({ "path": f, "folders": folders }))).into_response())
    })
    .await
}

pub(crate) async fn delete_folder(State(s): State<AppState>, body: axum::body::Bytes) -> Response {
    let store = s.store();
    blocking(move || {
        let b: PathBody = parse_body(&body)?;
        let f = xp_core::library::normalize_folder(&b.path).map_err(ApiError::bad)?;
        if f.is_empty() {
            return Err(ApiError::bad("cannot delete the root folder"));
        }
        if !store.index().all_folders().contains(&f) {
            return Err(ApiError::not_found(format!("no folder '{f}'")));
        }
        let (moved, folders) = store
            .with_index(|ix| {
                let moved = ix.delete_folder(&f)?;
                Ok((moved, ix.all_folders()))
            })
            .map_err(ApiError::internal)?;
        store.library_changed(moved);
        Ok(Json(json!({ "folders": folders })).into_response())
    })
    .await
}

pub(crate) async fn set_package_folder(
    State(s): State<AppState>,
    UrlPath(slug): UrlPath<String>,
    body: axum::body::Bytes,
) -> Response {
    let store = s.store();
    blocking(move || {
        package_dir(&store, &slug)?;
        let b: FolderBody = parse_body(&body)?;
        let f = xp_core::library::normalize_folder(&b.folder).map_err(ApiError::bad)?;
        store.with_index(|ix| ix.set_folder(&slug, &f)).map_err(ApiError::internal)?;
        store.library_changed(vec![slug.clone()]);
        Ok(Json(json!({ "slug": slug, "folder": f })).into_response())
    })
    .await
}

// ---------- notes ----------

#[derive(Deserialize)]
struct NewNote {
    t: f64,
    text: String,
}

#[derive(Deserialize)]
struct NotePatch {
    text: Option<String>,
    resolved: Option<bool>,
}

pub(crate) async fn get_notes(State(s): State<AppState>, UrlPath(slug): UrlPath<String>) -> Response {
    let store = s.store();
    blocking(move || {
        let dir = package_dir(&store, &slug)?;
        let mut notes = NotesFile::load(&dir).map_err(ApiError::internal)?;
        notes.sort();
        Ok(Json(json!({ "notes": notes.notes })).into_response())
    })
    .await
}

pub(crate) async fn add_note(
    State(s): State<AppState>,
    UrlPath(slug): UrlPath<String>,
    body: axum::body::Bytes,
) -> Response {
    let store = s.store();
    blocking(move || {
        let dir = package_dir(&store, &slug)?;
        let b: NewNote = parse_body(&body)?;
        let text = b.text.trim().to_string();
        if text.is_empty() {
            return Err(ApiError::bad("note text is empty"));
        }
        if !b.t.is_finite() || b.t < 0.0 {
            return Err(ApiError::bad("t must be a non-negative number of seconds"));
        }
        let pkg = Package::load(&dir).map_err(|e| ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, format!("{e:#}")))?;
        let (cue, chapter) = locate(&timeline_or_estimate(&pkg), b.t);
        let note = Note {
            id: short_id("n"),
            t: (b.t * 1000.0).round() / 1000.0,
            cue,
            chapter,
            text,
            created: now_secs(),
            resolved: false,
        };
        let n = note.clone();
        store.with_notes(&dir, move |f| {
            f.notes.push(n);
            Ok(())
        })
        .map_err(ApiError::internal)?;
        store.emit(ServerEvent::Notes { slug });
        Ok((StatusCode::CREATED, Json(note)).into_response())
    })
    .await
}

pub(crate) async fn patch_note(
    State(s): State<AppState>,
    UrlPath((slug, id)): UrlPath<(String, String)>,
    body: axum::body::Bytes,
) -> Response {
    let store = s.store();
    blocking(move || {
        let dir = package_dir(&store, &slug)?;
        let b: NotePatch = parse_body(&body)?;
        if let Some(t) = &b.text {
            if t.trim().is_empty() {
                return Err(ApiError::bad("note text is empty"));
            }
        }
        let updated = store
            .with_notes(&dir, |f| {
                Ok(f.notes.iter_mut().find(|n| n.id == id).map(|n| {
                    if let Some(t) = &b.text {
                        n.text = t.trim().to_string();
                    }
                    if let Some(r) = b.resolved {
                        n.resolved = r;
                    }
                    n.clone()
                }))
            })
            .map_err(ApiError::internal)?
            .ok_or_else(|| ApiError::not_found("no such note"))?;
        store.emit(ServerEvent::Notes { slug });
        Ok(Json(updated).into_response())
    })
    .await
}

pub(crate) async fn delete_note(
    State(s): State<AppState>,
    UrlPath((slug, id)): UrlPath<(String, String)>,
) -> Response {
    let store = s.store();
    blocking(move || {
        let dir = package_dir(&store, &slug)?;
        let removed = store
            .with_notes(&dir, |f| {
                let before = f.notes.len();
                f.notes.retain(|n| n.id != id);
                Ok(f.notes.len() != before)
            })
            .map_err(ApiError::internal)?;
        if !removed {
            return Err(ApiError::not_found("no such note"));
        }
        store.emit(ServerEvent::Notes { slug });
        Ok(StatusCode::NO_CONTENT.into_response())
    })
    .await
}

// ---------- script editing ----------

pub(crate) async fn put_manifest(
    State(s): State<AppState>,
    UrlPath(slug): UrlPath<String>,
    body: axum::body::Bytes,
) -> Response {
    let store = s.store();
    blocking(move || {
        let dir = package_dir(&store, &slug)?;
        let raw: Value = parse_body(&body)?;
        let rep = xp_validate::validate_manifest_value(&raw);
        let mut issues = to_value(&rep.errors);
        if rep.ok && raw.get("slug").and_then(Value::as_str) != Some(slug.as_str()) {
            issues = to_value(&vec![xp_validate::Issue::new(
                1,
                "slug",
                format!("slug must stay \"{slug}\" (it names the package folder)"),
            )
            .file(MANIFEST_FILE)]);
        } else if rep.ok {
            issues = Value::Null;
        }
        if !issues.is_null() {
            let first = issues[0]["message"].as_str().unwrap_or("invalid manifest").to_string();
            return Err(ApiError(
                StatusCode::UNPROCESSABLE_ENTITY,
                json!({ "error": format!("explainer.json is not valid: {first}"), "issues": issues }),
            ));
        }
        let mut text = serde_json::to_string_pretty(&raw).map_err(|e| ApiError::internal(e.into()))?;
        text.push('\n');
        write_atomic(&dir.join(MANIFEST_FILE), text.as_bytes()).map_err(ApiError::internal)?;
        let pkg = Package::load(&dir).map_err(ApiError::internal)?;
        // A build with another voice (e.g. a draft) also counts as stale: the chosen voice is
        // not what plays.
        let stale = !pkg.manifest.is_legacy()
            && (!pkg.timeline_fresh(store.shared_lexicon().as_deref()).unwrap_or(false)
                || pkg.built_voice().is_some_and(|v| v != pkg.manifest.voice));
        store.library_changed(vec![slug]);
        Ok(Json(json!({ "ok": true, "stale": stale })).into_response())
    })
    .await
}

pub(crate) async fn validate(State(s): State<AppState>, UrlPath(slug): UrlPath<String>) -> Response {
    let store = s.store();
    blocking(move || {
        let dir = package_dir(&store, &slug)?;
        let opts = xp_validate::ValidateOptions {
            chapter: None,
            shared_lexicon: store.shared_lexicon(),
            require_build: false,
        };
        Ok(Json(xp_validate::validate_dir(&dir, &opts)).into_response())
    })
    .await
}

fn is_scene_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 100 && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

pub(crate) async fn scene_file(
    State(s): State<AppState>,
    UrlPath((slug, file)): UrlPath<(String, String)>,
) -> Response {
    let store = s.store();
    blocking(move || {
        // Accept "ch-why" and "ch-why.js".
        let name = file.strip_suffix(".js").unwrap_or(&file);
        if !is_scene_name(name) {
            return Err(ApiError::bad("scene file names are [a-z0-9-]+"));
        }
        let dir = package_dir(&store, &slug)?;
        let path = dir.join("scene").join(format!("{name}.js"));
        let text = std::fs::read_to_string(&path).map_err(|_| ApiError::not_found("no such scene file"))?;
        let mut r = Response::new(Body::from(text));
        r.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("text/plain; charset=utf-8"));
        r.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
        Ok(r)
    })
    .await
}

// ---------- voices ----------

/// `GET /api/voices`: engines with their voices (from engine.toml, no sidecar started) and
/// the user's default voice for new explainers.
pub(crate) async fn voices(State(s): State<AppState>) -> Response {
    let store = s.store();
    blocking(move || {
        let locs = xp_core::Locations {
            library: store.library.clone(),
            workspace: store.workspace.clone().unwrap_or_default(),
            root: store.root.clone(),
        };
        let mut engines = Vec::new();
        for name in xp_tts::engines(&locs) {
            if xp_tts::engine::is_builtin(&name) {
                continue;
            }
            if let Ok(e) = xp_tts::engine::load_engine(&locs, &name) {
                engines.push(json!({
                    "engine": name,
                    "defaultVoice": e.config.default_voice,
                    "backends": e.config.backends,
                    "voices": e.known_voices(),
                }));
            }
        }
        let default = xp_tts::backend::configured_voice().map(|mut v| {
            if v.voice.is_empty() {
                v.voice = xp_tts::engine::default_voice_for(&locs, &v.engine).unwrap_or_default();
            }
            v
        });
        Ok(Json(json!({ "engines": engines, "default": default })).into_response())
    })
    .await
}

// ---------- settings ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Settings {
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default = "default_quality")]
    pub default_quality: String,
    /// Other keys the GUI stores are kept as they are.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

fn default_theme() -> String {
    "system".into()
}
fn default_quality() -> String {
    "standard".into()
}

impl Default for Settings {
    fn default() -> Self {
        Settings { theme: default_theme(), default_quality: default_quality(), extra: Map::new() }
    }
}

pub(crate) fn load_settings(store: &Store) -> Settings {
    std::fs::read_to_string(store.settings_path())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

pub(crate) async fn get_settings(State(s): State<AppState>) -> Response {
    let store = s.store();
    blocking(move || Ok(Json(load_settings(&store)).into_response())).await
}

pub(crate) async fn put_settings(State(s): State<AppState>, body: axum::body::Bytes) -> Response {
    let store = s.store();
    blocking(move || {
        let new: Settings = parse_body(&body)?;
        if !["dark", "light", "system"].contains(&new.theme.as_str()) {
            return Err(ApiError::bad("theme must be dark, light or system"));
        }
        if !QUALITIES.contains(&new.default_quality.as_str()) {
            return Err(ApiError::bad("defaultQuality must be draft, standard or best"));
        }
        let _g = store.settings_lock.lock().unwrap_or_else(|e| e.into_inner());
        write_json_atomic(&store.settings_path(), &new).map_err(ApiError::internal)?;
        Ok(Json(new).into_response())
    })
    .await
}

// ---------- jobs ----------

#[derive(Deserialize)]
struct NewJob {
    kind: String,
    #[serde(default)]
    params: Value,
}

pub(crate) async fn list_jobs(State(s): State<AppState>) -> Response {
    Json(json!({ "jobs": s.jobs().list() })).into_response()
}

pub(crate) async fn create_job(State(s): State<AppState>, body: axum::body::Bytes) -> Response {
    let jobs = s.jobs();
    let res = tokio::task::spawn_blocking({
        let jobs = jobs.clone();
        move || -> Result<_, ApiError> {
            let b: NewJob = parse_body(&body)?;
            Ok(jobs.submit(&b.kind, b.params)?)
        }
    })
    .await;
    match res {
        Ok(Ok(job)) => {
            // The worker needs the runtime; submit() runs on a blocking thread.
            jobs.ensure_worker();
            (StatusCode::CREATED, Json(job)).into_response()
        }
        Ok(Err(e)) => e.into_response(),
        Err(e) => ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    }
}

pub(crate) async fn get_job(State(s): State<AppState>, UrlPath(id): UrlPath<String>) -> Response {
    match s.jobs().get(&id) {
        Some(j) => Json(j).into_response(),
        None => ApiError::not_found("no such job").into_response(),
    }
}

#[derive(Deserialize)]
pub(crate) struct LogQuery {
    from: Option<u64>,
}

pub(crate) async fn job_log(
    State(s): State<AppState>,
    UrlPath(id): UrlPath<String>,
    Query(q): Query<LogQuery>,
) -> Response {
    let jobs = s.jobs();
    blocking(move || {
        if jobs.get(&id).is_none() {
            return Err(ApiError::not_found("no such job"));
        }
        let data = std::fs::read(jobs.log_path(&id)).unwrap_or_default();
        let from = (q.from.unwrap_or(0) as usize).min(data.len());
        let mut r = Response::new(Body::from(data[from..].to_vec()));
        let h = r.headers_mut();
        h.insert(header::CONTENT_TYPE, HeaderValue::from_static("text/plain; charset=utf-8"));
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
        h.insert("x-log-size", HeaderValue::from(data.len() as u64));
        h.insert(header::ACCESS_CONTROL_EXPOSE_HEADERS, HeaderValue::from_static("X-Log-Size"));
        Ok(r)
    })
    .await
}

pub(crate) async fn cancel_job(State(s): State<AppState>, UrlPath(id): UrlPath<String>) -> Response {
    let jobs = s.jobs();
    match jobs.cancel(&id) {
        Ok(j) => Json(j).into_response(),
        Err(e) => ApiError::from(e).into_response(),
    }
}
