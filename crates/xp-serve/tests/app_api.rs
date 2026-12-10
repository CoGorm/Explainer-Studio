//! App API v2 (CONTRACT section 9): folders, notes, script editing, settings, origin checks, jobs.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::Router;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tower::ServiceExt;
use xp_serve::{router, AppState, ServeOptions};

struct Fx {
    tmp: tempfile::TempDir,
    opts: ServeOptions,
    app: Router,
}

fn write(p: &Path, data: &str) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, data).unwrap();
}

const DEMO: &str = r#"{"format":"xp/1","slug":"demo","title":"Demo","summary":"S","chapters":[
  {"id":"a","title":"A","cues":[{"id":"a-1","text":"hi"},{"id":"a-2","text":"there"}]},
  {"id":"b","title":"B","cues":[{"id":"b-1","text":"bye"}]}]}"#;

const FAKE_XP: &str = r#"#!/bin/sh
echo "$1 $2 $3" >> "__DIR__/order.txt"
echo "args: $*"
case "$1" in
  build)
    echo 'XP-PROGRESS {"stage":"Making narration","done":0,"total":2}' >&2
    if [ "$3" = "--draft" ]; then sleep 30; fi
    sleep 0.3
    echo 'XP-PROGRESS {"stage":"Making narration","done":2,"total":2}' >&2
    ;;
  gen)
    echo "slug: demo"
    echo 'XP-PROGRESS {"stage":"Researching","message":"reading sources"}'
    ;;
  publish)
    echo "publish refused" >&2
    exit 3
    ;;
esac
"#;

const FAKE_CLAUDE: &str = r#"#!/bin/sh
printf '%s' "$2" > "__DIR__/prompt.txt"
printf '%s\n' '{"type":"system","subtype":"init","model":"opus"}'
printf '%s\n' '{"type":"user","message":{"content":[{"type":"tool_result","content":"slug: demo\nXP-PROGRESS {\"stage\":\"Animating chapters\",\"done\":1,\"total\":2}"}]}}'
printf '%s\n' '{"type":"result","duration_ms":1000,"num_turns":2,"is_error":false}'
"#;

fn script(dir: &Path, name: &str, text: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let p = dir.join(name);
    write(&p, &text.replace("__DIR__", &dir.to_string_lossy()));
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    p
}

fn fixture() -> Fx {
    let tmp = tempfile::tempdir().unwrap();
    let lib = tmp.path().join("library");
    let ws = tmp.path().join("workspace");
    write(&lib.join("demo/explainer.json"), DEMO);
    for f in ["index", "shared", "ch-a", "ch-b"] {
        write(&lib.join(format!("demo/scene/{f}.js")), &format!("// {f}\n"));
    }
    write(
        &lib.join("demo/timeline.json"),
        r#"{"version":1,"duration":30,"hash":"x","narration":null,
        "cues":[{"id":"a-1","chapter":"a","start":0,"speechEnd":9,"end":10,"audio":null,"text":"hi"},
                {"id":"a-2","chapter":"a","start":10,"speechEnd":19,"end":20,"audio":null,"text":"there"},
                {"id":"b-1","chapter":"b","start":20,"speechEnd":29,"end":30,"audio":null,"text":"bye"}],
        "chapters":[{"id":"a","title":"A","start":0,"end":20},{"id":"b","title":"B","start":20,"end":30}]}"#,
    );
    write(
        &lib.join("est/explainer.json"),
        r#"{"format":"xp/1","slug":"est","title":"Est","chapters":[
          {"id":"x","title":"X","cues":[{"id":"x-1","text":"one"}]},
          {"id":"y","title":"Y","cues":[{"id":"y-1","text":"two"}]}]}"#,
    );
    std::fs::create_dir_all(&ws).unwrap();
    let bin = tmp.path().join("bin");
    let opts = ServeOptions {
        library: lib,
        workspace: Some(ws),
        config_dir: Some(tmp.path().join("config")),
        xp_exe: Some(script(&bin, "fake-xp", FAKE_XP)),
        claude_exe: Some(script(&bin, "fake-claude", FAKE_CLAUDE)),
        ..Default::default()
    };
    let app = router(AppState::new(&opts));
    Fx { tmp, opts, app }
}

async fn call(app: &Router, method: &str, uri: &str, body: Option<Value>, headers: &[(&str, &str)]) -> (StatusCode, Value, String) {
    let mut req = Request::builder().method(method).uri(uri).header("host", "127.0.0.1:7420");
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    let body = match body {
        Some(v) => {
            req = req.header("content-type", "application/json");
            Body::from(v.to_string())
        }
        None => Body::empty(),
    };
    let r = app.clone().oneshot(req.body(body).unwrap()).await.unwrap();
    let status = r.status();
    let bytes = r.into_body().collect().await.unwrap().to_bytes();
    let text = String::from_utf8_lossy(&bytes).to_string();
    (status, serde_json::from_str(&text).unwrap_or(Value::Null), text)
}

async fn get(app: &Router, uri: &str) -> Value {
    let (s, v, t) = call(app, "GET", uri, None, &[]).await;
    assert_eq!(s, StatusCode::OK, "{uri}: {t}");
    v
}

fn item<'a>(list: &'a Value, slug: &str) -> &'a Value {
    list.as_array().unwrap().iter().find(|p| p["slug"] == slug).unwrap()
}

#[tokio::test]
async fn folders() {
    let f = fixture();
    let a = &f.app;
    let lib = get(a, "/api/library").await;
    assert_eq!(item(&lib, "demo")["folder"], "");
    assert_eq!(item(&lib, "demo")["jobs"], 0);
    assert_eq!(item(&lib, "demo")["source"], "library");

    let (s, _, _) = call(a, "POST", "/api/folders", Some(json!({"path":"Hardware"})), &[]).await;
    assert_eq!(s, StatusCode::CREATED);
    let (s, v, _) = call(a, "PUT", "/api/p/demo/folder", Some(json!({"folder":"Networking/Protocols"})), &[]).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["folder"], "Networking/Protocols");
    assert_eq!(get(a, "/api/folders").await["folders"], json!(["Hardware", "Networking", "Networking/Protocols"]));
    assert_eq!(item(&get(a, "/api/library").await, "demo")["folder"], "Networking/Protocols");
    let ix: Value = serde_json::from_str(&std::fs::read_to_string(f.opts.library.join(".xp/library.json")).unwrap()).unwrap();
    assert_eq!(ix["version"], 1);
    assert_eq!(ix["items"]["demo"]["folder"], "Networking/Protocols");

    // Deleting a folder moves its items to the parent.
    let (s, _, _) = call(a, "DELETE", "/api/folders", Some(json!({"path":"Networking/Protocols"})), &[]).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(item(&get(a, "/api/library").await, "demo")["folder"], "Networking");
    let (s, _, _) = call(a, "PUT", "/api/p/demo/folder", Some(json!({"folder":""})), &[]).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(item(&get(a, "/api/library").await, "demo")["folder"], "");

    // Errors.
    let (s, v, _) = call(a, "POST", "/api/folders", Some(json!({"path":"a/../b"})), &[]).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert!(v["error"].is_string());
    assert_eq!(call(a, "PUT", "/api/p/nope/folder", Some(json!({"folder":"X"})), &[]).await.0, StatusCode::NOT_FOUND);
    assert_eq!(call(a, "DELETE", "/api/folders", Some(json!({"path":"Nope"})), &[]).await.0, StatusCode::NOT_FOUND);
    assert_eq!(call(a, "POST", "/api/folders", Some(json!({"nope":1})), &[]).await.0, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn notes_crud_and_cue_lookup() {
    let f = fixture();
    let a = &f.app;
    assert_eq!(get(a, "/api/p/demo/notes").await["notes"], json!([]));

    let (s, n1, t) = call(a, "POST", "/api/p/demo/notes", Some(json!({"t": 12.5, "text": "Arrow label is too small"})), &[]).await;
    assert_eq!(s, StatusCode::CREATED, "{t}");
    assert_eq!(n1["cue"], "a-2");
    assert_eq!(n1["chapter"], "a");
    assert_eq!(n1["resolved"], false);
    let id = n1["id"].as_str().unwrap().to_string();
    assert!(id.starts_with("n-") && id.len() == 10, "{id}");
    let (_, n2, _) = call(a, "POST", "/api/p/demo/notes", Some(json!({"t": 25, "text": "Too fast"})), &[]).await;
    assert_eq!(n2["cue"], "b-1");
    assert_eq!(n2["chapter"], "b");
    let (_, n0, _) = call(a, "POST", "/api/p/demo/notes", Some(json!({"t": 1, "text": "Intro"})), &[]).await;

    // Sorted by t.
    let notes = get(a, "/api/p/demo/notes").await["notes"].clone();
    let ts: Vec<f64> = notes.as_array().unwrap().iter().map(|n| n["t"].as_f64().unwrap()).collect();
    assert_eq!(ts, vec![1.0, 12.5, 25.0]);
    assert!(f.opts.library.join("demo/notes.json").is_file());

    let (s, p, _) = call(a, "PATCH", &format!("/api/p/demo/notes/{id}"), Some(json!({"resolved": true, "text": "Bigger label"})), &[]).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(p["resolved"], true);
    assert_eq!(p["text"], "Bigger label");
    assert_eq!(p["cue"], "a-2");

    let (s, _, _) = call(a, "DELETE", &format!("/api/p/demo/notes/{}", n0["id"].as_str().unwrap()), None, &[]).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert_eq!(get(a, "/api/p/demo/notes").await["notes"].as_array().unwrap().len(), 2);
    assert_eq!(call(a, "DELETE", "/api/p/demo/notes/n-00000000", None, &[]).await.0, StatusCode::NOT_FOUND);
    assert_eq!(call(a, "PATCH", "/api/p/demo/notes/n-00000000", Some(json!({"resolved":true})), &[]).await.0, StatusCode::NOT_FOUND);
    assert_eq!(call(a, "POST", "/api/p/demo/notes", Some(json!({"t": 1, "text": "  "})), &[]).await.0, StatusCode::BAD_REQUEST);
    assert_eq!(call(a, "POST", "/api/p/missing/notes", Some(json!({"t": 1, "text": "x"})), &[]).await.0, StatusCode::NOT_FOUND);

    // Without timeline.json the cue comes from estimated timings (1 s + 0.35 s gap per short cue).
    let (_, e, _) = call(a, "POST", "/api/p/est/notes", Some(json!({"t": 1.5, "text": "x"})), &[]).await;
    assert_eq!(e["cue"], "y-1");
    assert_eq!(e["chapter"], "y");
}

#[tokio::test]
async fn manifest_put_validate_and_scene() {
    let f = fixture();
    let a = &f.app;
    let mut m: Value = serde_json::from_str(DEMO).unwrap();
    m["title"] = "Demo, edited".into();
    let (s, v, t) = call(a, "PUT", "/api/p/demo/manifest", Some(m.clone()), &[]).await;
    assert_eq!(s, StatusCode::OK, "{t}");
    assert_eq!(v["ok"], true);
    assert_eq!(v["stale"], true); // the fixture timeline's hash does not match
    let text = std::fs::read_to_string(f.opts.library.join("demo/explainer.json")).unwrap();
    assert!(text.ends_with("}\n") && text.contains("\n  \"title\": \"Demo, edited\""), "{text}");
    assert_eq!(get(a, "/api/p/demo").await["manifest"]["title"], "Demo, edited");

    // Schema failure: 422 with issues, file untouched.
    let mut bad = m.clone();
    bad["chapters"][0]["cues"][0]["text"] = json!(5);
    let (s, v, _) = call(a, "PUT", "/api/p/demo/manifest", Some(bad), &[]).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(v["error"].is_string());
    assert_eq!(v["issues"][0]["layer"], 1);
    assert_eq!(std::fs::read_to_string(f.opts.library.join("demo/explainer.json")).unwrap(), text);
    let mut renamed = m.clone();
    renamed["slug"] = "other".into();
    let (s, v, _) = call(a, "PUT", "/api/p/demo/manifest", Some(renamed), &[]).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(v["issues"][0]["code"], "slug");
    assert_eq!(call(a, "PUT", "/api/p/missing/manifest", Some(m.clone()), &[]).await.0, StatusCode::NOT_FOUND);

    // Workspace copy wins for edits.
    let ws = f.opts.workspace.as_ref().unwrap().join("demo");
    write(&ws.join("explainer.json"), DEMO);
    m["title"] = "WS edit".into();
    call(a, "PUT", "/api/p/demo/manifest", Some(m.clone()), &[]).await;
    assert!(std::fs::read_to_string(ws.join("explainer.json")).unwrap().contains("WS edit"));
    assert!(!std::fs::read_to_string(f.opts.library.join("demo/explainer.json")).unwrap().contains("WS edit"));
    std::fs::remove_dir_all(&ws).unwrap();

    // Validate returns the xp validate --json report.
    let v = get(a, "/api/p/demo/validate").await;
    assert!(v["ok"].is_boolean() && v["errors"].is_array() && v["warnings"].is_array(), "{v}");

    // Scene files.
    let (s, _, t) = call(a, "GET", "/api/p/demo/scene/ch-a", None, &[]).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(t, "// ch-a\n");
    assert_eq!(call(a, "GET", "/api/p/demo/scene/shared.js", None, &[]).await.2, "// shared\n");
    for bad in ["..%2Fexplainer", "CH-A", "a.b", "ch_a"] {
        assert_eq!(call(a, "GET", &format!("/api/p/demo/scene/{bad}"), None, &[]).await.0, StatusCode::BAD_REQUEST, "{bad}");
    }
    assert_eq!(call(a, "GET", "/api/p/demo/scene/nope", None, &[]).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn settings_roundtrip() {
    let f = fixture();
    let a = &f.app;
    assert_eq!(get(a, "/api/settings").await, json!({"theme":"system","defaultQuality":"standard"}));
    let (s, _, _) = call(a, "PUT", "/api/settings", Some(json!({"theme":"dark","defaultQuality":"best"})), &[]).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(get(a, "/api/settings").await, json!({"theme":"dark","defaultQuality":"best"}));
    assert!(f.tmp.path().join("config/gui.json").is_file());
    assert_eq!(call(a, "PUT", "/api/settings", Some(json!({"theme":"pink"})), &[]).await.0, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn origin_check_on_writes() {
    let f = fixture();
    let a = &f.app;
    let body = Some(json!({"path":"X"}));
    let (s, v, _) = call(a, "POST", "/api/folders", body.clone(), &[("origin", "http://evil.example")]).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert!(v["error"].is_string());
    let (s, _, _) = call(a, "POST", "/api/jobs", Some(json!({"kind":"build","params":{"slug":"demo"}})), &[("origin", "null")]).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(call(a, "DELETE", "/api/p/demo/notes/n-1", None, &[("origin", "http://localhost:7420")]).await.0, StatusCode::FORBIDDEN);
    // Same origin and no origin are fine; GETs are never checked.
    assert_eq!(call(a, "POST", "/api/folders", body.clone(), &[("origin", "http://127.0.0.1:7420")]).await.0, StatusCode::CREATED);
    assert_eq!(call(a, "POST", "/api/folders", body, &[]).await.0, StatusCode::CREATED);
    assert_eq!(call(a, "GET", "/api/folders", None, &[("origin", "http://evil.example")]).await.0, StatusCode::OK);
    assert_eq!(get(a, "/api/jobs").await["jobs"], json!([]));
}

async fn wait_job(a: &Router, id: &str, pred: impl Fn(&Value) -> bool) -> Value {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    loop {
        let j = get(a, &format!("/api/jobs/{id}")).await;
        if pred(&j) {
            return j;
        }
        assert!(tokio::time::Instant::now() < deadline, "timed out waiting for job: {j}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

fn finished(j: &Value) -> bool {
    !matches!(j["state"].as_str(), Some("queued") | Some("running"))
}

async fn submit(a: &Router, body: Value) -> Value {
    let (s, v, t) = call(a, "POST", "/api/jobs", Some(body), &[]).await;
    assert_eq!(s, StatusCode::CREATED, "{t}");
    v
}

#[tokio::test]
async fn jobs_queue_progress_and_persistence() {
    let f = fixture();
    let a = &f.app;
    let j1 = submit(a, json!({"kind":"build","params":{"slug":"demo"}})).await;
    assert_eq!(j1["state"], "queued");
    assert_eq!(j1["slug"], "demo");
    assert_eq!(j1["title"], "Demo");
    assert!(j1["id"].as_str().unwrap().starts_with("j-"));
    let j2 = submit(a, json!({"kind":"publish","params":{"slug":"demo"}})).await;
    let j3 = submit(a, json!({"kind":"gen","params":{"topic":"How a CPU cache works","quality":"draft","folder":"Inbox"}})).await;
    assert_eq!(j3["title"], "How a CPU cache works");
    assert_eq!(j3["slug"], Value::Null);
    let (_, j2now, _) = call(a, "GET", &format!("/api/jobs/{}", j2["id"].as_str().unwrap()), None, &[]).await;
    assert_eq!(j2now["state"], "queued");
    assert_eq!(item(&get(a, "/api/library").await, "demo")["jobs"], 2);

    let id1 = j1["id"].as_str().unwrap();
    let id2 = j2["id"].as_str().unwrap();
    let id3 = j3["id"].as_str().unwrap();
    let r1 = wait_job(a, id1, finished).await;
    assert_eq!(r1["state"], "done", "{r1}");
    assert_eq!(r1["exitCode"], 0);
    assert_eq!(r1["stage"], "Making narration");
    assert_eq!(r1["progress"], json!({"done":2,"total":2}));
    assert!(r1["started"].as_u64().is_some() && r1["finished"].as_u64().is_some());
    let r2 = wait_job(a, id2, finished).await;
    assert_eq!(r2["state"], "failed");
    assert_eq!(r2["exitCode"], 3);
    assert_eq!(r2["message"], "publish refused");
    let r3 = wait_job(a, id3, |j| finished(j) && j["state"] == "done").await;
    assert_eq!(r3["slug"], "demo");
    assert_eq!(r3["stage"], "Researching");
    assert_eq!(r3["message"], "reading sources");

    // FIFO, one at a time.
    let order = std::fs::read_to_string(f.tmp.path().join("bin/order.txt")).unwrap();
    let kinds: Vec<&str> = order.lines().map(|l| l.split(' ').next().unwrap()).collect();
    assert_eq!(kinds, vec!["build", "publish", "gen"]);
    assert!(order.contains("gen How a CPU cache works"), "{order}");

    // The gen job's folder is assigned when it finishes.
    let ws_lib = get(a, "/api/library").await;
    assert_eq!(item(&ws_lib, "demo")["folder"], "Inbox");
    assert_eq!(item(&ws_lib, "demo")["jobs"], 0);

    // Logs, with offsets.
    let (s, _, log) = call(a, "GET", &format!("/api/jobs/{id1}/log"), None, &[]).await;
    assert_eq!(s, StatusCode::OK);
    assert!(log.contains("args: build demo") && log.contains("XP-PROGRESS"), "{log}");
    let r = a
        .clone()
        .oneshot(Request::builder().uri(format!("/api/jobs/{id1}/log?from=5")).body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(r.headers()["x-log-size"].to_str().unwrap(), log.len().to_string());
    let tail = r.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(&tail[..], &log.as_bytes()[5..]);

    // Newest first.
    let list = get(a, "/api/jobs").await["jobs"].clone();
    let ids: Vec<&str> = list.as_array().unwrap().iter().map(|j| j["id"].as_str().unwrap()).collect();
    assert_eq!(ids, vec![id3, id2, id1]);

    // Persistence: a fresh server sees the same jobs.
    let a2 = router(AppState::new(&f.opts));
    let list2 = get(&a2, "/api/jobs").await["jobs"].clone();
    assert_eq!(list2.as_array().unwrap().len(), 3);
    assert_eq!(get(&a2, &format!("/api/jobs/{id2}")).await["state"], "failed");

    // Bad requests.
    for body in [
        json!({"kind":"nope"}),
        json!({"kind":"build","params":{"slug":"missing"}}),
        json!({"kind":"gen","params":{}}),
        json!({"kind":"gen","params":{"topic":"x","quality":"ultra"}}),
        json!({"kind":"revise","params":{"slug":"demo"}}),
    ] {
        assert_eq!(call(a, "POST", "/api/jobs", Some(body.clone()), &[]).await.0, StatusCode::BAD_REQUEST, "{body}");
    }
    assert_eq!(call(a, "GET", "/api/jobs/j-00000000", None, &[]).await.0, StatusCode::NOT_FOUND);
    assert_eq!(call(a, "POST", &format!("/api/jobs/{id1}/cancel"), None, &[]).await.0, StatusCode::CONFLICT);
}

#[tokio::test]
async fn jobs_cancel_running_and_queued() {
    let f = fixture();
    let a = &f.app;
    let slow = submit(a, json!({"kind":"build","params":{"slug":"demo","draft":true}})).await;
    let queued = submit(a, json!({"kind":"build","params":{"slug":"demo"}})).await;
    let sid = slow["id"].as_str().unwrap();
    let qid = queued["id"].as_str().unwrap();
    wait_job(a, sid, |j| j["state"] == "running" && j["progress"]["total"] == 2).await;

    let (s, q, _) = call(a, "POST", &format!("/api/jobs/{qid}/cancel"), None, &[]).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(q["state"], "cancelled");

    let t0 = std::time::Instant::now();
    let (s, _, _) = call(a, "POST", &format!("/api/jobs/{sid}/cancel"), None, &[]).await;
    assert_eq!(s, StatusCode::OK);
    let r = wait_job(a, sid, finished).await;
    assert_eq!(r["state"], "cancelled", "{r}");
    assert!(t0.elapsed() < Duration::from_secs(4), "SIGTERM should stop the job quickly");
    // The cancelled queued job never ran.
    let order = std::fs::read_to_string(f.tmp.path().join("bin/order.txt")).unwrap();
    assert_eq!(order.lines().count(), 1, "{order}");
}

#[tokio::test]
async fn revise_with_notes_and_job_events() {
    let f = fixture();
    let state = AppState::new(&f.opts);
    let mut rx = state.app_events().subscribe();
    let a = router(state);
    let (_, n1, _) = call(&a, "POST", "/api/p/demo/notes", Some(json!({"t": 12, "text": "Label too small"})), &[]).await;
    let (_, n2, _) = call(&a, "POST", "/api/p/demo/notes", Some(json!({"t": 25, "text": "Other chapter"})), &[]).await;
    let j = submit(&a, json!({"kind":"revise","params":{"slug":"demo","chapter":"a","useNotes":true,"instructions":"Make it clearer"}})).await;
    let r = wait_job(&a, j["id"].as_str().unwrap(), finished).await;
    assert_eq!(r["state"], "done", "{r}");
    assert_eq!(r["stage"], "Animating chapters");
    assert_eq!(r["progress"], json!({"done":1,"total":2}));

    let prompt = std::fs::read_to_string(f.tmp.path().join("bin/prompt.txt")).unwrap();
    assert!(prompt.starts_with("/explainer-revise demo (scope: chapter a) Make it clearer"), "{prompt}");
    assert!(prompt.contains("Label too small") && !prompt.contains("Other chapter"), "{prompt}");
    let notes = get(&a, "/api/p/demo/notes").await["notes"].clone();
    let by_id = |id: &Value| notes.as_array().unwrap().iter().find(|n| n["id"] == *id).unwrap().clone();
    assert_eq!(by_id(&n1["id"])["resolved"], true);
    assert_eq!(by_id(&n2["id"])["resolved"], false);

    // Readable log for stream-json output.
    let (_, _, log) = call(&a, "GET", &format!("/api/jobs/{}/log", j["id"].as_str().unwrap()), None, &[]).await;
    assert!(log.contains("session started (model opus)") && log.contains("XP-PROGRESS"), "{log}");

    // Typed events were broadcast.
    let mut kinds = std::collections::BTreeSet::new();
    while let Ok(ev) = rx.try_recv() {
        kinds.insert(ev.name());
    }
    assert!(kinds.contains("job") && kinds.contains("notes"), "{kinds:?}");
}

#[tokio::test]
async fn restart_marks_running_jobs_failed() {
    let f = fixture();
    let dir = f.opts.workspace.as_ref().unwrap().join(".xp");
    write(
        &dir.join("jobs.json"),
        &json!({"version":1,"jobs":[{"id":"j-0000aaaa","kind":"build","params":{"slug":"demo"},"slug":"demo",
            "title":"Demo","state":"running","stage":"Making narration","progress":{"done":1,"total":3},
            "message":null,"created":1,"started":2,"finished":null,"exitCode":null}]})
        .to_string(),
    );
    let a = router(AppState::new(&f.opts));
    let j = get(&a, "/api/jobs/j-0000aaaa").await;
    assert_eq!(j["state"], "failed");
    assert_eq!(j["message"], "server restarted");
    assert!(j["finished"].as_u64().is_some());
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("jobs.json")).unwrap()).unwrap();
    assert_eq!(saved["jobs"][0]["state"], "failed");
}

#[tokio::test]
async fn sse_carries_notes_and_job_events() {
    let f = fixture();
    let state = AppState::new(&f.opts);
    let tx = state.app_events();
    let a = router(state);
    let r = a.clone().oneshot(Request::builder().uri("/api/events").body(Body::empty()).unwrap()).await.unwrap();
    let mut b = r.into_body();
    tx.send(xp_serve::ServerEvent::Notes { slug: "demo".into() }).unwrap();
    let frame = tokio::time::timeout(Duration::from_secs(2), b.frame()).await.unwrap().unwrap().unwrap();
    let text = String::from_utf8(frame.into_data().unwrap().to_vec()).unwrap();
    assert!(text.contains("event: notes") && text.contains(r#"data: {"slug":"demo"}"#), "{text}");
    tx.send(xp_serve::ServerEvent::Job(json!({"id":"j-1","state":"running"}))).unwrap();
    let frame = tokio::time::timeout(Duration::from_secs(2), b.frame()).await.unwrap().unwrap().unwrap();
    let text = String::from_utf8(frame.into_data().unwrap().to_vec()).unwrap();
    assert!(text.contains("event: job") && text.contains(r#""id":"j-1""#), "{text}");
}

#[tokio::test]
async fn pinned_notes_and_joined_chapter_revise() {
    let f = fixture();
    let a = &f.app;
    // A note pinned to a point on the frame keeps its stage position.
    let (s, n, t) = call(a, "POST", "/api/p/demo/notes", Some(json!({"t": 12, "text": "Label this arrow", "x": 806.44, "y": 335})), &[]).await;
    assert_eq!(s, StatusCode::CREATED, "{t}");
    assert_eq!((n["x"].as_f64(), n["y"].as_f64()), (Some(806.4), Some(335.0)));
    assert_eq!(n["chapter"], "a");
    // Notes without a position leave x/y out.
    let (_, plain, _) = call(a, "POST", "/api/p/demo/notes", Some(json!({"t": 15, "text": "Slower here"})), &[]).await;
    assert!(plain.get("x").is_none(), "{plain}");
    for body in [
        json!({"t": 1, "text": "x", "x": 10}),
        json!({"t": 1, "text": "x", "x": -1, "y": 10}),
        json!({"t": 1, "text": "x", "x": 10, "y": 721}),
    ] {
        assert_eq!(call(a, "POST", "/api/p/demo/notes", Some(body.clone()), &[]).await.0, StatusCode::BAD_REQUEST, "{body}");
    }

    // Hold the queue with a slow job, then ask twice for the same chapter fix: one job.
    let slow = submit(a, json!({"kind":"build","params":{"slug":"demo","draft":true}})).await;
    let r1 = submit(a, json!({"kind":"revise","params":{"slug":"demo","chapter":"a","useNotes":true}})).await;
    let (s, r2, _) = call(a, "POST", "/api/jobs", Some(json!({"kind":"revise","params":{"slug":"demo","chapter":"a","useNotes":true}})), &[]).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(r2["id"], r1["id"]);
    // Another chapter, or explicit instructions, queue their own job.
    let other = submit(a, json!({"kind":"revise","params":{"slug":"demo","chapter":"b","useNotes":true,"instructions":"x"}})).await;
    assert_ne!(other["id"], r1["id"]);
    call(a, "POST", &format!("/api/jobs/{}/cancel", other["id"].as_str().unwrap()), None, &[]).await;
    call(a, "POST", &format!("/api/jobs/{}/cancel", slow["id"].as_str().unwrap()), None, &[]).await;

    let r = wait_job(a, r1["id"].as_str().unwrap(), finished).await;
    assert_eq!(r["state"], "done", "{r}");
    let prompt = std::fs::read_to_string(f.tmp.path().join("bin/prompt.txt")).unwrap();
    assert!(prompt.starts_with("/explainer-revise demo (scope: chapter a)\n"), "{prompt}");
    assert!(prompt.contains("1280 x 720 stage"), "{prompt}");
    let id = n["id"].as_str().unwrap();
    assert!(prompt.contains(&format!("- [{id}] (t=12.0, chapter a, cue a-2, at x=806 y=335) Label this arrow")), "{prompt}");
    assert!(prompt.contains("Slower here"), "{prompt}");
}
