//! Job runner (CONTRACT section 9): gen / build / revise / publish as child processes of
//! `xp serve`, one at a time in FIFO order, persisted in `<workspace>/.xp/jobs.json` with logs
//! in `<workspace>/.xp/jobs/<id>.log`.

use crate::store::{to_value, ServerEvent, Store};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
use tokio::sync::{mpsc, oneshot, Notify};
use xp_core::progress::{self, Signal};
use xp_core::util::{now_secs, short_id, write_json_atomic};

pub const JOBS_FILE: &str = "jobs.json";
/// Finished jobs kept in jobs.json.
pub const KEEP_FINISHED: usize = 50;
/// Grace period between SIGTERM and SIGKILL on cancel.
pub const KILL_GRACE: Duration = Duration::from_secs(5);

pub const QUALITIES: [&str; 3] = ["draft", "standard", "best"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JobState {
    Queued,
    Running,
    Done,
    Failed,
    Cancelled,
}

impl JobState {
    pub fn active(self) -> bool {
        matches!(self, JobState::Queued | JobState::Running)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Counts {
    pub done: u64,
    pub total: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub id: String,
    pub kind: String,
    pub params: Value,
    pub slug: Option<String>,
    pub title: String,
    pub state: JobState,
    pub stage: Option<String>,
    pub progress: Option<Counts>,
    pub message: Option<String>,
    pub created: u64,
    pub started: Option<u64>,
    pub finished: Option<u64>,
    pub exit_code: Option<i32>,
}

#[derive(Serialize, Deserialize)]
struct JobsFile {
    version: u32,
    jobs: Vec<Job>,
}

/// Programs the runner starts.
#[derive(Debug, Clone)]
pub(crate) struct JobPrograms {
    /// `xp` for gen/build/publish (normally the server's own executable).
    pub xp: PathBuf,
    /// `claude` for revise.
    pub claude: PathBuf,
}

struct Running {
    id: String,
    cancel: Arc<Notify>,
}

struct Inner {
    store: Arc<Store>,
    programs: JobPrograms,
    /// All known jobs, oldest first (queue order = this order among queued jobs).
    jobs: Mutex<Vec<Job>>,
    running: Mutex<Option<Running>>,
    wake: Notify,
    worker: AtomicBool,
}

#[derive(Clone)]
pub(crate) struct Jobs {
    inner: Arc<Inner>,
}

/// Error for job requests: 400 (bad params), 404 (no job), 409 (not cancellable).
#[derive(Debug)]
pub(crate) enum JobError {
    Bad(String),
    NotFound,
    Conflict(String),
}

impl Jobs {
    /// Load jobs.json; jobs that were running when the server stopped become failed.
    pub fn load(store: Arc<Store>, programs: JobPrograms) -> Self {
        let path = store.state_dir().join(JOBS_FILE);
        let mut jobs: Vec<Job> = std::fs::read_to_string(&path)
            .ok()
            .and_then(|t| serde_json::from_str::<JobsFile>(&t).ok())
            .map(|f| f.jobs)
            .unwrap_or_default();
        let mut changed = false;
        for j in jobs.iter_mut().filter(|j| j.state == JobState::Running) {
            j.state = JobState::Failed;
            j.message = Some("server restarted".into());
            j.finished = Some(now_secs());
            changed = true;
        }
        jobs.sort_by_key(|j| j.created);
        let me = Jobs {
            inner: Arc::new(Inner {
                store,
                programs,
                jobs: Mutex::new(jobs),
                running: Mutex::new(None),
                wake: Notify::new(),
                worker: AtomicBool::new(false),
            }),
        };
        if changed {
            me.persist();
        }
        me
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Job>> {
        self.inner.jobs.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Start the worker task if it is not running. Needs a tokio runtime.
    pub fn ensure_worker(&self) {
        if self.inner.worker.swap(true, Ordering::SeqCst) {
            return;
        }
        let me = self.clone();
        tokio::spawn(async move { me.worker().await });
    }

    /// Newest first.
    pub fn list(&self) -> Vec<Job> {
        let mut v = self.lock().clone();
        v.reverse();
        v
    }

    pub fn get(&self, id: &str) -> Option<Job> {
        self.lock().iter().find(|j| j.id == id).cloned()
    }

    /// Active jobs per slug.
    pub fn active_counts(&self) -> HashMap<String, usize> {
        let mut m = HashMap::new();
        for j in self.lock().iter().filter(|j| j.state.active()) {
            if let Some(s) = &j.slug {
                *m.entry(s.clone()).or_insert(0) += 1;
            }
        }
        m
    }

    pub fn log_path(&self, id: &str) -> PathBuf {
        self.inner.store.state_dir().join("jobs").join(format!("{id}.log"))
    }

    /// Validate a request and queue it. Returns the job and whether it was already queued:
    /// a notes-only revise (`useNotes`, no `instructions`) for the same package and scope joins
    /// an identical queued job instead of queueing a second one, because the revise prompt is
    /// built from the open notes when the job starts.
    pub fn submit(&self, kind: &str, params: Value) -> Result<(Job, bool), JobError> {
        let store = &self.inner.store;
        let params = if params.is_null() { json!({}) } else { params };
        if !params.is_object() {
            return Err(JobError::Bad("params must be an object".into()));
        }
        let str_param = |k: &str| params.get(k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
        let bool_param = |k: &str| -> Result<bool, JobError> {
            match params.get(k) {
                None | Some(Value::Null) => Ok(false),
                Some(Value::Bool(b)) => Ok(*b),
                Some(_) => Err(JobError::Bad(format!("{k} must be a boolean"))),
            }
        };
        let package = |slug: Option<&str>| -> Result<(String, String), JobError> {
            let slug = slug.ok_or_else(|| JobError::Bad("params.slug is required".into()))?;
            let (dir, _) = store
                .find_package_dir(slug)
                .ok_or_else(|| JobError::Bad(format!("no package '{slug}'")))?;
            let title = xp_core::read_manifest(&dir).map(|m| m.title).unwrap_or_else(|_| slug.to_string());
            Ok((slug.to_string(), title))
        };
        let (norm, slug, title) = match kind {
            "gen" => {
                let topic = str_param("topic").ok_or_else(|| JobError::Bad("params.topic is required".into()))?;
                let quality = match str_param("quality") {
                    Some(q) if QUALITIES.contains(&q) => q.to_string(),
                    Some(q) => return Err(JobError::Bad(format!("unknown quality '{q}'"))),
                    None => crate::api::load_settings(store).default_quality,
                };
                let mut p = json!({ "topic": topic, "quality": quality });
                if let Some(f) = str_param("folder") {
                    let f = xp_core::library::normalize_folder(f).map_err(|e| JobError::Bad(e.to_string()))?;
                    if !f.is_empty() {
                        p["folder"] = f.into();
                    }
                }
                (p, None, topic.to_string())
            }
            "build" => {
                let (slug, title) = package(str_param("slug"))?;
                (json!({ "slug": slug, "draft": bool_param("draft")? }), Some(slug), title)
            }
            "publish" => {
                let (slug, title) = package(str_param("slug"))?;
                (json!({ "slug": slug }), Some(slug), title)
            }
            "revise" => {
                let (slug, title) = package(str_param("slug"))?;
                let use_notes = bool_param("useNotes")?;
                let instructions = str_param("instructions");
                if instructions.is_none() && !use_notes {
                    return Err(JobError::Bad("revise needs params.instructions or useNotes".into()));
                }
                let mut p = json!({ "slug": slug, "useNotes": use_notes });
                for k in ["chapter", "cue"] {
                    if let Some(v) = str_param(k) {
                        if !xp_core::is_valid_id(v) {
                            return Err(JobError::Bad(format!("invalid {k} '{v}'")));
                        }
                        p[k] = v.into();
                    }
                }
                if let Some(i) = instructions {
                    p["instructions"] = i.into();
                }
                (p, Some(slug), title)
            }
            other => return Err(JobError::Bad(format!("unknown job kind '{other}' (expected gen, build, revise or publish)"))),
        };
        if kind == "revise" && norm["useNotes"] == json!(true) && norm.get("instructions").is_none() {
            let existing = self
                .lock()
                .iter()
                .find(|j| j.state == JobState::Queued && j.kind == "revise" && j.params == norm)
                .cloned();
            if let Some(j) = existing {
                return Ok((j, true));
            }
        }
        let job = Job {
            id: short_id("j"),
            kind: kind.to_string(),
            params: norm,
            slug,
            title,
            state: JobState::Queued,
            stage: None,
            progress: None,
            message: None,
            created: now_secs(),
            started: None,
            finished: None,
            exit_code: None,
        };
        self.lock().push(job.clone());
        self.changed(&job);
        self.ensure_worker();
        self.inner.wake.notify_one();
        Ok((job, false))
    }

    /// Cancel: a queued job is taken off the queue, a running one is terminated.
    pub fn cancel(&self, id: &str) -> Result<Job, JobError> {
        let job = {
            let mut jobs = self.lock();
            let j = jobs.iter_mut().find(|j| j.id == id).ok_or(JobError::NotFound)?;
            match j.state {
                JobState::Queued => {
                    j.state = JobState::Cancelled;
                    j.finished = Some(now_secs());
                    j.message = Some("cancelled before it started".into());
                    Some(j.clone())
                }
                JobState::Running => None,
                s => return Err(JobError::Conflict(format!("job is already {}", to_value(&s).as_str().unwrap_or("")))),
            }
        };
        if let Some(j) = job {
            self.changed(&j);
            return Ok(j);
        }
        let running = self.inner.running.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(r) = running.as_ref().filter(|r| r.id == id) {
            r.cancel.notify_one();
        }
        drop(running);
        self.get(id).ok_or(JobError::NotFound)
    }

    /// Update a job in place, persist and broadcast.
    fn update(&self, id: &str, f: impl FnOnce(&mut Job)) -> Option<Job> {
        let job = {
            let mut jobs = self.lock();
            let j = jobs.iter_mut().find(|j| j.id == id)?;
            f(j);
            j.clone()
        };
        self.changed(&job);
        Some(job)
    }

    fn changed(&self, job: &Job) {
        self.persist();
        self.inner.store.emit(ServerEvent::Job(to_value(job)));
    }

    /// Write jobs.json: active jobs plus the last KEEP_FINISHED finished ones.
    fn persist(&self) {
        let snapshot = {
            let mut jobs = self.lock();
            let finished = jobs.iter().filter(|j| !j.state.active()).count();
            if finished > KEEP_FINISHED {
                let mut drop_n = finished - KEEP_FINISHED;
                let dir = self.inner.store.state_dir().join("jobs");
                jobs.retain(|j| {
                    if drop_n > 0 && !j.state.active() {
                        drop_n -= 1;
                        let _ = std::fs::remove_file(dir.join(format!("{}.log", j.id)));
                        false
                    } else {
                        true
                    }
                });
            }
            JobsFile { version: 1, jobs: jobs.clone() }
        };
        let path = self.inner.store.state_dir().join(JOBS_FILE);
        if let Err(e) = write_json_atomic(&path, &snapshot) {
            eprintln!("warning: cannot write {}: {e:#}", path.display());
        }
    }

    async fn worker(self) {
        loop {
            let next = {
                let mut jobs = self.lock();
                jobs.iter_mut().find(|j| j.state == JobState::Queued).map(|j| {
                    j.state = JobState::Running;
                    j.started = Some(now_secs());
                    j.clone()
                })
            };
            match next {
                Some(job) => {
                    self.changed(&job);
                    self.run(job).await;
                }
                None => self.inner.wake.notified().await,
            }
        }
    }

    async fn run(&self, job: Job) {
        let id = job.id.clone();
        let cancel = Arc::new(Notify::new());
        *self.inner.running.lock().unwrap_or_else(|e| e.into_inner()) =
            Some(Running { id: id.clone(), cancel: cancel.clone() });
        let outcome = self.execute(&job, cancel).await;
        *self.inner.running.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let (state, exit_code, message, ctx) = match outcome {
            Ok(o) => {
                let state = if o.cancelled {
                    JobState::Cancelled
                } else if o.success {
                    JobState::Done
                } else {
                    JobState::Failed
                };
                let msg = match state {
                    JobState::Cancelled => Some("cancelled".to_string()),
                    JobState::Failed => Some(o.last_line.clone().map_or_else(
                        || format!("exited with code {}", o.exit_code.map_or("?".into(), |c| c.to_string())),
                        |l| xp_core::claude::truncate(&l, 200),
                    )),
                    _ => None,
                };
                (state, o.exit_code, msg, Some(o.ctx))
            }
            Err(e) => (JobState::Failed, None, Some(format!("{e:#}")), None),
        };
        let job = self
            .update(&id, |j| {
                j.state = state;
                j.exit_code = exit_code;
                j.finished = Some(now_secs());
                if message.is_some() {
                    j.message = message;
                }
            })
            .unwrap_or(job);
        if state == JobState::Done {
            if let Some(ctx) = ctx {
                let me = self.clone();
                let _ = tokio::task::spawn_blocking(move || me.after_success(&job, ctx)).await;
            }
        }
    }

    /// Post-processing of a successful job: folder for gen, resolve notes for revise.
    fn after_success(&self, job: &Job, ctx: RunContext) -> Option<Job> {
        let store = &self.inner.store;
        match job.kind.as_str() {
            "gen" => {
                let slug = job.slug.clone().or_else(|| {
                    newest_package(store.workspace.as_deref()?, job.started.unwrap_or(job.created))
                })?;
                if let Some(folder) = job.params.get("folder").and_then(Value::as_str) {
                    if let Err(e) = store.with_index(|ix| ix.set_folder(&slug, folder)) {
                        eprintln!("warning: cannot assign folder: {e:#}");
                    }
                    store.library_changed(vec![slug.clone()]);
                }
                let title = store
                    .find_package_dir(&slug)
                    .and_then(|(d, _)| xp_core::read_manifest(&d).ok())
                    .map(|m| m.title);
                self.update(&job.id, |j| {
                    j.slug = Some(slug.clone());
                    if let Some(t) = title {
                        j.title = t;
                    }
                })
            }
            "revise" if !ctx.note_ids.is_empty() => {
                let slug = job.slug.clone()?;
                let mut dirs = ctx.note_dirs.clone();
                if let Some((d, _)) = store.find_package_dir(&slug) {
                    if !dirs.contains(&d) {
                        dirs.push(d);
                    }
                }
                for d in dirs.iter().filter(|d| d.join(xp_core::MANIFEST_FILE).is_file()) {
                    let r = store.with_notes(d, |n| {
                        for note in n.notes.iter_mut().filter(|n| ctx.note_ids.contains(&n.id)) {
                            note.resolved = true;
                        }
                        Ok(())
                    });
                    if let Err(e) = r {
                        eprintln!("warning: cannot resolve notes: {e:#}");
                    }
                }
                store.emit(ServerEvent::Notes { slug });
                None
            }
            _ => None,
        }
    }

    /// Build the command line for a job.
    fn command(&self, job: &Job, ctx: &mut RunContext) -> Result<(PathBuf, Vec<String>)> {
        let p = &job.params;
        let s = |k: &str| p.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let xp = self.inner.programs.xp.clone();
        Ok(match job.kind.as_str() {
            "gen" => (xp, vec!["gen".into(), s("topic"), "--quality".into(), s("quality")]),
            "build" => {
                let mut a = vec!["build".into(), s("slug")];
                if p.get("draft").and_then(Value::as_bool).unwrap_or(false) {
                    a.push("--draft".into());
                }
                (xp, a)
            }
            "publish" => (xp, vec!["publish".into(), s("slug")]),
            "revise" => {
                let prompt = self.revise_prompt(job, ctx)?;
                (
                    self.inner.programs.claude.clone(),
                    vec![
                        "-p".into(),
                        prompt,
                        "--permission-mode".into(),
                        "acceptEdits".into(),
                        "--allowedTools".into(),
                        xp_core::claude::ALLOWED_TOOLS.into(),
                        "--output-format".into(),
                        "stream-json".into(),
                        "--verbose".into(),
                    ],
                )
            }
            k => bail!("unknown job kind {k}"),
        })
    }

    fn revise_prompt(&self, job: &Job, ctx: &mut RunContext) -> Result<String> {
        let p = &job.params;
        let slug = p["slug"].as_str().unwrap_or_default();
        let chapter = p.get("chapter").and_then(Value::as_str);
        let cue = p.get("cue").and_then(Value::as_str);
        let mut prompt = format!("/explainer-revise {slug}");
        let scope: Vec<String> = [chapter.map(|c| format!("chapter {c}")), cue.map(|c| format!("cue {c}"))]
            .into_iter()
            .flatten()
            .collect();
        if !scope.is_empty() {
            prompt.push_str(&format!(" (scope: {})", scope.join(", ")));
        }
        if let Some(i) = p.get("instructions").and_then(Value::as_str) {
            prompt.push(' ');
            prompt.push_str(i);
        }
        if p.get("useNotes").and_then(Value::as_bool).unwrap_or(false) {
            let store = &self.inner.store;
            let (dir, _) = store.find_package_dir(slug).context("the package no longer exists")?;
            let notes = xp_core::notes::NotesFile::load(&dir)?;
            let picked: Vec<_> = notes
                .notes
                .iter()
                .filter(|n| !n.resolved)
                .filter(|n| chapter.is_none() || n.chapter.as_deref() == chapter)
                .collect();
            if !picked.is_empty() {
                prompt.push_str("\n\nReview notes from the player (t = seconds into the video):\n");
                if picked.iter().any(|n| n.x.is_some()) {
                    prompt.push_str("(x, y = the point the viewer clicked on the 1280 x 720 stage)\n");
                }
                for n in &picked {
                    prompt.push_str(&n.prompt_line());
                    prompt.push('\n');
                    ctx.note_ids.push(n.id.clone());
                }
                ctx.note_dirs.push(dir);
            } else if p.get("instructions").is_none() {
                bail!("no unresolved notes to revise from");
            }
        }
        Ok(prompt)
    }

    async fn execute(&self, job: &Job, cancel: Arc<Notify>) -> Result<Outcome> {
        let store = self.inner.store.clone();
        let (program, args, ctx) = {
            let me = self.clone();
            let job = job.clone();
            tokio::task::spawn_blocking(move || {
                let mut ctx = RunContext::default();
                me.command(&job, &mut ctx).map(|(p, a)| (p, a, ctx))
            })
            .await
            .context("preparing the job")??
        };

        let log_path = self.log_path(&job.id);
        std::fs::create_dir_all(log_path.parent().context("log dir")?)?;
        let mut log = std::fs::File::create(&log_path)
            .with_context(|| format!("creating {}", log_path.display()))?;
        let shown: Vec<String> = args
            .iter()
            .map(|a| if a.contains('\n') { format!("{:?}", a) } else { a.clone() })
            .collect();
        writeln!(log, "$ {} {}", program.display(), shown.join(" "))?;

        let cwd = store.root.clone().or_else(|| std::env::current_dir().ok()).context("no working directory")?;
        let mut cmd = tokio::process::Command::new(&program);
        cmd.args(&args)
            .current_dir(&cwd)
            .env("XP_PROGRESS", "1")
            .env("XP_LIBRARY", &store.library)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        if let Some(w) = &store.workspace {
            cmd.env("XP_WORKSPACE", w);
        }
        if let Some(r) = &store.root {
            cmd.env("XP_ROOT", r);
        }
        #[cfg(unix)]
        cmd.process_group(0);
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                let msg = format!("cannot start {}: {e}", program.display());
                let _ = writeln!(log, "{msg}");
                bail!(msg);
            }
        };
        let pid = child.id();
        let (tx, mut rx) = mpsc::unbounded_channel::<String>();
        if let Some(out) = child.stdout.take() {
            tokio::spawn(read_lines(out, tx.clone()));
        }
        if let Some(err) = child.stderr.take() {
            tokio::spawn(read_lines(err, tx.clone()));
        }
        drop(tx);
        let (kill_tx, kill_rx) = oneshot::channel::<()>();
        let mut waiter = tokio::spawn(async move {
            tokio::select! {
                st = child.wait() => st,
                Ok(()) = kill_rx => {
                    let _ = child.start_kill();
                    child.wait().await
                }
            }
        });

        let mut kill_tx = Some(kill_tx);
        let mut cancelled = false;
        let mut kill_at: Option<tokio::time::Instant> = None;
        let mut last_line: Option<String> = None;
        let mut lines_open = true;
        let status = loop {
            tokio::select! {
                line = rx.recv(), if lines_open => match line {
                    Some(l) => self.on_line(&job.id, &l, &mut log, &mut last_line),
                    None => lines_open = false,
                },
                st = &mut waiter => break st.context("waiting for the job")?.context("waiting for the job")?,
                _ = cancel.notified(), if !cancelled => {
                    cancelled = true;
                    let _ = writeln!(log, "-- cancel requested: sending SIGTERM");
                    if !terminate(pid) {
                        if let Some(k) = kill_tx.take() { let _ = k.send(()); }
                    }
                    kill_at = Some(tokio::time::Instant::now() + KILL_GRACE);
                    self.update(&job.id, |j| j.message = Some("cancelling".into()));
                }
                _ = sleep_until_opt(kill_at) => {
                    let _ = writeln!(log, "-- still running after {} s: sending SIGKILL", KILL_GRACE.as_secs());
                    kill_group(pid);
                    if let Some(k) = kill_tx.take() { let _ = k.send(()); }
                    kill_at = None;
                }
            }
        };
        // Drain what is left in the pipes (bounded, in case a grandchild keeps them open).
        let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
        while lines_open {
            match tokio::time::timeout_at(deadline, rx.recv()).await {
                Ok(Some(l)) => self.on_line(&job.id, &l, &mut log, &mut last_line),
                _ => lines_open = false,
            }
        }
        let code = status.code();
        let _ = writeln!(log, "-- exited: {}", code.map_or_else(|| status.to_string(), |c| format!("code {c}")));
        Ok(Outcome { success: status.success(), exit_code: code, cancelled, last_line, ctx })
    }

    /// Log one output line and apply any progress signals in it.
    fn on_line(&self, id: &str, line: &str, log: &mut std::fs::File, last: &mut Option<String>) {
        let mut signals = Vec::new();
        let parsed = line.trim_start().starts_with('{').then(|| serde_json::from_str::<Value>(line).ok()).flatten();
        match parsed.filter(|v| v.get("type").is_some()) {
            // claude stream-json (revise): log readable lines, scan tool results for signals.
            Some(ev) => {
                for l in xp_core::claude::describe(&ev) {
                    let _ = writeln!(log, "{l}");
                    *last = Some(l);
                }
                for text in xp_core::claude::tool_result_texts(&ev) {
                    for l in progress::signal_lines(&text) {
                        let _ = writeln!(log, "{l}");
                    }
                    signals.extend(progress::scan_text(&text));
                }
            }
            None => {
                let _ = writeln!(log, "{line}");
                if let Some(s) = progress::parse_line(line) {
                    signals.push(s);
                } else if !line.trim().is_empty() {
                    *last = Some(line.trim().to_string());
                }
            }
        }
        for s in signals {
            self.update(id, |j| apply_signal(j, s));
        }
    }
}

/// Apply a progress signal to a job.
pub(crate) fn apply_signal(j: &mut Job, s: Signal) {
    match s {
        Signal::Slug(slug) => {
            if j.slug.is_none() || j.kind == "gen" {
                j.slug = Some(slug);
            }
        }
        Signal::Progress(p) => {
            if let Some(stage) = p.stage {
                j.stage = Some(stage);
                j.message = p.message;
                j.progress = match (p.done, p.total) {
                    (Some(done), Some(total)) => Some(Counts { done, total }),
                    _ => None,
                };
            } else {
                if p.message.is_some() {
                    j.message = p.message;
                }
                if let (Some(done), Some(total)) = (p.done, p.total) {
                    j.progress = Some(Counts { done, total });
                }
            }
        }
    }
}

#[derive(Default, Clone)]
struct RunContext {
    /// Notes put into a revise prompt (resolved when the job succeeds) and where they live.
    note_ids: Vec<String>,
    note_dirs: Vec<PathBuf>,
}

struct Outcome {
    success: bool,
    exit_code: Option<i32>,
    cancelled: bool,
    last_line: Option<String>,
    ctx: RunContext,
}

async fn read_lines<R: AsyncRead + Unpin>(r: R, tx: mpsc::UnboundedSender<String>) {
    let mut lines = BufReader::new(r).lines();
    loop {
        match lines.next_line().await {
            Ok(Some(l)) => {
                if tx.send(l).is_err() {
                    break;
                }
            }
            Ok(None) => break,
            // Non-UTF-8 output: skip the rest of this stream rather than spin.
            Err(_) => break,
        }
    }
}

async fn sleep_until_opt(at: Option<tokio::time::Instant>) {
    match at {
        Some(t) => tokio::time::sleep_until(t).await,
        None => std::future::pending().await,
    }
}

/// SIGTERM to the job's process group. False if signals are not available.
#[cfg(unix)]
fn terminate(pid: Option<u32>) -> bool {
    match pid {
        // SAFETY: plain syscall; the child leads its own process group (process_group(0)).
        Some(p) => unsafe { libc::killpg(p as libc::pid_t, libc::SIGTERM) == 0 },
        None => false,
    }
}

#[cfg(not(unix))]
fn terminate(_pid: Option<u32>) -> bool {
    false
}

#[cfg(unix)]
fn kill_group(pid: Option<u32>) {
    if let Some(p) = pid {
        // SAFETY: plain syscall on the child's process group.
        unsafe {
            libc::killpg(p as libc::pid_t, libc::SIGKILL);
        }
    }
}

#[cfg(not(unix))]
fn kill_group(_pid: Option<u32>) {}

/// The workspace package created most recently (at or after `since`, unix seconds).
fn newest_package(workspace: &Path, since: u64) -> Option<String> {
    let mut best: Option<(u64, String)> = None;
    for e in std::fs::read_dir(workspace).ok()?.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if !xp_core::is_valid_id(&name) || !p.join(xp_core::MANIFEST_FILE).is_file() {
            continue;
        }
        let t = std::fs::metadata(&p)
            .and_then(|m| m.created().or_else(|_| m.modified()))
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        if t + 1 >= since && best.as_ref().map_or(true, |(bt, _)| t > *bt) {
            best = Some((t, name));
        }
    }
    best.map(|(_, n)| n)
}

/// Resolve the programs: explicit options, then `XP_JOB_EXE` / `XP_CLAUDE_EXE`, then this
/// executable and `claude` on PATH.
pub(crate) fn programs(xp: Option<PathBuf>, claude: Option<PathBuf>) -> JobPrograms {
    let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    JobPrograms {
        xp: xp
            .or_else(|| env("XP_JOB_EXE"))
            .or_else(|| std::env::current_exe().ok())
            .unwrap_or_else(|| PathBuf::from("xp")),
        claude: claude.or_else(|| env("XP_CLAUDE_EXE")).unwrap_or_else(|| PathBuf::from("claude")),
    }
}
