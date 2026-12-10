use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use http_body_util::BodyExt;
use std::path::Path;
use std::time::Duration;
use tower::ServiceExt;
use xp_serve::{router, AppState, ServeOptions};

struct Fixture {
    _tmp: tempfile::TempDir,
    opts: ServeOptions,
}

fn write(p: &Path, data: &[u8]) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, data).unwrap();
}

fn fixture() -> Fixture {
    let tmp = tempfile::tempdir().unwrap();
    let lib = tmp.path().join("library");
    let ws = tmp.path().join("workspace");
    let web = tmp.path().join("web");
    let demo = lib.join("demo");
    write(
        &demo.join("explainer.json"),
        br#"{"format":"xp/1","slug":"demo","title":"Demo","summary":"S","chapters":[
            {"id":"a","title":"A","cues":[{"id":"a-1","text":"hi"}]}]}"#,
    );
    write(&demo.join("scene/index.js"), b"export default {};\n");
    let audio: Vec<u8> = (0..=255u8).cycle().take(1000).collect();
    write(&demo.join("audio/narration.opus"), &audio);
    write(&demo.join(".xp/secret"), b"nope");
    let old = lib.join("old");
    write(
        &old.join("explainer.json"),
        br#"{"format":"xp/legacy-html","slug":"old","title":"Old","legacy":{"entry":"index.html"}}"#,
    );
    write(&old.join("index.html"), b"<html></html>");
    write(&tmp.path().join("outside.txt"), b"outside");
    write(&web.join("player/index.html"), b"<!doctype html>player");
    write(&web.join("player/stage.html"), b"<!doctype html>stage");
    write(&web.join("runtime/v1/index.js"), b"export const x = 1;");
    std::fs::create_dir_all(&ws).unwrap();
    let opts = ServeOptions {
        library: lib,
        workspace: Some(ws),
        web_dir: Some(web),
        ..Default::default()
    };
    Fixture { _tmp: tmp, opts }
}

async fn get(f: &Fixture, uri: &str, headers: &[(&str, &str)]) -> axum::response::Response {
    let mut req = Request::builder().uri(uri);
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    router(AppState::new(&f.opts)).oneshot(req.body(Body::empty()).unwrap()).await.unwrap()
}

async fn body(r: axum::response::Response) -> Vec<u8> {
    r.into_body().collect().await.unwrap().to_bytes().to_vec()
}

fn hdr(r: &axum::response::Response, name: header::HeaderName) -> &str {
    r.headers().get(name).map(|v| v.to_str().unwrap()).unwrap_or("")
}

#[tokio::test]
async fn health() {
    let f = fixture();
    let r = get(&f, "/api/health", &[]).await;
    assert_eq!(r.status(), StatusCode::OK);
    let v: serde_json::Value = serde_json::from_slice(&body(r).await).unwrap();
    assert_eq!(v["ok"], true);
    assert_eq!(v["version"], env!("CARGO_PKG_VERSION"));
}

#[tokio::test]
async fn library_listing_and_workspace_precedence() {
    let f = fixture();
    let r = get(&f, "/api/library", &[]).await;
    assert_eq!(r.status(), StatusCode::OK);
    let v: serde_json::Value = serde_json::from_slice(&body(r).await).unwrap();
    let list = v.as_array().unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0]["slug"], "demo");
    assert_eq!(list[0]["title"], "Demo");
    assert_eq!(list[0]["chapters"], 1);
    assert_eq!(list[0]["duration"], serde_json::Value::Null);
    assert_eq!(list[0]["source"], "library");
    assert!(list[0]["updated"].as_u64().unwrap() > 0);

    // A workspace copy shadows the library one.
    let ws = f.opts.workspace.as_ref().unwrap().join("demo");
    write(&ws.join("explainer.json"), br#"{"format":"xp/1","slug":"demo","title":"WS Demo"}"#);
    let v: serde_json::Value =
        serde_json::from_slice(&body(get(&f, "/api/library", &[]).await).await).unwrap();
    let demo: Vec<_> = v.as_array().unwrap().iter().filter(|p| p["slug"] == "demo").collect();
    assert_eq!(demo.len(), 1);
    assert_eq!(demo[0]["source"], "workspace");
    assert_eq!(demo[0]["title"], "WS Demo");
}

#[tokio::test]
async fn package_api() {
    let f = fixture();
    let r = get(&f, "/api/p/demo", &[]).await;
    assert_eq!(r.status(), StatusCode::OK);
    let v: serde_json::Value = serde_json::from_slice(&body(r).await).unwrap();
    assert_eq!(v["manifest"]["slug"], "demo");
    assert_eq!(v["timeline"], serde_json::Value::Null);

    assert_eq!(get(&f, "/api/p/missing", &[]).await.status(), StatusCode::NOT_FOUND);
    assert_eq!(get(&f, "/api/p/Bad..Slug", &[]).await.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn package_files() {
    let f = fixture();
    let r = get(&f, "/p/demo/scene/index.js", &[]).await;
    assert_eq!(r.status(), StatusCode::OK);
    assert!(hdr(&r, header::CONTENT_TYPE).starts_with("text/javascript"));
    assert_eq!(hdr(&r, header::ACCESS_CONTROL_ALLOW_ORIGIN), "*");
    assert_eq!(hdr(&r, header::CACHE_CONTROL), "no-cache");
    assert_eq!(body(r).await, b"export default {};\n");

    let r = get(&f, "/p/demo/audio/narration.opus", &[]).await;
    assert_eq!(r.status(), StatusCode::OK);
    assert_eq!(hdr(&r, header::CONTENT_TYPE), "audio/ogg");
    assert_eq!(hdr(&r, header::ACCEPT_RANGES), "bytes");
    assert_eq!(body(r).await.len(), 1000);

    let r = get(&f, "/p/demo/explainer.json", &[]).await;
    assert_eq!(hdr(&r, header::CONTENT_TYPE), "application/json");
    assert_eq!(get(&f, "/p/demo/nope.js", &[]).await.status(), StatusCode::NOT_FOUND);
    assert_eq!(get(&f, "/p/missing/x.js", &[]).await.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn range_requests() {
    let f = fixture();
    let all: Vec<u8> = (0..=255u8).cycle().take(1000).collect();
    let r = get(&f, "/p/demo/audio/narration.opus", &[("range", "bytes=300-309")]).await;
    assert_eq!(r.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(hdr(&r, header::CONTENT_RANGE), "bytes 300-309/1000");
    assert_eq!(hdr(&r, header::CONTENT_LENGTH), "10");
    assert_eq!(hdr(&r, header::ACCESS_CONTROL_ALLOW_ORIGIN), "*");
    assert_eq!(body(r).await, &all[300..310]);

    let r = get(&f, "/p/demo/audio/narration.opus", &[("range", "bytes=990-")]).await;
    assert_eq!(r.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(hdr(&r, header::CONTENT_RANGE), "bytes 990-999/1000");
    assert_eq!(body(r).await, &all[990..]);

    let r = get(&f, "/p/demo/audio/narration.opus", &[("range", "bytes=-4")]).await;
    assert_eq!(body(r).await, &all[996..]);

    let r = get(&f, "/p/demo/audio/narration.opus", &[("range", "bytes=5000-")]).await;
    assert_eq!(r.status(), StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(hdr(&r, header::CONTENT_RANGE), "bytes */1000");
}

#[tokio::test]
async fn traversal_is_rejected() {
    let f = fixture();
    for uri in [
        "/p/demo/../outside.txt",
        "/p/demo/%2e%2e/%2e%2e/outside.txt",
        "/p/demo/scene/..%2f..%2f..%2foutside.txt",
        "/p/demo/.xp/secret",
        "/p/demo//etc/passwd",
        "/p/demo/%2fetc%2fpasswd",
        "/p/demo/scene%5c..%5c..%5coutside.txt",
        "/p/..%2f/outside.txt",
        "/app/..%2f..%2foutside.txt",
        "/runtime/v1/%2e%2e/%2e%2e/%2e%2e/outside.txt",
    ] {
        let r = get(&f, uri, &[]).await;
        assert!(
            r.status() == StatusCode::BAD_REQUEST || r.status() == StatusCode::NOT_FOUND,
            "{uri} -> {}",
            r.status()
        );
        let b = body(r).await;
        assert!(!String::from_utf8_lossy(&b).contains("outside") || b.len() < 20, "{uri}");
        assert_ne!(b, b"nope", "{uri}");
        assert_ne!(b, b"outside", "{uri}");
    }
}

#[tokio::test]
async fn web_routes_and_csp() {
    let f = fixture();
    let r = get(&f, "/", &[]).await;
    assert_eq!(r.status(), StatusCode::OK);
    assert!(hdr(&r, header::CONTENT_TYPE).starts_with("text/html"));
    assert_eq!(body(r).await, b"<!doctype html>player");

    let r = get(&f, "/runtime/v1/index.js", &[]).await;
    assert!(hdr(&r, header::CONTENT_TYPE).starts_with("text/javascript"));
    assert_eq!(hdr(&r, header::ACCESS_CONTROL_ALLOW_ORIGIN), "*");

    let r = get(&f, "/app/index.html", &[]).await;
    assert_eq!(r.status(), StatusCode::OK);

    let r = get(&f, "/stage.html", &[("host", "127.0.0.1:7999")]).await;
    assert_eq!(r.status(), StatusCode::OK);
    let csp = hdr(&r, header::CONTENT_SECURITY_POLICY);
    assert!(csp.contains("connect-src 'none'"), "{csp}");
    assert!(csp.contains("http://127.0.0.1:7999"), "{csp}");
    assert!(csp.starts_with("default-src 'none'"), "{csp}");

    // Legacy entry gets the looser CSP, still without network access.
    let r = get(&f, "/p/old/index.html", &[("host", "localhost:7420")]).await;
    let csp = hdr(&r, header::CONTENT_SECURITY_POLICY);
    assert!(csp.contains("'unsafe-inline'") && csp.contains("blob:"), "{csp}");
    assert!(csp.contains("connect-src 'none'"), "{csp}");
    // Non-legacy package files carry no CSP.
    let r = get(&f, "/p/demo/scene/index.js", &[]).await;
    assert!(r.headers().get(header::CONTENT_SECURITY_POLICY).is_none());
}

#[tokio::test]
async fn sse_endpoint_streams_library_events() {
    let f = fixture();
    let state = AppState::new(&f.opts);
    let tx = state.events();
    let r = router(state)
        .oneshot(Request::builder().uri("/api/events").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    assert!(hdr(&r, header::CONTENT_TYPE).starts_with("text/event-stream"));
    let mut b = r.into_body();
    tx.send(vec!["demo".into()]).unwrap();
    let frame = tokio::time::timeout(Duration::from_secs(2), b.frame()).await.unwrap().unwrap().unwrap();
    let text = String::from_utf8(frame.into_data().unwrap().to_vec()).unwrap();
    assert!(text.contains("event: library"), "{text}");
    assert!(text.contains(r#"data: {"slugs":["demo"]}"#), "{text}");
}

#[tokio::test]
async fn watcher_reports_changed_package() {
    let f = fixture();
    let (tx, mut rx) = tokio::sync::broadcast::channel(16);
    let roots = vec![f.opts.library.clone(), f.opts.workspace.clone().unwrap()];
    let _h = xp_serve::watch::start(&roots, tx).unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    // Scratch writes in dot dirs are ignored; real file changes are reported.
    std::fs::write(f.opts.library.join("demo/.xp/secret"), b"x").unwrap();
    std::fs::write(f.opts.library.join("demo/scene/index.js"), b"export default 1;\n").unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    loop {
        let slugs = tokio::time::timeout_at(deadline, rx.recv())
            .await
            .expect("watcher event within 3 s")
            .unwrap();
        assert!(!slugs.is_empty());
        if slugs.contains(&"demo".to_string()) {
            break;
        }
    }
}

#[test]
fn is_running_detects_server() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let f = fixture();
    let listener = rt.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
    let port = listener.local_addr().unwrap().port();
    let app = router(AppState::new(&f.opts));
    rt.spawn(async move { axum::serve(listener, app).await.unwrap() });
    assert!(xp_serve::is_running("127.0.0.1", port));
    // A port with nothing listening.
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let free_port = free.local_addr().unwrap().port();
    drop(free);
    assert!(!xp_serve::is_running("127.0.0.1", free_port));
}
