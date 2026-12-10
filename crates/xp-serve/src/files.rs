//! Static file helpers: path safety, content types, embedded web assets, Range support.

use axum::body::Body;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use rust_embed::RustEmbed;
use std::io::SeekFrom;
use std::path::{Path, PathBuf};
use tokio::io::{AsyncReadExt, AsyncSeekExt};

#[derive(RustEmbed)]
#[folder = "../../web/"]
#[exclude = "**/node_modules/*"]
#[exclude = "**/.*"]
struct WebAssets;

/// Where `web/` comes from.
#[derive(Debug, Clone)]
pub enum WebSource {
    Embedded,
    Dir(PathBuf),
}

/// Validate a request-relative path: non-empty `/`-separated segments, none of which is
/// `..`, `.`, a dotfile, or contains a backslash, colon or NUL. Returns the cleaned segments.
pub fn safe_rel(rel: &str) -> Option<Vec<&str>> {
    if rel.is_empty() || rel.starts_with('/') {
        return None;
    }
    let segs: Vec<&str> = rel.split('/').collect();
    for s in &segs {
        if s.is_empty()
            || s.starts_with('.')
            || s.contains('\\')
            || s.contains(':')
            || s.contains('\0')
        {
            return None;
        }
    }
    Some(segs)
}

/// Join validated segments under `root`.
pub fn join_safe(root: &Path, rel: &str) -> Option<PathBuf> {
    let segs = safe_rel(rel)?;
    let mut p = root.to_path_buf();
    for s in segs {
        p.push(s);
    }
    Some(p)
}

/// Content type for a file name.
pub fn content_type(path: &str) -> String {
    let ext = path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    let fixed = match ext.as_str() {
        "js" | "mjs" => Some("text/javascript; charset=utf-8"),
        "json" | "map" => Some("application/json"),
        "opus" | "ogg" | "oga" => Some("audio/ogg"),
        "webp" => Some("image/webp"),
        "wasm" => Some("application/wasm"),
        "html" | "htm" => Some("text/html; charset=utf-8"),
        "css" => Some("text/css; charset=utf-8"),
        "svg" => Some("image/svg+xml"),
        "md" => Some("text/markdown; charset=utf-8"),
        "txt" => Some("text/plain; charset=utf-8"),
        "wav" => Some("audio/wav"),
        "mp3" => Some("audio/mpeg"),
        "woff2" => Some("font/woff2"),
        "woff" => Some("font/woff"),
        _ => None,
    };
    if let Some(f) = fixed {
        return f.to_string();
    }
    let m = mime_guess::from_ext(&ext).first_or_octet_stream();
    if m.type_() == mime_guess::mime::TEXT {
        format!("{}; charset=utf-8", m.essence_str())
    } else {
        m.essence_str().to_string()
    }
}

pub fn status(code: StatusCode, msg: &str) -> Response {
    (code, [(header::CONTENT_TYPE, "text/plain; charset=utf-8")], msg.to_string()).into_response()
}

/// Read a web asset (`player/...` or `runtime/v1/...`).
pub async fn web_asset(src: &WebSource, rel: &str) -> Option<Vec<u8>> {
    safe_rel(rel)?;
    match src {
        WebSource::Embedded => WebAssets::get(rel).map(|f| f.data.into_owned()),
        WebSource::Dir(dir) => {
            let p = join_safe(dir, rel)?;
            if !p.is_file() {
                return None;
            }
            tokio::fs::read(p).await.ok()
        }
    }
}

/// Response for a whole in-memory file with the standard static headers.
pub fn bytes_response(name: &str, data: Vec<u8>) -> Response {
    let mut r = Response::new(Body::from(data));
    static_headers(r.headers_mut(), name);
    r
}

pub fn static_headers(h: &mut HeaderMap, name: &str) {
    if let Ok(v) = HeaderValue::from_str(&content_type(name)) {
        h.insert(header::CONTENT_TYPE, v);
    }
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    h.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"));
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
}

/// Parse a single `bytes=` range against a file of `len` bytes.
/// `Ok(None)`: no usable Range (serve the whole file). `Err(())`: unsatisfiable.
pub fn parse_range(value: &str, len: u64) -> Result<Option<(u64, u64)>, ()> {
    let Some(spec) = value.trim().strip_prefix("bytes=") else { return Ok(None) };
    if spec.contains(',') {
        // Multiple ranges: not supported, serve the whole file.
        return Ok(None);
    }
    let Some((a, b)) = spec.trim().split_once('-') else { return Ok(None) };
    let (a, b) = (a.trim(), b.trim());
    let (start, end) = if a.is_empty() {
        let n: u64 = b.parse().map_err(|_| ())?;
        if n == 0 {
            return Err(());
        }
        (len.saturating_sub(n), len.saturating_sub(1))
    } else {
        let s: u64 = a.parse().map_err(|_| ())?;
        let e: u64 = if b.is_empty() { len.saturating_sub(1) } else { b.parse().map_err(|_| ())? };
        (s, e.min(len.saturating_sub(1)))
    };
    if len == 0 || start >= len || start > end {
        return Err(());
    }
    Ok(Some((start, end)))
}

/// Serve a file from disk with Range support. `extra` headers (e.g. CSP) are added.
pub async fn file_response(path: &Path, req_headers: &HeaderMap, extra: &[(header::HeaderName, String)]) -> Response {
    let name = path.to_string_lossy().to_string();
    let mut file = match tokio::fs::File::open(path).await {
        Ok(f) => f,
        Err(_) => return status(StatusCode::NOT_FOUND, "not found"),
    };
    let len = match file.metadata().await {
        Ok(m) if m.is_file() => m.len(),
        _ => return status(StatusCode::NOT_FOUND, "not found"),
    };
    let range = req_headers
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .map(|v| parse_range(v, len))
        .unwrap_or(Ok(None));

    let mut resp = match range {
        Err(()) => {
            let mut r = status(StatusCode::RANGE_NOT_SATISFIABLE, "range not satisfiable");
            if let Ok(v) = HeaderValue::from_str(&format!("bytes */{len}")) {
                r.headers_mut().insert(header::CONTENT_RANGE, v);
            }
            r.headers_mut().insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"));
            return r;
        }
        Ok(None) => {
            let stream = tokio_util::io::ReaderStream::new(file);
            let mut r = Response::new(Body::from_stream(stream));
            r.headers_mut().insert(header::CONTENT_LENGTH, HeaderValue::from(len));
            r
        }
        Ok(Some((start, end))) => {
            if file.seek(SeekFrom::Start(start)).await.is_err() {
                return status(StatusCode::INTERNAL_SERVER_ERROR, "seek failed");
            }
            let n = end - start + 1;
            let stream = tokio_util::io::ReaderStream::new(file.take(n));
            let mut r = Response::new(Body::from_stream(stream));
            *r.status_mut() = StatusCode::PARTIAL_CONTENT;
            let h = r.headers_mut();
            h.insert(header::CONTENT_LENGTH, HeaderValue::from(n));
            if let Ok(v) = HeaderValue::from_str(&format!("bytes {start}-{end}/{len}")) {
                h.insert(header::CONTENT_RANGE, v);
            }
            r
        }
    };
    let h = resp.headers_mut();
    static_headers(h, &name);
    h.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    for (k, v) in extra {
        if let Ok(v) = HeaderValue::from_str(v) {
            h.insert(k.clone(), v);
        }
    }
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_paths() {
        assert!(safe_rel("scene/index.js").is_some());
        assert!(safe_rel("../x").is_none());
        assert!(safe_rel("a/../b").is_none());
        assert!(safe_rel("/etc/passwd").is_none());
        assert!(safe_rel(".xp/cache").is_none());
        assert!(safe_rel("a//b").is_none());
        assert!(safe_rel("a\\..\\b").is_none());
        assert!(safe_rel("C:/x").is_none());
        assert!(safe_rel("").is_none());
    }

    #[test]
    fn types() {
        assert!(content_type("a.js").starts_with("text/javascript"));
        assert_eq!(content_type("a.opus"), "audio/ogg");
        assert_eq!(content_type("a.json"), "application/json");
        assert_eq!(content_type("a.webp"), "image/webp");
        assert_eq!(content_type("a.wasm"), "application/wasm");
        assert_eq!(content_type("a.png"), "image/png");
        assert_eq!(content_type("noext"), "application/octet-stream");
    }

    #[test]
    fn ranges() {
        assert_eq!(parse_range("bytes=0-9", 100), Ok(Some((0, 9))));
        assert_eq!(parse_range("bytes=90-", 100), Ok(Some((90, 99))));
        assert_eq!(parse_range("bytes=-10", 100), Ok(Some((90, 99))));
        assert_eq!(parse_range("bytes=50-500", 100), Ok(Some((50, 99))));
        assert_eq!(parse_range("bytes=100-", 100), Err(()));
        assert_eq!(parse_range("items=0-1", 100), Ok(None));
        assert_eq!(parse_range("bytes=0-1,5-6", 100), Ok(None));
    }
}
