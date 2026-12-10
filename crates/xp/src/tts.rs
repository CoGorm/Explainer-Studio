//! Voice commands: `xp voice` (pick a package's or the default narration voice) and
//! `xp tts bakeoff | say | voices | lint | fix` (compare engines, audition text, fix
//! pronunciation).

use crate::gui;
use anyhow::{bail, Context, Result};
use clap::Subcommand;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::{Command as Proc, ExitCode, Stdio};
use xp_core::lexicon::{self, Entry, LexiconFile};
use xp_core::pronounce::{self, Finding};
use xp_core::{Locations, Package, Voice, LEXICON_FILE};
use xp_tts::bakeoff::{self, BakeoffEvent, BakeoffLine, BakeoffOptions, Candidate, Synth};
use xp_tts::engine;

#[derive(Subcommand)]
pub enum TtsCmd {
    /// Read the same lines with several engines and voices, and open a page to compare them.
    Bakeoff {
        /// Take the lines from this package (its lexicon applies). Default: a built-in sample script.
        pkg: Option<String>,
        /// Comma-separated engine[:voice][@backend], e.g. qwen3:Ryan,chatterbox,kokoro:af_heart@cpu.
        /// Default: every engine with the voices listed under `bakeoff` in its engine.toml.
        #[arg(long, value_delimiter = ',')]
        candidates: Vec<String>,
        /// How many lines to read (spread over the package's cues).
        #[arg(long, default_value_t = 6)]
        lines: usize,
        /// Extra line to read (repeatable). With no package, replaces the sample script.
        #[arg(long = "text")]
        texts: Vec<String>,
        /// Backend for candidates that do not name one: rocm, cuda, vulkan or cpu.
        #[arg(long)]
        backend: Option<String>,
        /// Speaking pace (engines without speed control ignore it). Default: the package's, else 1.0.
        #[arg(long)]
        pace: Option<f64>,
        /// Output folder. Default: <workspace>/.xp/bakeoff/<time>.
        #[arg(short, long)]
        out: Option<PathBuf>,
        /// Open the listening page when done.
        #[arg(long)]
        open: bool,
        /// Print the report as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Speak one piece of text (after the lexicon) to check a pronunciation by ear.
    Say {
        text: String,
        /// Use this package's lexicon and voice.
        #[arg(long)]
        pkg: Option<String>,
        #[arg(long)]
        engine: Option<String>,
        #[arg(long)]
        voice: Option<String>,
        #[arg(long)]
        backend: Option<String>,
        /// Output WAV. Default: <cache>/say/say.wav.
        #[arg(short, long)]
        out: Option<PathBuf>,
        /// Play it (pw-play, paplay, aplay, ffplay or afplay).
        #[arg(long)]
        play: bool,
    },
    /// List engines and their voices.
    Voices {
        /// Only this engine.
        engine: Option<String>,
        /// Start the engine and ask it for every voice it has (slow on first run).
        #[arg(long)]
        probe: bool,
        #[arg(long)]
        backend: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// List words the voice may misread (acronyms, units, symbols, paths) with suggested fixes.
    Lint {
        pkg: String,
        /// Write every suggestion into the package's lexicon.json.
        #[arg(long)]
        fix: bool,
        /// Check against this engine's lexicon entries (default: the package's engine).
        #[arg(long)]
        engine: Option<String>,
        /// Also list mixed-case words (camelCase, WebSocket), which are often read fine.
        #[arg(long)]
        all: bool,
        #[arg(long)]
        json: bool,
    },
    /// Set (or remove) how a word is spoken, in the package's lexicon.json.
    Fix {
        pkg: String,
        word: String,
        /// Spoken form, e.g. "kooda". Omit with --remove.
        say: Option<String>,
        /// Only for this engine (others keep the default spelling).
        #[arg(long)]
        engine: Option<String>,
        /// Write to the shared tts/lexicon.json instead of the package.
        #[arg(long)]
        shared: bool,
        #[arg(long)]
        remove: bool,
        /// Speak a cue that uses the word afterwards (or the word alone).
        #[arg(long)]
        listen: bool,
    },
}

pub fn run(locs: &Locations, cmd: TtsCmd) -> Result<ExitCode> {
    match cmd {
        TtsCmd::Bakeoff { pkg, candidates, lines, texts, backend, pace, out, open, json } => {
            run_bakeoff(locs, pkg.as_deref(), &candidates, lines, texts, backend, pace, out, open, json)?
        }
        TtsCmd::Say { text, pkg, engine, voice, backend, out, play } => {
            say(locs, &text, pkg.as_deref(), engine, voice, backend.as_deref(), out, play)?
        }
        TtsCmd::Voices { engine, probe, backend, json } => voices(locs, engine.as_deref(), probe, backend.as_deref(), json)?,
        TtsCmd::Lint { pkg, fix, engine, all, json } => return lint(locs, &pkg, fix, engine.as_deref(), all, json),
        TtsCmd::Fix { pkg, word, say: spoken, engine, shared, remove, listen } => {
            fix(locs, &pkg, &word, spoken.as_deref(), engine.as_deref(), shared, remove, listen)?
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn lexicon_files(locs: &Locations, pkg: Option<&Package>) -> Result<Vec<LexiconFile>> {
    let mut files = Vec::new();
    if let Some(p) = locs.shared_lexicon() {
        files.push(lexicon::read_file(&p)?);
    }
    if let Some(p) = pkg {
        files.push(lexicon::read_file(&p.path(LEXICON_FILE))?);
    }
    Ok(files)
}

#[allow(clippy::too_many_arguments)]
fn run_bakeoff(
    locs: &Locations,
    pkg: Option<&str>,
    candidates: &[String],
    n_lines: usize,
    texts: Vec<String>,
    backend: Option<String>,
    pace: Option<f64>,
    out: Option<PathBuf>,
    open: bool,
    json_out: bool,
) -> Result<()> {
    let pkg = pkg.map(|p| locs.resolve(p)).transpose()?;
    let mut lines: Vec<BakeoffLine> = Vec::new();
    match &pkg {
        Some(p) => {
            let cues: Vec<_> = p.manifest.cues().map(|(_, c)| c).collect();
            for i in bakeoff::spread(cues.len(), n_lines) {
                lines.push(BakeoffLine { n: 0, text: cues[i].speech_text().to_string(), cue: Some(cues[i].id.clone()) });
            }
        }
        None if texts.is_empty() => lines.extend(
            bakeoff::SAMPLE_LINES.iter().take(n_lines.max(1)).map(|t| BakeoffLine { n: 0, text: t.to_string(), cue: None }),
        ),
        None => {}
    }
    lines.extend(texts.into_iter().map(|t| BakeoffLine { n: 0, text: t, cue: None }));
    for (i, l) in lines.iter_mut().enumerate() {
        l.n = i + 1;
    }
    let candidates: Vec<Candidate> = if candidates.is_empty() {
        bakeoff::default_candidates(locs)
    } else {
        candidates.iter().map(|c| Candidate::parse(c)).collect::<Result<_>>()?
    };
    let out = out.unwrap_or_else(|| {
        locs.workspace.join(".xp").join("bakeoff").join(xp_core::util::now_secs().to_string())
    });
    let opts = BakeoffOptions {
        candidates,
        lexicon: lexicon_files(locs, pkg.as_ref())?,
        package: pkg.as_ref().map(|p| p.slug().to_string()),
        pace: pace.unwrap_or_else(|| pkg.as_ref().map_or(1.0, |p| p.manifest.voice.pace)),
        lines,
        backend,
        out,
    };
    eprintln!(
        "bake-off: {} lines x {} voices -> {}",
        opts.lines.len(),
        opts.candidates.len(),
        opts.out.display()
    );
    let label = |c: &Candidate| {
        let mut s = c.engine.clone();
        if !c.voice.is_empty() {
            s = format!("{s}:{}", c.voice);
        }
        s
    };
    let report = bakeoff::bakeoff(locs, &opts, &mut |ev| match ev {
        BakeoffEvent::Loading { candidate } if !engine::is_builtin(&candidate.engine) => eprintln!(
            "{}: starting (the first run installs the engine and downloads the model, which can take a while)",
            label(candidate)
        ),
        BakeoffEvent::Loading { .. } => {}
        BakeoffEvent::Loaded { candidate, backend, seconds } => {
            eprintln!("{}: ready on {backend} in {seconds:.1}s", label(candidate))
        }
        BakeoffEvent::Clip { candidate, n, total, seconds, synth_seconds } => eprintln!(
            "{}: line {n}/{total}: {seconds:.1}s of audio in {synth_seconds:.1}s",
            label(candidate)
        ),
        BakeoffEvent::Failed { candidate, error } => eprintln!("{}: FAILED: {error}", label(candidate)),
    })?;
    let page = opts.out.join("index.html");
    if json_out {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!("{:<34} {:>8} {:>9} {:>7}  status", "voice", "backend", "load (s)", "RTF");
        for c in &report.candidates {
            println!(
                "{:<34} {:>8} {:>9} {:>7}  {}",
                format!("{}:{}", c.engine, c.voice),
                c.backend.as_deref().unwrap_or("-"),
                format!("{:.1}", c.load_seconds),
                c.rtf.map(|r| format!("{r:.2}")).unwrap_or_else(|| "-".into()),
                if c.ok { "ok".to_string() } else { first_line(c.error.as_deref().unwrap_or("failed")) }
            );
        }
        println!("listen: {}", page.display());
    }
    if open {
        gui::open_browser(&format!("file://{}", abs(&page).display()))?;
    }
    if report.candidates.iter().all(|c| !c.ok) {
        bail!("every candidate failed (see above)");
    }
    Ok(())
}

fn first_line(s: &str) -> String {
    let l = s.lines().next().unwrap_or("");
    if l.chars().count() > 90 {
        format!("{}…", l.chars().take(90).collect::<String>())
    } else {
        l.to_string()
    }
}

fn abs(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

#[allow(clippy::too_many_arguments)]
fn say(
    locs: &Locations,
    text: &str,
    pkg: Option<&str>,
    engine_opt: Option<String>,
    voice_opt: Option<String>,
    backend: Option<&str>,
    out: Option<PathBuf>,
    play: bool,
) -> Result<()> {
    let pkg = pkg.map(|p| locs.resolve(p)).transpose()?;
    let base = pkg.as_ref().map(|p| p.manifest.voice.clone()).or_else(default_voice).unwrap_or_default();
    let voice = engine::resolve_voice(&base, false, engine_opt.as_deref(), voice_opt.as_deref(), |e| {
        engine::default_voice_for(locs, e)
    })?;
    let lex = xp_core::Lexicon::from_files(&lexicon_files(locs, pkg.as_ref())?, Some(&voice.engine));
    let spoken = lex.apply(text);
    if spoken != text {
        println!("spoken as: {spoken}");
    }
    for h in pronounce::scan(text, &lex) {
        println!(
            "note: \"{}\" may be misread ({}){}",
            h.word,
            h.kind.label(),
            h.suggestion.map(|s| format!("; try `xp tts fix <slug> \"{}\" \"{s}\"`", h.word)).unwrap_or_default()
        );
    }
    let out = out.unwrap_or_else(|| xp_tts::util::cache_dir().join("say").join("say.wav"));
    let mut synth = Synth::open(locs, &voice.engine, backend)?;
    let secs = synth.clip("say", &spoken, &voice.voice, voice.pace, &out);
    synth.close();
    let secs = secs?;
    println!("{} ({}, {}): {secs:.2}s -> {}", voice.engine, voice.voice, voice.pace, out.display());
    if play {
        play_wav(&out)?;
    }
    Ok(())
}

fn play_wav(path: &Path) -> Result<()> {
    let players: &[(&str, &[&str])] = &[
        ("pw-play", &[]),
        ("paplay", &[]),
        ("aplay", &["-q"]),
        ("ffplay", &["-nodisp", "-autoexit", "-loglevel", "error"]),
        ("afplay", &[]),
    ];
    for (prog, args) in players {
        if gui::find_program(prog).is_some() {
            let st = Proc::new(prog).args(*args).arg(path).stdin(Stdio::null()).status()?;
            if st.success() {
                return Ok(());
            }
        }
    }
    bail!("no audio player found (tried pw-play, paplay, aplay, ffplay, afplay); open {} yourself", path.display())
}

fn default_voice() -> Option<Voice> {
    xp_tts::backend::configured_voice()
}

/// The user's default voice with an empty voice id filled from the engine.
pub fn user_default_voice(locs: &Locations) -> Option<Voice> {
    let mut v = default_voice()?;
    if v.voice.is_empty() {
        v.voice = engine::default_voice_for(locs, &v.engine).ok()?;
    }
    Some(v)
}

fn voices(locs: &Locations, only: Option<&str>, probe: bool, backend: Option<&str>, json_out: bool) -> Result<()> {
    let mut rows = Vec::new();
    for name in xp_tts::engines(locs) {
        if only.is_some_and(|o| o != name) || engine::is_builtin(&name) && only.is_none() {
            continue;
        }
        let (default, backends, mut voices) = if engine::is_builtin(&name) {
            (name.clone(), vec!["cpu".to_string()], vec![name.clone()])
        } else {
            let e = engine::load_engine(locs, &name)?;
            (e.config.default_voice.clone(), e.config.backends.clone(), e.known_voices())
        };
        if probe {
            let mut s = Synth::open(locs, &name, backend)?;
            let r = s.voices();
            s.close();
            voices = r?;
        }
        rows.push(json!({"engine": name, "defaultVoice": default, "backends": backends, "voices": voices}));
    }
    if only.is_some() && rows.is_empty() {
        bail!("unknown engine '{}'; available: {}", only.unwrap_or_default(), xp_tts::engines(locs).join(", "));
    }
    if json_out {
        println!("{}", serde_json::to_string_pretty(&json!({"engines": rows, "default": user_default_voice(locs)}))?);
        return Ok(());
    }
    for r in &rows {
        println!("{} (backends: {})", r["engine"].as_str().unwrap_or(""), join(&r["backends"]));
        println!("  default: {}", r["defaultVoice"].as_str().unwrap_or(""));
        println!("  voices:  {}", join(&r["voices"]));
    }
    match user_default_voice(locs) {
        Some(v) => println!("your default for new explainers: {} {} (pace {})", v.engine, v.voice, v.pace),
        None => println!("your default for new explainers: kokoro af_heart (set one with `xp voice --default --engine E --voice V`)"),
    }
    Ok(())
}

fn join(v: &serde_json::Value) -> String {
    v.as_array()
        .map(|a| a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(", "))
        .unwrap_or_default()
}

fn lint(locs: &Locations, pkg_arg: &str, fix: bool, engine_opt: Option<&str>, all: bool, json_out: bool) -> Result<ExitCode> {
    let pkg = locs.resolve(pkg_arg)?;
    let engine = engine_opt.unwrap_or(&pkg.manifest.voice.engine).to_string();
    let lex = pkg.lexicon_for(locs.shared_lexicon().as_deref(), &engine)?;
    let findings: Vec<Finding> = pronounce::scan_manifest(&pkg.manifest, &lex, None)
        .into_iter()
        .filter(|f| all || f.kind.is_warning())
        .collect();
    let mut added = Vec::new();
    if fix {
        let path = pkg.path(LEXICON_FILE);
        let mut file = lexicon::read_file(&path)?;
        for f in &findings {
            if let Some(s) = &f.suggestion {
                if !file.contains_key(&f.word) {
                    file.insert(f.word.clone(), Entry::Plain(s.clone()));
                    added.push((f.word.clone(), s.clone()));
                }
            }
        }
        if !added.is_empty() {
            lexicon::write_file(&path, &file)?;
        }
    }
    if json_out {
        let added: Vec<_> = added.iter().map(|(w, s)| json!({"word": w, "say": s})).collect();
        println!("{}", serde_json::to_string_pretty(&json!({"engine": engine, "findings": findings, "added": added}))?);
        return Ok(ExitCode::SUCCESS);
    }
    if findings.is_empty() {
        println!("{}: no risky words for {engine}", pkg.slug());
        return Ok(ExitCode::SUCCESS);
    }
    println!("{}: {} word(s) the {engine} voice may misread", pkg.slug(), findings.len());
    for f in &findings {
        let cues = if f.cues.len() > 3 {
            format!("{} and {} more", f.cues[..3].join(", "), f.cues.len() - 3)
        } else {
            f.cues.join(", ")
        };
        let sugg = f.suggestion.as_deref().map(|s| format!(" -> \"{s}\"")).unwrap_or_else(|| " (set the cue's \"say\")".into());
        println!("  {:<22} {:<18}{sugg}   [{cues}]", format!("\"{}\"", f.word), f.kind.label());
    }
    if fix {
        if added.is_empty() {
            println!("nothing added (the rest need a cue \"say\" or are already in lexicon.json)");
        } else {
            println!("added {} entr{} to {}", added.len(), if added.len() == 1 { "y" } else { "ies" }, pkg.path(LEXICON_FILE).display());
            println!("listen: xp tts say \"<a line with the word>\" --pkg {} --play ; adjust: xp tts fix {} WORD \"spoken form\"", pkg.slug(), pkg.slug());
            println!("then rebuild: xp build {}", pkg.slug());
        }
    } else {
        println!("fix all: xp tts lint {} --fix   one by one: xp tts fix {} WORD \"spoken form\"", pkg.slug(), pkg.slug());
    }
    Ok(ExitCode::SUCCESS)
}

#[allow(clippy::too_many_arguments)]
fn fix(
    locs: &Locations,
    pkg_arg: &str,
    word: &str,
    spoken: Option<&str>,
    engine_opt: Option<&str>,
    shared: bool,
    remove: bool,
    listen: bool,
) -> Result<()> {
    let pkg = locs.resolve(pkg_arg)?;
    let path = if shared {
        locs.root
            .as_ref()
            .map(|r| r.join("tts").join("lexicon.json"))
            .context("cannot find the repo root holding tts/ (set XP_ROOT)")?
    } else {
        pkg.path(LEXICON_FILE)
    };
    if word.trim().is_empty() {
        bail!("empty word");
    }
    let mut file = lexicon::read_file(&path)?;
    if remove {
        match (engine_opt, file.get_mut(word)) {
            (Some(e), Some(Entry::PerEngine(m))) => {
                m.remove(e);
                if m.is_empty() {
                    file.remove(word);
                }
            }
            (Some(e), Some(Entry::Plain(_))) => bail!("\"{word}\" has no entry just for {e}"),
            (_, None) => bail!("\"{word}\" is not in {}", path.display()),
            (None, Some(_)) => {
                file.remove(word);
            }
        }
        lexicon::write_file(&path, &file)?;
        println!("removed \"{word}\" from {}", path.display());
        return Ok(());
    }
    let Some(spoken) = spoken.filter(|s| !s.trim().is_empty()) else {
        bail!("give the spoken form, e.g. xp tts fix {pkg_arg} CUDA \"kooda\" (or --remove)");
    };
    let new = match engine_opt {
        None => match file.remove(word) {
            // Keep engine-specific spellings, change the default.
            Some(Entry::PerEngine(mut m)) => {
                m.insert(lexicon::DEFAULT_KEY.into(), spoken.into());
                Entry::PerEngine(m)
            }
            _ => Entry::Plain(spoken.into()),
        },
        Some(e) => {
            let mut m = match file.remove(word) {
                Some(Entry::PerEngine(m)) => m,
                Some(Entry::Plain(s)) => [(lexicon::DEFAULT_KEY.to_string(), s)].into_iter().collect(),
                None => Default::default(),
            };
            m.insert(e.into(), spoken.into());
            Entry::PerEngine(m)
        }
    };
    file.insert(word.into(), new);
    lexicon::write_file(&path, &file)?;
    println!(
        "\"{word}\" -> \"{spoken}\"{} in {}",
        engine_opt.map(|e| format!(" for {e}")).unwrap_or_default(),
        path.display()
    );
    if !pkg.manifest.cues().any(|(_, c)| xp_core::Lexicon::contains_word(c.speech_text(), word)) {
        println!("note: no cue in {} uses \"{word}\" as a whole word", pkg.slug());
    }
    println!("rebuild to hear it in the explainer: xp build {}", pkg.slug());
    if listen {
        let line = pkg
            .manifest
            .cues()
            .map(|(_, c)| c.speech_text().to_string())
            .find(|t| xp_core::Lexicon::contains_word(t, word))
            .unwrap_or_else(|| word.to_string());
        let engine = engine_opt.map(str::to_string);
        say(locs, &line, Some(pkg_arg), engine, None, None, None, true)?;
    }
    Ok(())
}

/// `xp voice`: show or set a package's narration voice, or the default for new explainers.
pub fn voice_cmd(
    locs: &Locations,
    pkg_arg: Option<&str>,
    engine_opt: Option<String>,
    voice_opt: Option<String>,
    pace: Option<f64>,
    set_default: bool,
    json_out: bool,
) -> Result<()> {
    if let Some(p) = pace {
        if !(0.5..=2.0).contains(&p) {
            bail!("pace must be between 0.5 and 2.0");
        }
    }
    let changing = engine_opt.is_some() || voice_opt.is_some() || pace.is_some();
    let check_engine = |e: &str| -> Result<()> {
        if !engine::is_builtin(e) {
            engine::load_engine(locs, e)?;
        }
        Ok(())
    };
    if set_default {
        let base = user_default_voice(locs).unwrap_or_default();
        if changing {
            let mut v = engine::resolve_voice(&base, false, engine_opt.as_deref(), voice_opt.as_deref(), |e| {
                engine::default_voice_for(locs, e)
            })?;
            check_engine(&v.engine)?;
            if let Some(p) = pace {
                v.pace = p;
            }
            let path = xp_tts::backend::set_configured_voice(&v)?;
            println!("default voice for new explainers: {} {} (pace {}) in {}", v.engine, v.voice, v.pace, path.display());
        } else if json_out {
            println!("{}", serde_json::to_string_pretty(&json!({"default": user_default_voice(locs)}))?);
        } else {
            println!("default voice for new explainers: {} {} (pace {})", base.engine, base.voice, base.pace);
        }
        if pkg_arg.is_none() {
            return Ok(());
        }
    }
    let Some(pkg_arg) = pkg_arg else {
        bail!("name a package (xp voice <slug> ...) or use --default");
    };
    let mut pkg = locs.resolve(pkg_arg)?;
    if pkg.manifest.is_legacy() {
        bail!("'{}' is a legacy package: it has no narration", pkg.slug());
    }
    if changing {
        let mut v = engine::resolve_voice(
            &pkg.manifest.voice,
            false,
            engine_opt.as_deref(),
            voice_opt.as_deref(),
            |e| engine::default_voice_for(locs, e),
        )?;
        check_engine(&v.engine)?;
        if let Some(p) = pace {
            v.pace = p;
        }
        pkg.manifest.voice = v;
        let path = pkg.path(xp_core::MANIFEST_FILE);
        xp_core::util::write_atomic(&path, (serde_json::to_string_pretty(&pkg.manifest)? + "\n").as_bytes())?;
    }
    let v = &pkg.manifest.voice;
    let built = pkg.built_voice();
    let fresh = pkg.timeline_fresh(locs.shared_lexicon().as_deref()).unwrap_or(false);
    if json_out {
        println!("{}", serde_json::to_string_pretty(&json!({"slug": pkg.slug(), "voice": v, "built": built, "fresh": fresh}))?);
        return Ok(());
    }
    println!("{}: {} {} (pace {}){}", pkg.slug(), v.engine, v.voice, v.pace, if changing { " (saved)" } else { "" });
    if let Some(b) = &built {
        if b != v {
            println!("last built with: {} {} (pace {})", b.engine, b.voice, b.pace);
        }
    }
    if changing || !fresh {
        println!("rebuild the narration: xp build {}", pkg.slug());
    }
    Ok(())
}
