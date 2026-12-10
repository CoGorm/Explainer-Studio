//! `xp`: the Explainer Studio command line (see docs/CONTRACT.md section 8).

mod gen;
mod gui;
mod packages;
mod report;
mod tts;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand, ValueEnum};
use std::path::PathBuf;
use std::process::ExitCode;
use xp_core::Locations;

#[derive(Parser)]
#[command(name = "xp", version, about = "Explainer Studio: build, check and play animated explainers")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Create workspace/<slug> from the template.
    New { slug: String, title: String },
    /// Synthesize narration and write timeline.json.
    Build {
        pkg: String,
        /// Use the fast draft engine regardless of the manifest voice.
        #[arg(long)]
        draft: bool,
        /// Engine folder under tts/engines, or the built-ins "none" / "tone".
        #[arg(long)]
        engine: Option<String>,
        /// Compute backend: rocm, cuda, vulkan or cpu.
        #[arg(long)]
        backend: Option<String>,
        #[arg(long)]
        voice: Option<String>,
        /// Print the build report as JSON instead of progress lines.
        #[arg(long)]
        json: bool,
    },
    /// Check a package (schema, semantics, static safety).
    Validate {
        pkg: String,
        #[arg(long)]
        json: bool,
        /// Only check this chapter's cues and module.
        #[arg(long)]
        chapter: Option<String>,
    },
    /// Validate, then copy into the library.
    Publish {
        pkg: String,
        /// Publish even if validation fails.
        #[arg(long)]
        force: bool,
    },
    /// Serve with the workspace visible and open the GUI on the package.
    Preview {
        pkg: String,
        #[arg(long, default_value_t = gui::DEFAULT_PORT)]
        port: u16,
    },
    /// List packages in the library and the workspace.
    List {
        #[arg(long)]
        json: bool,
    },
    /// Show details of one package.
    Info {
        pkg: String,
        #[arg(long)]
        json: bool,
    },
    /// Zip a package into <slug>.xpkg.
    Pack {
        pkg: String,
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Import a .xpkg file or a package directory into the library.
    Import {
        source: PathBuf,
        /// Import even if validation fails.
        #[arg(long)]
        force: bool,
    },
    /// Wrap an old single-file HTML explainer as a library package.
    ImportLegacy {
        html: PathBuf,
        slug: String,
        title: String,
        /// Replace an existing library package with the same slug.
        #[arg(long)]
        force: bool,
    },
    /// Run the local server (API, events, player).
    Serve {
        #[arg(long, default_value_t = gui::DEFAULT_PORT)]
        port: u16,
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
        /// Serve only the library, not the workspace.
        #[arg(long)]
        no_workspace: bool,
        /// Serve web/ from this directory instead of the embedded copy.
        #[arg(long)]
        web_dir: Option<PathBuf>,
    },
    /// Open the player GUI (starting the server if needed).
    Gui {
        slug: Option<String>,
        #[arg(long, default_value_t = gui::DEFAULT_PORT)]
        port: u16,
    },
    /// Generate an explainer with Claude Code (headless /explainer run).
    Gen {
        topic: String,
        #[arg(long, value_enum, default_value_t = Quality::Standard)]
        quality: Quality,
        /// Print the claude command instead of running it.
        #[arg(long)]
        dry_run: bool,
    },
    /// Put a package in a library folder ("" moves it to the root).
    Move { slug: String, folder: String },
    /// Report pipeline progress (used by the /explainer skills; read by the GUI's job runner).
    Progress {
        slug: String,
        stage: String,
        #[arg(long)]
        done: Option<u64>,
        #[arg(long)]
        total: Option<u64>,
        #[arg(long)]
        message: Option<String>,
    },
    /// Check tools, TTS engines and compute backends.
    Doctor {
        #[arg(long)]
        json: bool,
        /// Also run a short test synthesis on each engine.
        #[arg(long)]
        synth: bool,
    },
    /// Print the JSON Schema of explainer.json.
    Schema,
    /// List TTS engines.
    Engines,
    /// Show or set the narration voice of a package, or (--default) of new explainers.
    Voice {
        pkg: Option<String>,
        /// Engine folder under tts/engines (its default voice is used unless --voice is given).
        #[arg(long)]
        engine: Option<String>,
        #[arg(long)]
        voice: Option<String>,
        /// Speaking pace, 0.5 to 2.0 (engines without speed control ignore it).
        #[arg(long)]
        pace: Option<f64>,
        /// Show or set your default voice for new explainers (`[tts]` in config.toml).
        #[arg(long)]
        default: bool,
        #[arg(long)]
        json: bool,
    },
    /// Voice tools: bake-off, say, voices, pronunciation lint and fix.
    Tts {
        #[command(subcommand)]
        cmd: tts::TtsCmd,
    },
}

/// Generation quality level (PLAN.md section 6.4).
#[derive(Clone, Copy, ValueEnum)]
pub enum Quality {
    Draft,
    Standard,
    Best,
}

impl Quality {
    pub fn as_str(self) -> &'static str {
        match self {
            Quality::Draft => "draft",
            Quality::Standard => "standard",
            Quality::Best => "best",
        }
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli.command) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(cmd: Command) -> Result<ExitCode> {
    let locs = Locations::from_env();
    match cmd {
        Command::New { slug, title } => {
            let dir = locs.workspace.join(&slug);
            let voice = tts::user_default_voice(&locs).unwrap_or_default();
            xp_core::template::create_with_voice(&dir, &slug, &title, &voice)?;
            println!("created {}", dir.display());
            println!("next: edit explainer.json and scene/, then `xp validate {slug}` and `xp preview {slug}`");
        }
        Command::Build { pkg, draft, engine, backend, voice, json } => {
            let pkg = locs.resolve(&pkg)?;
            let opts = xp_tts::BuildOptions { draft, engine, backend, voice };
            let machine = xp_core::progress::enabled();
            let report = xp_tts::build(&pkg, &locs, &opts, &mut |ev| {
                if machine {
                    report::print_build_progress(ev);
                }
                if !json {
                    report::print_build_event(ev);
                }
            })?;
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                println!(
                    "built {}: {:.1} s, {} cues ({} synthesized, {} cached)",
                    report.slug, report.duration, report.cues, report.synthesized, report.cached
                );
            }
        }
        Command::Validate { pkg, json, chapter } => {
            let dir = packages::resolve_dir(&locs, &pkg)?;
            let opts = xp_validate::ValidateOptions {
                chapter,
                shared_lexicon: locs.shared_lexicon(),
                require_build: false,
            };
            let rep = xp_validate::validate_dir(&dir, &opts);
            if json {
                println!("{}", serde_json::to_string_pretty(&rep)?);
            } else {
                report::print_validation(&pkg, &rep);
            }
            return Ok(if rep.ok { ExitCode::SUCCESS } else { ExitCode::FAILURE });
        }
        Command::Publish { pkg, force } => return packages::publish(&locs, &pkg, force),
        Command::Preview { pkg, port } => {
            let pkg = locs.resolve(&pkg)?;
            gui::open(&locs, port, Some(pkg.slug()))?;
        }
        Command::List { json } => packages::list(&locs, json)?,
        Command::Info { pkg, json } => packages::info(&locs, &pkg, json)?,
        Command::Pack { pkg, output } => packages::pack(&locs, &pkg, output)?,
        Command::Import { source, force } => return packages::import(&locs, &source, force),
        Command::ImportLegacy { html, slug, title, force } => {
            packages::import_legacy(&locs, &html, &slug, &title, force)?
        }
        Command::Serve { port, host, no_workspace, web_dir } => {
            std::fs::create_dir_all(&locs.library)
                .with_context(|| format!("creating {}", locs.library.display()))?;
            let opts = xp_serve::ServeOptions {
                host,
                port,
                library: locs.library.clone(),
                workspace: (!no_workspace).then(|| locs.workspace.clone()),
                web_dir,
                root: locs.root.clone(),
                ..Default::default()
            };
            tokio::runtime::Runtime::new()?.block_on(xp_serve::serve(opts))?;
        }
        Command::Gui { slug, port } => gui::open(&locs, port, slug.as_deref())?,
        Command::Gen { topic, quality, dry_run } => return gen::run(&locs, &topic, quality, dry_run),
        Command::Move { slug, folder } => packages::move_to_folder(&locs, &slug, &folder)?,
        Command::Progress { slug, stage, done, total, message } => {
            packages::progress(&locs, &slug, &stage, done, total, message)?
        }
        Command::Doctor { json, synth } => {
            let rep = xp_tts::doctor(&locs, synth);
            if json {
                println!("{}", serde_json::to_string_pretty(&rep)?);
            } else {
                report::print_doctor(&rep);
            }
        }
        Command::Schema => println!("{}", serde_json::to_string_pretty(&xp_core::manifest_schema())?),
        Command::Voice { pkg, engine, voice, pace, default, json } => {
            tts::voice_cmd(&locs, pkg.as_deref(), engine, voice, pace, default, json)?
        }
        Command::Tts { cmd } => return tts::run(&locs, cmd),
        Command::Engines => {
            for e in xp_tts::engines(&locs) {
                println!("{e}");
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}
