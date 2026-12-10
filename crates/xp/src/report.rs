//! Human-readable output for validation, build progress and doctor.

use xp_tts::{BuildEvent, DoctorReport};
use xp_validate::{Issue, Report};

pub fn print_validation(name: &str, rep: &Report) {
    for e in &rep.errors {
        print_issue("error", e);
    }
    for w in &rep.warnings {
        print_issue("warning", w);
    }
    let plural = |n: usize, word: &str| format!("{n} {word}{}", if n == 1 { "" } else { "s" });
    let status = if rep.ok { "ok" } else { "FAILED" };
    println!(
        "{name}: {status} ({}, {})",
        plural(rep.errors.len(), "error"),
        plural(rep.warnings.len(), "warning")
    );
}

fn print_issue(kind: &str, i: &Issue) {
    let mut scope = Vec::new();
    if let Some(c) = &i.chapter {
        scope.push(format!("chapter {c}"));
    }
    if let Some(c) = &i.cue {
        scope.push(format!("cue {c}"));
    }
    let scope = if scope.is_empty() { String::new() } else { format!(" ({})", scope.join(", ")) };
    println!("{kind}[L{} {}]{scope}: {}", i.layer, i.code, i.message);
    if !i.hint.is_empty() {
        println!("    hint: {}", i.hint);
    }
}

pub fn print_build_event(ev: &BuildEvent) {
    match ev {
        BuildEvent::Started { engine, backend, voice, cues } => {
            println!("engine {engine} ({backend}), voice {voice}, {cues} cues")
        }
        BuildEvent::Clip { id, cached, seconds, index, total } => {
            let tag = if *cached { " (cached)" } else { "" };
            println!("[{index}/{total}] {id} {seconds:.2} s{tag}")
        }
        BuildEvent::Encoding => println!("encoding narration"),
        BuildEvent::Done { duration } => println!("done: {duration:.1} s"),
    }
}

/// `XP-PROGRESS` lines on stderr for the GUI's job runner (only with `XP_PROGRESS=1`).
pub fn print_build_progress(ev: &BuildEvent) {
    use xp_core::progress::Progress;
    let p = match ev {
        BuildEvent::Started { cues, .. } => Progress::stage("Making narration").counts(0, *cues as u64),
        BuildEvent::Clip { index, total, .. } => {
            Progress::stage("Making narration").counts(*index as u64 + 1, *total as u64)
        }
        BuildEvent::Encoding => Progress::stage("Encoding narration"),
        BuildEvent::Done { .. } => Progress::stage("Narration ready"),
    };
    eprintln!("{}", p.line());
}

pub fn print_doctor(rep: &DoctorReport) {
    println!("backends: {}", rep.backends.join(", "));
    for c in &rep.checks {
        let mark = if c.ok { "ok  " } else { "FAIL" };
        println!("{mark} {:<16} {}", c.name, c.detail);
    }
}
