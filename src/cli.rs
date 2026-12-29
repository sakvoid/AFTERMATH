use std::collections::BTreeMap;
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use chrono::Utc;
use clap::{CommandFactory, Parser, Subcommand, ValueEnum};

use crate::blobs::BlobStore;
use crate::capture::{
    compute_root_id, detect_git_renames, detect_git_root, load_checkpoint_bytes,
    load_checkpoint_files, preview_scope, snapshot_working_tree_digests,
};
use crate::config::{
    load_appearance, load_local_ui_state, load_project_config, save_appearance, validate_theme_id,
    write_draft_project_config, AppDirs, AppearanceConfig, GlyphMode, MotionMode,
    SaveAppearanceOutcome, SplashMode, TrustStore,
};
use crate::error::{AppError, AppExitCode, AppResult};
use crate::export::{
    build_export_markdown, build_incident_report_v1, to_clean_json, ReportControls,
};
use crate::fixture_gen::init_itinerary_fixture;
use crate::incident::{pair_incident, EvidenceLabel};
use crate::policy::{blake3_hex, sanitise_single_line, sanitise_text};
use crate::rank::{compute_checkpoint_diff, rank_candidates};
use crate::recall::{query_recall, RecallQuery};
use crate::recover::{build_recovery_preview, export_recovery_patch};
use crate::reduce::{run_isolation, IsolationRequest, IsolationResult};
use crate::replay::docker::DockerRunner;
use crate::replay::{ReplayCapability, ReplayRunner, TrialInput, TrialOutcome};
use crate::review::build_session_review;
use crate::scenes::{theme_definition, ThemeId};
use crate::session::{record_checkpoint, record_run, start_session, stop_session};
use crate::store::{IncidentRecord, PersistedTrialRecord, RecallRecord, Store};
use crate::term_fmt::{
    compact_clock, friendly_basis, human_evidence, human_outcome, human_phase, short_id,
    strip_session_prefix, TermStyle,
};
use crate::ui::run_tui;
use crate::ui::state::{AppState, AppView, LoadedWorkspaceData};

#[derive(Debug, Parser)]
#[command(
    name = "aftermath",
    version,
    about = "Reconstruct a debugging session, isolate a change and verify a fix against a specific failure."
)]
pub struct Cli {
    /// Emit a single versioned JSON value with no ANSI sequences.
    #[arg(long, global = true)]
    pub json: bool,

    /// Override theme for this run only (does not overwrite appearance.toml).
    #[arg(long, global = true)]
    pub theme: Option<String>,

    /// Skip the 2.4s launch splash sequence for this run.
    #[arg(long, global = true)]
    pub no_splash: bool,

    /// Force-play the 2.4s launch splash sequence for this run.
    #[arg(long, global = true)]
    pub splash: bool,

    /// Use reduced motion (static frame + discrete status updates).
    #[arg(long, global = true)]
    pub reduced_motion: bool,

    /// Use ASCII density ramp instead of Braille dots.
    #[arg(long, global = true)]
    pub ascii: bool,

    /// Enable high-contrast palette for this run.
    #[arg(long, global = true)]
    pub high_contrast: bool,

    /// Hide decorative scene artwork for this run.
    #[arg(long, global = true)]
    pub no_art: bool,

    #[command(subcommand)]
    pub command: Option<Commands>,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Write a draft aftermath.toml (or initialize a complete temporary Git fixture).
    Init {
        /// Create a real Git fixture repository in this directory.
        #[arg(long)]
        fixture: Option<PathBuf>,
        /// Project alias for draft config.
        #[arg(long, default_value = "project")]
        project: String,
        /// Initial check name.
        #[arg(long, default_value = "itinerary")]
        check: String,
        /// Initial failure marker.
        #[arg(long, default_value = "CACHE_MISS")]
        marker: String,
        /// Confirm writing draft config.
        #[arg(long)]
        yes: bool,
    },
    /// Preview scope, record consent outside repo, and capture initial session checkpoint.
    Start {
        /// Human-readable session label.
        #[arg(long)]
        label: String,
        /// Confirm scope consent non-interactively.
        #[arg(long)]
        yes: bool,
    },
    /// Execute a configured check inside a fresh restricted container against current checkpoint.
    Run {
        /// Check name declared in aftermath.toml.
        #[arg(long)]
        check: String,
    },
    /// Capture a new immutable checkpoint for the active recording session.
    Checkpoint {
        /// Checkpoint label.
        #[arg(long)]
        label: String,
    },
    /// Stop the active recording session so no further capture occurs.
    Stop,
    /// Show ordered monotonic events and checkpoints for a session.
    Timeline {
        /// Session ID or `latest`.
        #[arg(default_value = "latest")]
        target: String,
    },
    /// Pair a failure and subsequent passing run and rank candidate changes with explanations.
    Investigate {
        /// Session ID, incident ID, or `latest`.
        #[arg(default_value = "latest")]
        target: String,
    },
    /// Run bounded file-level delta debugging inside restricted local containers.
    Isolate {
        /// Session ID, incident ID, or `latest`.
        #[arg(default_value = "latest")]
        target: String,
        /// Maximum replay trials (including required repeat controls).
        #[arg(long)]
        budget: Option<usize>,
        /// Maximum wall-clock seconds.
        #[arg(long)]
        max_seconds: Option<u64>,
        /// Repeat count for clean controls.
        #[arg(long)]
        repeats: Option<usize>,
        /// Confirm replay execution non-interactively.
        #[arg(long)]
        yes: bool,
    },
    /// Show replay verification controls, verdict, and limits for an incident.
    Verify {
        /// Incident ID, session ID, or `latest`.
        #[arg(default_value = "latest")]
        target: String,
    },
    /// Compare file deltas and check outcomes across a recorded session.
    Review {
        /// Session ID or `latest`.
        #[arg(default_value = "latest")]
        target: String,
    },
    /// Search the local sanitised recall index without executing commands.
    Recall {
        /// Search tokens (error marker, check name, path, summary).
        query: String,
        #[arg(long)]
        project: Option<String>,
        #[arg(long)]
        runtime: Option<String>,
        #[arg(long)]
        evidence: Option<String>,
    },
    /// Preview a conflict-aware inverse patch (no destructive direct overwrite in v0.1).
    Recover {
        /// Session ID or `latest`.
        #[arg(default_value = "latest")]
        target: String,
        /// Show preview only (default behavior in v0.1).
        #[arg(long, default_value_t = true)]
        preview: bool,
        /// Export reviewed inverse patch to a NEW destination file only.
        #[arg(long)]
        export_patch: Option<PathBuf>,
    },
    /// Export a sanitised incident report omitting source content by default.
    Export {
        /// Session ID, incident ID, or `latest`.
        #[arg(default_value = "latest")]
        target: String,
        #[arg(long, value_enum, default_value_t = ExportFormat::Markdown)]
        format: ExportFormat,
        #[arg(long, default_value_t = true)]
        include_procedure: bool,
    },
    /// Preview and optionally delete a recorded session and its unreferenced blobs.
    Forget {
        /// Session ID to remove.
        session_id: String,
        /// Confirm deletion after reviewing affected records.
        #[arg(long)]
        yes: bool,
    },
    /// Remove stopped sessions older than their configured retention window.
    Expire {
        /// Confirm deletion of expired sessions and unreferenced blobs.
        #[arg(long)]
        yes: bool,
    },
    /// Manage built-in visual themes.
    Theme {
        #[command(subcommand)]
        action: ThemeAction,
    },
    /// Launch full-screen ambient artwork mode.
    Ambient {
        /// Override theme temporarily.
        #[arg(long)]
        theme: Option<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ExportFormat {
    Json,
    Markdown,
}

#[derive(Debug, Subcommand)]
pub enum ThemeAction {
    /// List all ten built-in themes.
    List,
    /// Preview a theme temporarily without saving appearance.toml.
    Preview { id: String },
    /// Validate and save the default theme in appearance.toml.
    Set { id: String },
}

pub fn execute_cli(mut cli: Cli) -> AppResult<AppExitCode> {
    let dirs = AppDirs::resolve()?;
    let cwd = std::env::current_dir()?;
    let no_color = std::env::var_os("NO_COLOR").is_some();

    let Some(command) = cli.command.take() else {
        if io::stdin().is_terminal() && io::stdout().is_terminal() && !cli.json {
            let mut state = build_tui_state(&dirs, &cwd, &cli, AppView::Overview, false)?;
            crate::ui::run_tui(&mut state)?;
            return Ok(AppExitCode::Success);
        } else {
            let mut cmd = Cli::command();
            cmd.print_help()?;
            println!();
            return Ok(AppExitCode::Success);
        }
    };

    match command {
        Commands::Theme { action } => handle_theme(&dirs, &cli, action, no_color),
        Commands::Ambient { theme } => {
            if !io::stdout().is_terminal() {
                return Err(AppError::invalid(
                    "Ambient mode requires an interactive terminal (TTY).",
                ));
            }
            let mut cli_clone = Cli {
                json: false,
                theme: theme.or(cli.theme),
                no_splash: true,
                splash: false,
                reduced_motion: cli.reduced_motion,
                ascii: cli.ascii,
                high_contrast: cli.high_contrast,
                no_art: false,
                command: None,
            };
            let mut state = build_tui_state(&dirs, &cwd, &cli_clone, AppView::Overview, false)?;
            state.ambient_mode = true;
            state.preview_only_exit = false;
            cli_clone.theme = None;
            run_tui(&mut state)?;
            Ok(AppExitCode::Success)
        }
        Commands::Init {
            fixture,
            project,
            check,
            marker,
            yes,
        } => {
            if let Some(dir) = fixture {
                init_itinerary_fixture(&dir)?;
                if cli.json {
                    let payload = serde_json::json!({
                        "schema": 1,
                        "action": "init_fixture",
                        "path": dir.to_string_lossy(),
                        "check": check,
                        "marker": marker,
                    });
                    println!("{}", to_clean_json(&payload)?);
                } else {
                    println!("Initialized real Git fixture at {}", dir.display());
                    println!(
                        "Next: cd {} && aftermath start --label \"itinerary regression\" --yes",
                        dir.display()
                    );
                }
                return Ok(AppExitCode::Success);
            }

            let root = detect_git_root(&cwd)?;
            if !yes && !cli.json {
                let target = root.join("aftermath.toml");
                if !confirm_prompt(&format!(
                    "Create draft config at {} (project={project}, check={check})?",
                    target.display()
                ))? {
                    return Err(AppError::cancelled(
                        "Aborted without writing aftermath.toml.",
                    ));
                }
            }
            let path = write_draft_project_config(&root, &project, &check, &marker)?;
            if cli.json {
                let payload = serde_json::json!({
                    "schema": 1,
                    "action": "init",
                    "path": path.to_string_lossy(),
                });
                println!("{}", to_clean_json(&payload)?);
            } else {
                println!("Wrote draft config: {}", path.display());
                println!("Review include paths and check argv before running `aftermath start`.");
            }
            Ok(AppExitCode::Success)
        }
        Commands::Start { label, yes } => {
            let root = detect_git_root(&cwd)?;
            let cfg = load_project_config(&root)?;
            let blobs = BlobStore::open(dirs.blobs_dir())?;
            blobs.ensure_outside_repo(&root)?;
            let store = Store::open(&dirs.db_path())?;
            reconcile_crash_state(&store);

            let preview = preview_scope(&root, &cfg, &[])?;
            if !yes && !cli.json {
                println!(
                    "Root: {} (alias: {})",
                    preview.root_path, preview.project_alias
                );
                println!("Capture mode: {} (no shell hooks)", preview.capture_mode);
                println!("Included tracked files: {}", preview.included_paths.len());
                for p in preview.included_paths.iter().take(20) {
                    println!("  + {p}");
                }
                if !preview.omitted_paths.is_empty() {
                    println!("Excluded paths: {}", preview.omitted_paths.len());
                    for o in preview.omitted_paths.iter().take(10) {
                        println!("  - {} ({})", o.path, o.reason);
                    }
                }
                println!(
                    "Limits: {} KiB/file, {} MiB/session, {} day retention",
                    preview.max_file_kib, preview.max_session_mib, preview.retention_days
                );
                if !confirm_prompt("Approve capture scope and record trust outside the repo?")? {
                    return Err(AppError::cancelled("Session start cancelled by user."));
                }
            }

            let docker = DockerRunner::new();
            let first_image = cfg
                .checks
                .values()
                .next()
                .map(|c| c.runner_image.as_str())
                .unwrap_or("aftermath-fixture:local");
            let cap = docker.probe_capability(first_image);
            let (runner_mode, image_id) = match &cap {
                ReplayCapability::Available {
                    runner_kind,
                    image_id,
                    ..
                } => (runner_kind.as_str(), image_id.as_str()),
                ReplayCapability::Unavailable { .. } => ("container-unavailable", "unresolved"),
            };

            let config_digest = cfg.canonical_digest()?;
            let mut trust = TrustStore::load(&dirs)?;
            let mut image_ids = BTreeMap::new();
            if image_id != "unresolved" {
                image_ids.insert(first_image.to_string(), image_id.to_string());
            }
            trust.record_trust(
                preview.root_id.clone(),
                config_digest,
                Utc::now().to_rfc3339(),
                image_ids,
            );
            trust.save(&dirs)?;

            let (session, cp, _) = start_session(
                &root,
                &cfg,
                &label,
                &store,
                &blobs,
                runner_mode,
                first_image,
                image_id,
                &[],
            )?;

            if cli.json {
                let payload = serde_json::json!({
                    "schema": 1,
                    "action": "start",
                    "session": session,
                    "initial_checkpoint": cp,
                    "replay_capability": cap,
                });
                println!("{}", to_clean_json(&payload)?);
            } else {
                let ts = TermStyle::stdout();
                println!("{}", ts.header("Session started", &session.id));
                println!("{}", ts.rule(56));
                println!("{}", ts.kv("Status", &ts.badge_fail("RECORDING")));
                println!("{}", ts.kv("Project", &session.project_alias));
                println!(
                    "{}",
                    ts.kv(
                        "Snapshot",
                        &format!("{} ({})", short_id(&cp.id, &session.id), cp.completeness)
                    )
                );
                if let ReplayCapability::Unavailable { reason } = cap {
                    println!(
                        "{}",
                        ts.kv("Docker", &ts.yellow(&format!("offline ({reason})")))
                    );
                } else {
                    println!("{}", ts.kv("Docker", &ts.green("ready (restricted)")));
                }
                println!(
                    "{}",
                    ts.next_step("aftermath run --check <name>", "capture your failing check")
                );
            }
            Ok(AppExitCode::Success)
        }
        Commands::Checkpoint { label } => {
            let root = detect_git_root(&cwd)?;
            let root_id = compute_root_id(&root);
            let cfg = load_project_config(&root)?;
            let blobs = BlobStore::open(dirs.blobs_dir())?;
            let store = Store::open(&dirs.db_path())?;
            let session = store.active_session_for_root(&root_id)?.ok_or_else(|| {
                AppError::invalid("No RECORDING session active for this Git root.")
            })?;

            let first_image = cfg
                .checks
                .values()
                .next()
                .map(|c| c.runner_image.as_str())
                .unwrap_or("aftermath-fixture:local");
            let cap = DockerRunner::new().probe_capability(first_image);
            let (runner_mode, image_id) = match cap {
                ReplayCapability::Available {
                    runner_kind,
                    image_id,
                    ..
                } => (runner_kind, image_id),
                ReplayCapability::Unavailable { .. } => (
                    "container-unavailable".to_string(),
                    "unresolved".to_string(),
                ),
            };
            let runtime = crate::store::RuntimeFacts {
                os: format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH),
                runner_mode,
                runner_image: first_image.to_string(),
                image_id,
                cwd: ".".to_string(),
                env_present: vec![],
            };
            let cp = record_checkpoint(&root, &session, &label, &store, &blobs, runtime, &[])?;
            if cli.json {
                println!(
                    "{}",
                    to_clean_json(&serde_json::json!({
                        "schema": 1,
                        "action": "checkpoint",
                        "checkpoint": cp,
                    }))?
                );
            } else {
                let ts = TermStyle::stdout();
                println!(
                    "{} {}  {}",
                    ts.badge_info("SNAP"),
                    ts.bold(short_id(&cp.id, &session.id)),
                    ts.dim(&format!("{} · {}", cp.label, cp.completeness))
                );
                println!(
                    "{}",
                    ts.next_step(
                        "aftermath run --check <name>",
                        "record check on this snapshot"
                    )
                );
            }
            Ok(AppExitCode::Success)
        }
        Commands::Run { check } => {
            let root = detect_git_root(&cwd)?;
            let root_id = compute_root_id(&root);
            let cfg = load_project_config(&root)?;
            let check_def = cfg.checks.get(&check).ok_or_else(|| {
                AppError::invalid(format!("Check `{check}` is not defined in aftermath.toml"))
            })?;
            let config_digest = cfg.canonical_digest()?;
            let trust = TrustStore::load(&dirs)?;
            if !trust.is_trusted(&root_id, &config_digest) {
                return Err(AppError::invalid(
                    "Project configuration changed or has not been consented to. Re-run `aftermath start` to review and trust literal argv, cwd, image, and capture paths.",
                ));
            }

            let store = Store::open(&dirs.db_path())?;
            let blobs = BlobStore::open(dirs.blobs_dir())?;
            let session = store.active_session_for_root(&root_id)?.ok_or_else(|| {
                AppError::invalid("No RECORDING session active for this Git root.")
            })?;

            let docker = DockerRunner::new();
            let image_id = docker.resolve_image(&check_def.runner_image)?;
            let cap = docker.probe_capability(&check_def.runner_image);
            if let ReplayCapability::Unavailable { reason } = cap {
                return Err(AppError::unsupported(format!(
                    "Container replay unavailable: {reason}. Unisolated host execution is refused."
                )));
            }

            let checkpoints = store.list_checkpoints(&session.id)?;
            let cp = checkpoints
                .last()
                .ok_or_else(|| AppError::invalid("No checkpoint exists in the active session."))?;
            let entries = store.list_entries(&cp.id)?;
            let files = load_checkpoint_bytes(&entries, &blobs)?;

            let cancel = AtomicBool::new(false);
            let exec = docker.run_trial(
                &TrialInput {
                    incident_id: format!("run-{}", session.id),
                    trial_seq: store.next_run_count(&session.id)?,
                    check_name: check.clone(),
                    check: check_def.clone(),
                    expected_failure_exit: 1,
                    expected_failure_marker: check_def.failure_marker.clone(),
                    image_id: image_id.clone(),
                    files,
                    applied_paths: vec![],
                    extra_sentinels: vec![],
                },
                &cancel,
            )?;

            let verdict = match exec.outcome {
                TrialOutcome::Passed => "pass",
                TrialOutcome::Timeout => "timeout",
                TrialOutcome::HarnessError => "error",
                _ => "fail",
            };
            let check_digest = crate::config::ProjectConfig::check_digest(&check, check_def)?;
            let run = record_run(
                &store,
                &session.id,
                &cp.id,
                &check,
                &check_digest,
                &image_id,
                verdict,
                exec.exit_code.unwrap_or(1),
                exec.duration_ms,
                exec.marker.clone(),
                exec.note.clone(),
            )?;

            if cli.json {
                println!(
                    "{}",
                    to_clean_json(&serde_json::json!({
                        "schema": 1,
                        "action": "run",
                        "run": run,
                    }))?
                );
            } else {
                let ts = TermStyle::stdout();
                let badge = match verdict {
                    "pass" => ts.badge_ok("PASS"),
                    "timeout" => ts.badge_warn("TIMEOUT"),
                    "error" => ts.badge_fail("ERROR"),
                    _ => ts.badge_fail("FAIL"),
                };
                println!(
                    "{badge} {}  {}",
                    ts.bold(&run.check_name),
                    ts.dim(&format!(
                        "exit {} · {}ms · {}",
                        run.exit_code,
                        run.duration_ms,
                        short_id(&run.id, &session.id)
                    ))
                );
                println!("  {}", sanitise_single_line(&run.summary));
                if verdict == "pass" {
                    println!(
                        "{}",
                        ts.next_step(
                            "aftermath stop",
                            "close capture, then investigate & isolate"
                        )
                    );
                } else {
                    println!(
                        "{}",
                        ts.next_step(
                            "aftermath checkpoint --label \"fix\"",
                            "save your fix, then re-run this check"
                        )
                    );
                }
            }

            Ok(match verdict {
                "pass" => AppExitCode::Success,
                "error" => AppExitCode::RunnerOrStorage,
                _ => AppExitCode::CheckFailed,
            })
        }
        Commands::Stop => {
            let root = detect_git_root(&cwd)?;
            let root_id = compute_root_id(&root);
            let store = Store::open(&dirs.db_path())?;
            let session = store.active_session_for_root(&root_id)?.ok_or_else(|| {
                AppError::invalid("No RECORDING session active for this Git root.")
            })?;
            let stopped = stop_session(&store, &session.id)?;
            if cli.json {
                println!(
                    "{}",
                    to_clean_json(&serde_json::json!({
                        "schema": 1,
                        "action": "stop",
                        "session": stopped,
                    }))?
                );
            } else {
                let ts = TermStyle::stdout();
                println!(
                    "{} {}  {}",
                    ts.badge_ok("STOPPED"),
                    ts.bold(&stopped.id),
                    ts.dim("capture terminated cleanly")
                );
                println!(
                    "{}",
                    ts.next_step(
                        "aftermath isolate latest --budget 24",
                        "find the minimal culprit file in Docker"
                    )
                );
            }
            Ok(AppExitCode::Success)
        }
        Commands::Timeline { target } => {
            let store = Store::open(&dirs.db_path())?;
            let session = resolve_session(&store, &cwd, &target)?;
            let events = store.list_events(&session.id)?;
            let checkpoints = store.list_checkpoints(&session.id)?;
            if cli.json {
                println!(
                    "{}",
                    to_clean_json(&serde_json::json!({
                        "schema": 1,
                        "session": session,
                        "checkpoints": checkpoints,
                        "events": events,
                    }))?
                );
            } else {
                let ts = TermStyle::stdout();
                let state_badge = if session.state == "RECORDING" {
                    ts.badge_fail("RECORDING")
                } else {
                    ts.badge_ok("STOPPED")
                };
                println!(
                    "{}  {state_badge}",
                    ts.header(
                        &format!("Timeline · {}", session.project_alias),
                        &session.id
                    )
                );
                println!("{}", ts.rule(68));
                for ev in events {
                    let tag = match (ev.kind.as_str(), ev.verdict.as_deref()) {
                        ("check_run", Some("pass")) => ts.badge_ok("PASS "),
                        ("check_run", Some("fail")) => ts.badge_fail("FAIL "),
                        ("check_run", Some("timeout")) => ts.badge_warn("TIME "),
                        ("checkpoint", _) => ts.badge_info("SNAP "),
                        ("policy_skip", _) => ts.badge_warn("SKIP "),
                        ("session_start", _) => ts.badge_muted("START"),
                        ("session_stop", _) => ts.badge_muted("STOP "),
                        _ => ts.badge_muted("EVENT"),
                    };
                    let clean =
                        strip_session_prefix(&sanitise_single_line(&ev.summary), &session.id);
                    println!("  {}  {tag}  {clean}", ts.dim(&compact_clock(&ev.time)));
                }
                println!(
                    "{}",
                    ts.next_step(
                        "aftermath investigate",
                        "pair failure with fix & rank files"
                    )
                );
            }
            Ok(AppExitCode::Success)
        }
        Commands::Investigate { target } => {
            let store = Store::open(&dirs.db_path())?;
            let blobs = BlobStore::open(dirs.blobs_dir())?;
            let session = resolve_session(&store, &cwd, &target)?;
            let runs = store.list_runs(&session.id)?;
            let checkpoints = store.list_checkpoints(&session.id)?;
            let cfg_linked = load_project_config(&PathBuf::from(&session.root_path))
                .map(|c| c.linked_units)
                .unwrap_or_default();

            let pair = pair_incident(&runs, None, None, None)
                .ok_or_else(|| AppError::unsupported("No failing check run found in session."))?;
            let fail_cp = checkpoints
                .iter()
                .find(|c| c.id == pair.fail_run.checkpoint_id);
            let pass_cp = pair
                .pass_run
                .as_ref()
                .and_then(|pr| checkpoints.iter().find(|c| c.id == pr.checkpoint_id));
            let pair = pair_incident(&runs, fail_cp, pass_cp, None).unwrap();

            let (diffs, ranked) = if let (Some(fc), Some(pc)) = (fail_cp, pass_cp) {
                let f_files = load_checkpoint_files(&store.list_entries(&fc.id)?, &blobs)?;
                let p_files = load_checkpoint_files(&store.list_entries(&pc.id)?, &blobs)?;
                let diffs = compute_checkpoint_diff(&f_files, &p_files);
                let ranked = rank_candidates(
                    &diffs,
                    &pair.check_name,
                    &pair.failure_signature.marker,
                    &pair.failure_signature.summary,
                    &cfg_linked,
                );
                (diffs, ranked)
            } else {
                (vec![], vec![])
            };

            if cli.json {
                println!(
                    "{}",
                    to_clean_json(&serde_json::json!({
                        "schema": 1,
                        "incident": pair,
                        "diffs": diffs,
                        "candidates": ranked,
                    }))?
                );
            } else {
                let ts = TermStyle::stdout();
                println!(
                    "{}  {}",
                    ts.badge_fail("FAIL"),
                    ts.bold(&format!(
                        "{} · exit {} · {}",
                        pair.check_name, pair.failure_signature.exit, pair.failure_signature.marker
                    ))
                );
                println!("{}", ts.rule(64));
                let pass_label = pair
                    .pass_run
                    .as_ref()
                    .map(|r| {
                        format!(
                            "{} ({})",
                            short_id(&r.id, &session.id),
                            short_id(&r.checkpoint_id, &session.id)
                        )
                    })
                    .unwrap_or_else(|| "OPEN (no passing run yet)".to_string());
                println!(
                    "{}",
                    ts.kv(
                        "Pair",
                        &format!(
                            "{} ({}) -> {pass_label}",
                            short_id(&pair.fail_run.id, &session.id),
                            short_id(&pair.fail_run.checkpoint_id, &session.id)
                        )
                    )
                );
                println!(
                    "\n  {}",
                    ts.bold("Ranked candidates (explanations, not proof):")
                );
                for (i, c) in ranked.iter().enumerate() {
                    let b = friendly_basis(&c.basis);
                    let tag = if c.basis == "error-path" {
                        ts.badge_ok(b)
                    } else {
                        ts.badge_info(b)
                    };
                    println!(
                        "    {}. {tag}  {}  {}/{}",
                        i + 1,
                        ts.bold(&c.path),
                        ts.green(&format!("+{}", c.lines_added)),
                        ts.red(&format!("-{}", c.lines_removed))
                    );
                    println!("       {}", ts.dim(&c.reason));
                }
                for m in pair.missing_evidence {
                    println!("  {} {}", ts.yellow("· Missing:"), ts.dim(&m));
                }
                println!(
                    "{}",
                    ts.next_step(
                        "aftermath isolate latest --budget 24",
                        "test subsets inside restricted Docker"
                    )
                );
            }
            Ok(AppExitCode::Success)
        }
        Commands::Isolate {
            target,
            budget,
            max_seconds,
            repeats,
            yes,
        } => {
            let store = Store::open(&dirs.db_path())?;
            let blobs = BlobStore::open(dirs.blobs_dir())?;
            let session = resolve_session(&store, &cwd, &target)?;
            let repo_root = PathBuf::from(&session.root_path);
            let cfg = load_project_config(&repo_root)?;
            let runs = store.list_runs(&session.id)?;
            let checkpoints = store.list_checkpoints(&session.id)?;

            let pair = pair_incident(&runs, None, None, None)
                .ok_or_else(|| AppError::unsupported("No failing check run found to isolate."))?;
            let pass_run = pair.pass_run.as_ref().ok_or_else(|| {
                AppError::unsupported("Open incident: no matching passing run exists yet.")
            })?;
            let fail_cp = checkpoints
                .iter()
                .find(|c| c.id == pair.fail_run.checkpoint_id)
                .ok_or_else(|| AppError::storage("Failing checkpoint record missing."))?;
            let pass_cp = checkpoints
                .iter()
                .find(|c| c.id == pass_run.checkpoint_id)
                .ok_or_else(|| AppError::storage("Passing checkpoint record missing."))?;
            let check_def = cfg.checks.get(&pair.check_name).ok_or_else(|| {
                AppError::invalid(format!("Check `{}` not in aftermath.toml", pair.check_name))
            })?;

            let docker = DockerRunner::new();
            let cap = docker.probe_capability(&check_def.runner_image);
            if let ReplayCapability::Unavailable { reason } = cap {
                return Err(AppError::unsupported(format!(
                    "Container replay unavailable: {reason}. Unisolated host execution is strictly refused."
                )));
            }

            let max_trials = budget.unwrap_or(cfg.replay.max_trials);
            let max_secs = max_seconds.unwrap_or(cfg.replay.max_seconds);
            let reps = repeats.unwrap_or(cfg.replay.repeats);

            if !yes && !cli.json {
                println!(
                    "About to replay `{}` between {} and {} using restricted local container `{}` (network=none, budget={} trials, {}s, repeats={}).",
                    pair.check_name, fail_cp.id, pass_cp.id, check_def.runner_image, max_trials, max_secs, reps
                );
                if !confirm_prompt("Proceed with isolated container replay?")? {
                    return Err(AppError::cancelled("Isolation cancelled before execution."));
                }
            }

            let fail_files = load_checkpoint_bytes(&store.list_entries(&fail_cp.id)?, &blobs)?;
            let pass_files = load_checkpoint_bytes(&store.list_entries(&pass_cp.id)?, &blobs)?;

            let mut linked_units = cfg.linked_units.clone();
            for (old_p, new_p) in detect_git_renames(&repo_root) {
                linked_units.push(vec![old_p, new_p]);
            }

            let incident_id = format!(
                "i-{}",
                &blake3_hex(format!("{}:{}", pair.fail_run.id, pass_run.id).as_bytes())[..8]
            );
            let omitted: Vec<String> = fail_cp
                .omitted_paths
                .iter()
                .map(|o| o.path.clone())
                .collect();
            let check_digest =
                crate::config::ProjectConfig::check_digest(&pair.check_name, check_def)?;
            let req = IsolationRequest {
                incident_id: incident_id.clone(),
                check_name: pair.check_name.clone(),
                check: check_def.clone(),
                check_digest,
                from_checkpoint_id: fail_cp.id.clone(),
                to_checkpoint_id: pass_cp.id.clone(),
                from_cwd: fail_cp.runtime.cwd.clone(),
                to_cwd: pass_cp.runtime.cwd.clone(),
                from_completeness: fail_cp.completeness.clone(),
                omitted_paths: omitted,
                fail_files,
                pass_files,
                linked_units,
                failure: pair.failure_signature.clone(),
                max_trials,
                max_seconds: max_secs,
                repeats: reps,
                extra_sentinels: vec![],
            };

            let cancel = AtomicBool::new(false);
            let result = run_isolation(&req, &docker, &cancel, |_| {})?;
            persist_isolation_result(
                &store,
                &session,
                &pair.fail_run.id,
                Some(&pass_run.id),
                &result,
            )?;

            let report = build_incident_report_v1(
                &result.incident_id,
                &result.check_name,
                &result.from_checkpoint_id,
                &result.to_checkpoint_id,
                result.evidence.as_str(),
                &result.failure,
                &result.candidate_files,
                result.trials_used,
                result.trials_limit,
                result.controls.clone(),
                &result.limits,
                &[],
            );

            if cli.json {
                println!("{}", to_clean_json(&report)?);
            } else {
                let ts = TermStyle::stdout();
                let badge = if result.evidence == EvidenceLabel::VerifiedForCheck {
                    ts.badge_ok("VERIFIED FOR CHECK")
                } else {
                    ts.badge_warn(&result.evidence.display_label().to_ascii_uppercase())
                };
                println!("{badge}  {}", ts.bold(&result.incident_id));
                println!("{}", ts.rule(64));
                println!(
                    "{}",
                    ts.kv("Summary", human_evidence(result.evidence.as_str()))
                );
                println!(
                    "{}",
                    ts.kv(
                        "Culprit file",
                        &if result.candidate_files.is_empty() {
                            "(none isolated)".to_string()
                        } else {
                            ts.bold(&result.candidate_files.join(", "))
                        }
                    )
                );
                if !result.discarded_files.is_empty() {
                    println!(
                        "{}",
                        ts.kv("Discarded", &ts.dim(&result.discarded_files.join(", ")))
                    );
                }
                println!(
                    "{}",
                    ts.kv(
                        "Trials",
                        &format!(
                            "{}  {}/{}",
                            ts.bar(result.trials_used, result.trials_limit, 18),
                            result.trials_used,
                            result.trials_limit
                        )
                    )
                );
                println!("\n  {}", ts.bold("4 clean-container control checks:"));
                for (lbl, val, good) in [
                    (
                        "Original bug still fails",
                        result.controls.failing.as_str(),
                        "matched",
                    ),
                    (
                        "Full fix still passes",
                        result.controls.passing.as_str(),
                        "passed",
                    ),
                    (
                        "Subset alone passes",
                        result.controls.subset.as_str(),
                        "passed",
                    ),
                    (
                        "Without fix fails again",
                        result.controls.empty.as_str(),
                        "matched",
                    ),
                ] {
                    let sym = if val.contains(good) {
                        ts.green("✓")
                    } else {
                        ts.yellow("·")
                    };
                    println!("    {sym} {lbl:<26} {val}");
                }
                if !result.trials.is_empty() {
                    println!("\n  {}", ts.bold("Trials:"));
                    for t in &result.trials {
                        let o = human_outcome(t.outcome.as_str());
                        let tag = match t.outcome {
                            TrialOutcome::Passed => ts.green(o),
                            TrialOutcome::MatchedFailure => ts.red(o),
                            _ => ts.yellow(o),
                        };
                        let cached = if t.cached { " (cached)" } else { "" };
                        println!(
                            "    #{:02}  {:<12}  {:<9}  {}{cached}",
                            t.id,
                            human_phase(t.phase.as_str()),
                            tag,
                            ts.dim(&format!("{}ms", t.duration_ms))
                        );
                    }
                }
                println!(
                    "{}",
                    ts.next_step("aftermath export --format markdown", "share clean report")
                );
            }

            Ok(match result.evidence {
                EvidenceLabel::VerifiedForCheck => AppExitCode::Success,
                _ if result.cancelled => AppExitCode::Cancelled,
                _ => AppExitCode::IncompleteOrUnsupported,
            })
        }
        Commands::Verify { target } => {
            let store = Store::open(&dirs.db_path())?;
            let inc = resolve_incident(&store, &cwd, &target)?;
            let trials = store.list_trials(&inc.id)?;
            if cli.json {
                let report: serde_json::Value = inc
                    .report_json
                    .as_deref()
                    .and_then(|s| serde_json::from_str(s).ok())
                    .unwrap_or_else(|| {
                        serde_json::json!({
                            "schema": 1,
                            "incident": inc.id,
                            "evidence": inc.evidence,
                            "trials": trials,
                        })
                    });
                println!("{}", to_clean_json(&report)?);
            } else {
                let ts = TermStyle::stdout();
                let ev = EvidenceLabel::parse_lossy(&inc.evidence);
                let badge = if ev == EvidenceLabel::VerifiedForCheck {
                    ts.badge_ok("VERIFIED FOR CHECK")
                } else {
                    ts.badge_warn(&ev.display_label().to_ascii_uppercase())
                };
                println!("{badge}  {}", ts.bold(&inc.id));
                println!("{}", ts.rule(64));
                if let Some(rep) = inc
                    .report_json
                    .as_deref()
                    .and_then(|s| serde_json::from_str::<crate::export::IncidentReportV1>(s).ok())
                {
                    println!("{}", ts.kv("Summary", human_evidence(&rep.evidence)));
                    println!(
                        "{}",
                        ts.kv(
                            "Check",
                            &format!(
                                "{} (exit {} · {})",
                                rep.check, rep.failure.exit, rep.failure.marker
                            )
                        )
                    );
                    println!(
                        "{}",
                        ts.kv(
                            "Culprit file",
                            &if rep.candidate_files.is_empty() {
                                "(none)".to_string()
                            } else {
                                ts.bold(&rep.candidate_files.join(", "))
                            }
                        )
                    );
                    println!(
                        "{}",
                        ts.kv(
                            "Trials",
                            &format!(
                                "{}  {}/{}",
                                ts.bar(rep.trials.used, rep.trials.limit, 18),
                                rep.trials.used,
                                rep.trials.limit
                            )
                        )
                    );
                    println!("\n  {}", ts.bold("4 clean-container control checks:"));
                    for (lbl, val, good) in [
                        (
                            "Original bug still fails",
                            rep.controls.failing.as_str(),
                            "matched",
                        ),
                        (
                            "Full fix still passes",
                            rep.controls.passing.as_str(),
                            "passed",
                        ),
                        (
                            "Subset alone passes",
                            rep.controls.subset.as_str(),
                            "passed",
                        ),
                        (
                            "Without fix fails again",
                            rep.controls.empty.as_str(),
                            "matched",
                        ),
                    ] {
                        let sym = if val.contains(good) {
                            ts.green("✓")
                        } else {
                            ts.yellow("·")
                        };
                        println!("    {sym} {lbl:<26} {val}");
                    }
                    if !rep.limits.is_empty() {
                        println!("\n  {}", ts.bold("Known limits:"));
                        for lim in &rep.limits {
                            println!("    · {}", ts.dim(lim));
                        }
                    }
                } else {
                    println!("{}", ts.kv("Evidence", ev.display_label()));
                    println!("{}", ts.kv("Trials", &trials.len().to_string()));
                }
                println!(
                    "{}",
                    ts.next_step(
                        "aftermath export --format markdown",
                        "generate a sanitised teammate report (use --json for raw schema)"
                    )
                );
            }
            Ok(if inc.evidence == "verified_for_check" {
                AppExitCode::Success
            } else {
                AppExitCode::IncompleteOrUnsupported
            })
        }
        Commands::Review { target } => {
            let store = Store::open(&dirs.db_path())?;
            let blobs = BlobStore::open(dirs.blobs_dir())?;
            let session = resolve_session(&store, &cwd, &target)?;
            let checkpoints = store.list_checkpoints(&session.id)?;
            let runs = store.list_runs(&session.id)?;
            let configured_checks: Vec<String> =
                load_project_config(&PathBuf::from(&session.root_path))
                    .map(|c| c.checks.keys().cloned().collect())
                    .unwrap_or_default();
            let first_cp = checkpoints.first();
            let last_cp = checkpoints.last();
            let from_files = match first_cp {
                Some(cp) => load_checkpoint_files(&store.list_entries(&cp.id)?, &blobs)?,
                None => BTreeMap::new(),
            };
            let to_files = match last_cp {
                Some(cp) => load_checkpoint_files(&store.list_entries(&cp.id)?, &blobs)?,
                None => BTreeMap::new(),
            };
            let review = build_session_review(
                &session.id,
                first_cp.map(|c| c.id.as_str()),
                last_cp.map(|c| c.id.as_str()),
                &from_files,
                &to_files,
                &runs,
                &configured_checks,
            );
            if cli.json {
                println!("{}", to_clean_json(&review)?);
            } else {
                let ts = TermStyle::stdout();
                println!("{}", ts.header("Session review", &review.session_id));
                println!("{}", ts.rule(64));
                println!("  {}", ts.dim(&review.authorship_note));
                println!("\n  {}", ts.bold("Check comparisons:"));
                for c in review.check_comparisons {
                    let lbl = c.status.replace('_', " ").to_ascii_uppercase();
                    let tag = match c.status.as_str() {
                        "recovered" | "unchanged_pass" => ts.badge_ok(&lbl),
                        "newly_failing" | "unchanged_fail" => ts.badge_fail(&lbl),
                        _ => ts.badge_info(&lbl),
                    };
                    println!("    {tag}  {}  {}", ts.bold(&c.check_name), ts.dim(&c.note));
                }
                println!("\n  {}", ts.bold("Observed file deltas:"));
                for f in review.changed_files {
                    let tag = match f.kind.as_str() {
                        "added" => ts.badge_ok("ADDED"),
                        "removed" => ts.badge_fail("REMOVED"),
                        _ => ts.badge_info("MODIFIED"),
                    };
                    println!(
                        "    {tag}  {}  {}/{}",
                        f.path,
                        ts.green(&format!("+{}", f.lines_added)),
                        ts.red(&format!("-{}", f.lines_removed))
                    );
                }
            }
            Ok(AppExitCode::Success)
        }
        Commands::Recall {
            query,
            project,
            runtime,
            evidence,
        } => {
            let store = Store::open(&dirs.db_path())?;
            let results = query_recall(
                &store,
                &RecallQuery {
                    tokens: query,
                    project,
                    runtime,
                    evidence,
                },
            )?;
            if cli.json {
                println!(
                    "{}",
                    to_clean_json(&serde_json::json!({
                        "schema": 1,
                        "results": results,
                    }))?
                );
            } else if results.is_empty() {
                let ts = TermStyle::stdout();
                println!(
                    "{}",
                    ts.dim("No matching prior incidents in local recall index.")
                );
            } else {
                let ts = TermStyle::stdout();
                println!(
                    "{}",
                    ts.header(
                        &format!("Recall matches ({})", results.len()),
                        "read-only index"
                    )
                );
                println!("{}", ts.rule(64));
                for r in results {
                    let tag = if r.evidence == "verified_for_check" {
                        ts.badge_ok("VERIFIED")
                    } else {
                        ts.badge_info(&r.evidence.to_ascii_uppercase())
                    };
                    println!(
                        "  {tag}  {}  {}",
                        ts.bold(&r.error_marker),
                        ts.dim(&format!("{} · {}", r.project_alias, r.date))
                    );
                    if !r.candidate_files.is_empty() {
                        println!("    Files: {}", r.candidate_files.join(", "));
                    }
                    println!("    {}", ts.dim(&sanitise_single_line(&r.context_summary)));
                }
            }
            Ok(AppExitCode::Success)
        }
        Commands::Recover {
            target,
            preview: _,
            export_patch,
        } => {
            let store = Store::open(&dirs.db_path())?;
            let blobs = BlobStore::open(dirs.blobs_dir())?;
            let session = resolve_session(&store, &cwd, &target)?;
            let checkpoints = store.list_checkpoints(&session.id)?;
            if checkpoints.len() < 2 {
                return Err(AppError::unsupported(
                    "At least two checkpoints are required to preview an inverse recovery patch.",
                ));
            }
            let base_cp = &checkpoints[0];
            let target_cp = &checkpoints[checkpoints.len() - 1];
            let base_files = load_checkpoint_files(&store.list_entries(&base_cp.id)?, &blobs)?;
            let target_files = load_checkpoint_files(&store.list_entries(&target_cp.id)?, &blobs)?;
            let mut all_paths: Vec<String> = base_files
                .keys()
                .chain(target_files.keys())
                .cloned()
                .collect();
            all_paths.sort();
            all_paths.dedup();
            let live_digests =
                snapshot_working_tree_digests(&PathBuf::from(&session.root_path), &all_paths);
            let items = build_recovery_preview(&base_files, &target_files, &live_digests);

            if let Some(dest) = export_patch {
                export_recovery_patch(&items, &dest)?;
            }

            if cli.json {
                println!(
                    "{}",
                    to_clean_json(&serde_json::json!({
                        "schema": 1,
                        "mode": "preview_only",
                        "items": items,
                    }))?
                );
            } else {
                let ts = TermStyle::stdout();
                println!(
                    "{}  {}",
                    ts.badge_ok("SAFE PREVIEW"),
                    ts.dim("direct overwrite disabled in v0.1")
                );
                println!("{}", ts.rule(64));
                for item in items {
                    let tag = if item.status == "clean" {
                        ts.badge_ok("CLEAN")
                    } else {
                        ts.badge_fail("CONFLICT")
                    };
                    println!("  {tag}  {}", ts.bold(&item.path));
                    if let Some(reason) = item.conflict_reason {
                        println!("    {}", ts.red(&reason));
                    }
                    for l in item.patch_text.lines() {
                        if l.starts_with('+') && !l.starts_with("+++") {
                            println!("    {}", ts.green(l));
                        } else if l.starts_with('-') && !l.starts_with("---") {
                            println!("    {}", ts.red(l));
                        } else if l.starts_with("@@") {
                            println!("    {}", ts.cyan(l));
                        } else {
                            println!("    {}", ts.dim(l));
                        }
                    }
                }
                println!(
                    "{}",
                    ts.next_step(
                        "aftermath recover --export-patch undo.patch",
                        "save reviewed inverse patch to a new file"
                    )
                );
            }
            Ok(AppExitCode::Success)
        }
        Commands::Export {
            target,
            format,
            include_procedure,
        } => {
            let store = Store::open(&dirs.db_path())?;
            let session = resolve_session(&store, &cwd, &target)?;
            let incidents = store.list_incidents(&session.id)?;
            let (report, argv, summary) = if let Some(inc) = incidents.first() {
                if let Some(raw) = &inc.report_json {
                    let parsed: crate::export::IncidentReportV1 = serde_json::from_str(raw)?;
                    let argv = load_project_config(&PathBuf::from(&session.root_path))
                        .ok()
                        .and_then(|c| c.checks.get(&parsed.check).map(|d| d.argv.clone()))
                        .unwrap_or_else(|| vec!["/fixture/probe".into(), parsed.check.clone()]);
                    (parsed, argv, "Recorded incident report.")
                } else {
                    build_fallback_report(&store, &session)?
                }
            } else {
                build_fallback_report(&store, &session)?
            };

            match format {
                ExportFormat::Json => {
                    println!("{}", to_clean_json(&report)?);
                }
                ExportFormat::Markdown => {
                    let md = build_export_markdown(
                        &session.project_alias,
                        &argv,
                        &report,
                        summary,
                        include_procedure,
                        &[],
                    );
                    println!("{md}");
                }
            }
            Ok(AppExitCode::Success)
        }
        Commands::Forget { session_id, yes } => {
            let store = Store::open(&dirs.db_path())?;
            let blobs = BlobStore::open(dirs.blobs_dir())?;
            let plan = store.plan_forget(&session_id)?;
            if !yes {
                if cli.json {
                    println!(
                        "{}",
                        to_clean_json(
                            &serde_json::json!({ "schema": 1, "dry_run": true, "plan": plan })
                        )?
                    );
                    return Ok(AppExitCode::Success);
                }
                println!(
                    "Forget plan for session {} ({})",
                    plan.session_id, plan.label
                );
                println!(
                    "  Events: {} | Checkpoints: {} | Entries: {} | Runs: {} | Incidents: {} | Trials: {} | Recall: {}",
                    plan.events, plan.checkpoints, plan.entries, plan.runs, plan.incidents, plan.trials, plan.recall_entries
                );
                println!(
                    "  Blobs: {} exclusive (will remove), {} shared (kept)",
                    plan.exclusive_blobs, plan.shared_blobs
                );
                println!("  Note: {}", plan.disclaimer);
                if !confirm_prompt("Permanently delete this session and unreferenced blobs?")? {
                    return Err(AppError::cancelled("Forget cancelled; nothing deleted."));
                }
            }
            let report = store.execute_forget(&session_id, &blobs)?;
            if cli.json {
                println!(
                    "{}",
                    to_clean_json(&serde_json::json!({ "schema": 1, "deleted": report }))?
                );
            } else {
                println!(
                    "Deleted session {} and removed {} unreferenced blob(s) ({} bytes reclaimed).",
                    report.session_id, report.gc.removed_blobs, report.gc.reclaimed_bytes
                );
                println!("Note: {}", report.disclaimer);
            }
            Ok(AppExitCode::Success)
        }
        Commands::Expire { yes } => {
            let store = Store::open(&dirs.db_path())?;
            let blobs = BlobStore::open(dirs.blobs_dir())?;
            if !yes {
                let now = Utc::now();
                let candidates: Vec<String> = store
                    .list_sessions()?
                    .into_iter()
                    .filter(|s| {
                        s.state != "RECORDING"
                            && chrono::DateTime::parse_from_rfc3339(&s.started_at)
                                .ok()
                                .is_some_and(|dt| {
                                    now - dt.with_timezone(&Utc)
                                        > chrono::Duration::days(s.retention_days as i64)
                                })
                    })
                    .map(|s| s.id)
                    .collect();
                if cli.json {
                    println!(
                        "{}",
                        to_clean_json(&serde_json::json!({
                            "schema": 1,
                            "dry_run": true,
                            "expired_candidates": candidates,
                        }))?
                    );
                    return Ok(AppExitCode::Success);
                }
                if candidates.is_empty() {
                    println!("No stopped sessions exceed their retention window.");
                    return Ok(AppExitCode::Success);
                }
                println!("Sessions past retention window: {}", candidates.join(", "));
                if !confirm_prompt("Delete expired sessions and unreferenced blobs?")? {
                    return Err(AppError::cancelled("Expire cancelled; nothing deleted."));
                }
            }
            let reports = store.expire_old_sessions(&blobs, Utc::now())?;
            if cli.json {
                println!(
                    "{}",
                    to_clean_json(&serde_json::json!({
                        "schema": 1,
                        "expired": reports,
                    }))?
                );
            } else {
                println!("Expired {} session(s).", reports.len());
                for r in reports {
                    println!(
                        "  Deleted {} ({} blobs / {} bytes reclaimed)",
                        r.session_id, r.gc.removed_blobs, r.gc.reclaimed_bytes
                    );
                }
            }
            Ok(AppExitCode::Success)
        }
    }
}

fn handle_theme(
    dirs: &AppDirs,
    cli: &Cli,
    action: ThemeAction,
    _no_color: bool,
) -> AppResult<AppExitCode> {
    match action {
        ThemeAction::List => {
            let loaded = load_appearance(dirs);
            if cli.json {
                let items: Vec<_> = ThemeId::ALL
                    .into_iter()
                    .map(|id| {
                        let def = theme_definition(id);
                        serde_json::json!({
                            "id": id.as_str(),
                            "name": def.name,
                            "tagline": def.tagline,
                            "saved": loaded.config.theme == id.as_str(),
                        })
                    })
                    .collect();
                println!(
                    "{}",
                    to_clean_json(&serde_json::json!({
                        "schema": 1,
                        "saved_theme": loaded.config.theme,
                        "themes": items,
                    }))?
                );
            } else {
                let ts = TermStyle::stdout();
                println!(
                    "{}",
                    ts.header("Built-in themes", "10 distinct Braille/ASCII scenes")
                );
                println!("{}", ts.rule(68));
                for (i, id) in ThemeId::ALL.into_iter().enumerate() {
                    let def = theme_definition(id);
                    let mark = if loaded.config.theme == id.as_str() {
                        ts.badge_ok("SAVED")
                    } else {
                        String::new()
                    };
                    let key = if i == 9 { 0 } else { i + 1 };
                    println!(
                        "  {} {:<14}  {}  {} {mark}",
                        ts.cyan(&format!("[{key}]")),
                        id.as_str(),
                        ts.bold(&format!("{:<14}", def.name)),
                        ts.dim(def.tagline)
                    );
                }
            }
            Ok(AppExitCode::Success)
        }
        ThemeAction::Preview { id } => {
            let valid = validate_theme_id(&id)?;
            if !io::stdout().is_terminal() {
                return Err(AppError::invalid(
                    "`theme preview` requires an interactive terminal (TTY).",
                ));
            }
            let cwd = std::env::current_dir()?;
            let cli_override = Cli {
                json: false,
                theme: Some(valid),
                no_splash: true,
                splash: false,
                reduced_motion: cli.reduced_motion,
                ascii: cli.ascii,
                high_contrast: cli.high_contrast,
                no_art: false,
                command: None,
            };
            let mut state = build_tui_state(dirs, &cwd, &cli_override, AppView::Overview, true)?;
            state.ambient_mode = true;
            state.preview_only_exit = true;
            run_tui(&mut state)?;
            Ok(AppExitCode::Success)
        }
        ThemeAction::Set { id } => {
            let valid = validate_theme_id(&id)?;
            let loaded = load_appearance(dirs);
            let mut next = loaded.config;
            next.theme = valid.clone();
            match save_appearance(dirs, &next, loaded.raw_hash.as_deref()) {
                SaveAppearanceOutcome::Saved { .. } => {
                    if cli.json {
                        println!(
                            "{}",
                            to_clean_json(&serde_json::json!({
                                "schema": 1,
                                "theme": valid,
                                "saved": true,
                            }))?
                        );
                    } else {
                        println!("✓ Saved theme: {valid}");
                    }
                    Ok(AppExitCode::Success)
                }
                SaveAppearanceOutcome::SessionOnly { reason } => Err(AppError::storage(format!(
                    "Could not persist theme `{valid}`: {reason}"
                ))),
                SaveAppearanceOutcome::Conflict { message } => Err(AppError::storage(message)),
            }
        }
    }
}

fn build_tui_state(
    dirs: &AppDirs,
    cwd: &Path,
    cli: &Cli,
    initial_view: AppView,
    preview_only: bool,
) -> AppResult<AppState> {
    let loaded = load_appearance(dirs);
    let mut cfg: AppearanceConfig = loaded.config;
    let mut warning = loaded.warning;

    if let Some(t) = &cli.theme {
        let valid = validate_theme_id(t)?;
        cfg.theme = valid;
    }
    if cli.reduced_motion {
        cfg.motion = MotionMode::Reduced;
    }
    if cli.ascii {
        cfg.glyphs = GlyphMode::Ascii;
    }
    if cli.high_contrast {
        cfg.high_contrast = true;
    }
    if cli.no_art {
        cfg.art = false;
    }

    let ui_state = load_local_ui_state(dirs);
    let show_splash = !preview_only
        && !cli.no_splash
        && cfg.motion != MotionMode::Off
        && (cli.splash
            || match cfg.splash {
                SplashMode::Always => true,
                SplashMode::Never => false,
                SplashMode::FirstLaunch => !ui_state.splash_completed,
            });

    let data = load_workspace_data(dirs, cwd, &mut warning);
    Ok(AppState::new(
        dirs.clone(),
        cfg,
        loaded.raw_hash,
        warning,
        std::env::var_os("NO_COLOR").is_some(),
        initial_view,
        show_splash,
        data,
    ))
}

/// Recursively clear read-only flags (e.g. Windows `.git/objects/**`) before deleting a directory.
fn remove_dir_all_force(path: &Path) -> AppResult<()> {
    if !path.exists() {
        return Ok(());
    }
    clear_readonly_recursive(path);
    std::fs::remove_dir_all(path)
        .map_err(|e| AppError::storage(format!("Failed to clean {}: {e}", path.display())))
}

fn clear_readonly_recursive(path: &Path) {
    if let Ok(meta) = std::fs::symlink_metadata(path) {
        let mut perms = meta.permissions();
        if perms.readonly() {
            #[allow(clippy::permissions_set_readonly_false)]
            perms.set_readonly(false);
            let _ = std::fs::set_permissions(path, perms);
        }
        if meta.file_type().is_dir() {
            if let Ok(entries) = std::fs::read_dir(path) {
                for entry in entries.flatten() {
                    clear_readonly_recursive(&entry.path());
                }
            }
        }
    }
}

/// Create a real self-contained demo session inside `<data_dir>/demo-itinerary`
/// (only invoked when the user explicitly triggers `[d] Try 1-min demo`).
/// Never touches any user repository and never fabricates container check results.
pub fn setup_and_load_demo(dirs: &AppDirs) -> AppResult<(LoadedWorkspaceData, String)> {
    setup_and_load_demo_with_progress(dirs, &AtomicBool::new(false), |_| {})
}

/// Progress-reporting variant of `setup_and_load_demo` used by the background TUI worker.
pub fn setup_and_load_demo_with_progress(
    dirs: &AppDirs,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(&str),
) -> AppResult<(LoadedWorkspaceData, String)> {
    use std::sync::atomic::Ordering;

    if cancel.load(Ordering::SeqCst) {
        return Err(AppError::cancelled("Demo setup cancelled."));
    }
    let demo_repo = dirs.data_dir.join("demo-itinerary");
    on_progress("Demo 1/4: preparing temp Git repo...");
    if demo_repo.exists() {
        remove_dir_all_force(&demo_repo)?;
    }
    init_itinerary_fixture(&demo_repo)?;

    let cfg = load_project_config(&demo_repo)?;
    let blobs = BlobStore::open(dirs.blobs_dir())?;
    blobs.ensure_outside_repo(&demo_repo)?;
    let store = Store::open(&dirs.db_path())?;

    let root_id = compute_root_id(&demo_repo);
    if let Some(prev) = store.active_session_for_root(&root_id)? {
        let _ = stop_session(&store, &prev.id);
    }

    let docker = DockerRunner::new();
    let check_def = cfg
        .checks
        .get("itinerary")
        .ok_or_else(|| AppError::invalid("Demo fixture missing itinerary check"))?;
    let cap = docker.probe_capability(&check_def.runner_image);
    let (runner_mode, image_id, docker_ready) = match &cap {
        ReplayCapability::Available {
            runner_kind,
            image_id,
            ..
        } => (runner_kind.as_str(), image_id.as_str(), true),
        ReplayCapability::Unavailable { .. } => ("container-unavailable", "unresolved", false),
    };

    if cancel.load(Ordering::SeqCst) {
        return Err(AppError::cancelled("Demo setup cancelled."));
    }
    let (session, cp1, _) = start_session(
        &demo_repo,
        &cfg,
        "1-min demo: itinerary cache bug",
        &store,
        &blobs,
        runner_mode,
        &check_def.runner_image,
        image_id,
        &[],
    )?;

    let check_digest = crate::config::ProjectConfig::check_digest("itinerary", check_def)?;
    let mut docker_ran_ok = docker_ready;
    if docker_ready {
        on_progress("Demo 2/4: running failing check in Docker...");
        let f1 = load_checkpoint_bytes(&store.list_entries(&cp1.id)?, &blobs)?;
        let exec1 = docker.run_trial(
            &TrialInput {
                incident_id: format!("demo-fail-{}", session.id),
                trial_seq: 1,
                check_name: "itinerary".into(),
                check: check_def.clone(),
                expected_failure_exit: 1,
                expected_failure_marker: check_def.failure_marker.clone(),
                image_id: image_id.to_string(),
                files: f1,
                applied_paths: vec![],
                extra_sentinels: vec![],
            },
            cancel,
        )?;
        if exec1.cancelled {
            let _ = stop_session(&store, &session.id);
            return Err(AppError::cancelled("Demo setup cancelled."));
        }
        let v1 = match exec1.outcome {
            TrialOutcome::Passed => "pass",
            TrialOutcome::Timeout => "timeout",
            TrialOutcome::HarnessError => {
                docker_ran_ok = false;
                "error"
            }
            _ => "fail",
        };
        let _ = record_run(
            &store,
            &session.id,
            &cp1.id,
            "itinerary",
            &check_digest,
            image_id,
            v1,
            exec1.exit_code.unwrap_or(1),
            exec1.duration_ms,
            exec1.marker,
            exec1.note,
        )?;
    }

    if cancel.load(Ordering::SeqCst) {
        let _ = stop_session(&store, &session.id);
        return Err(AppError::cancelled("Demo setup cancelled."));
    }
    on_progress("Demo 3/4: applying fix + unrelated edit...");
    // Apply the real fix (src/cache.rs) plus an irrelevant comment edit (src/routes.rs).
    crate::fixture_gen::apply_itinerary_pass_edits(&demo_repo)?;
    let cp2 = record_checkpoint(
        &demo_repo,
        &session,
        "fixed cache key + harmless comment",
        &store,
        &blobs,
        crate::store::RuntimeFacts {
            os: format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH),
            runner_mode: runner_mode.to_string(),
            runner_image: check_def.runner_image.clone(),
            image_id: image_id.to_string(),
            cwd: ".".to_string(),
            env_present: vec![],
        },
        &[],
    )?;

    if docker_ready && docker_ran_ok {
        on_progress("Demo 4/4: running passing check in Docker...");
        let f2 = load_checkpoint_bytes(&store.list_entries(&cp2.id)?, &blobs)?;
        let exec2 = docker.run_trial(
            &TrialInput {
                incident_id: format!("demo-pass-{}", session.id),
                trial_seq: 2,
                check_name: "itinerary".into(),
                check: check_def.clone(),
                expected_failure_exit: 1,
                expected_failure_marker: check_def.failure_marker.clone(),
                image_id: image_id.to_string(),
                files: f2,
                applied_paths: vec![],
                extra_sentinels: vec![],
            },
            cancel,
        )?;
        if exec2.cancelled {
            let _ = stop_session(&store, &session.id);
            return Err(AppError::cancelled("Demo setup cancelled."));
        }
        let v2 = match exec2.outcome {
            TrialOutcome::Passed => "pass",
            TrialOutcome::Timeout => "timeout",
            TrialOutcome::HarnessError => {
                docker_ran_ok = false;
                "error"
            }
            _ => "fail",
        };
        let _ = record_run(
            &store,
            &session.id,
            &cp2.id,
            "itinerary",
            &check_digest,
            image_id,
            v2,
            exec2.exit_code.unwrap_or(0),
            exec2.duration_ms,
            exec2.marker,
            exec2.note,
        )?;
    }

    let _ = stop_session(&store, &session.id)?;

    let mut warn = None;
    let data = load_workspace_data(dirs, &demo_repo, &mut warn);
    let note = if docker_ready && docker_ran_ok {
        "✓ Demo ready (fail + fix captured in Docker). Press [i] to find culprit.".to_string()
    } else if docker_ready {
        "✓ Demo snapshots saved, but Docker check returned harness error.".to_string()
    } else {
        "✓ Demo snapshots loaded (Docker offline — browse Timeline & Review).".to_string()
    };
    Ok((data, note))
}

fn load_isolation_from_store(
    store: &Store,
    inc: &IncidentRecord,
    all_changed_paths: &[String],
    runner_mode: &str,
    image_id: &str,
) -> Option<IsolationResult> {
    let raw = inc.report_json.as_deref()?;
    let rep: crate::export::IncidentReportV1 = serde_json::from_str(raw).ok()?;
    let trials_db = store.list_trials(&inc.id).unwrap_or_default();
    let trials: Vec<crate::reduce::TrialRecord> = trials_db
        .into_iter()
        .map(|t| {
            let phase = match t.phase.as_str() {
                "control_fail" => crate::reduce::TrialPhase::ControlFail,
                "control_pass" => crate::reduce::TrialPhase::ControlPass,
                "verify_subset" => crate::reduce::TrialPhase::VerifySubset,
                "verify_empty" => crate::reduce::TrialPhase::VerifyEmpty,
                "minimality" => crate::reduce::TrialPhase::Minimality,
                _ => crate::reduce::TrialPhase::Reduce,
            };
            let outcome = match t.outcome.as_str() {
                "passed" => TrialOutcome::Passed,
                "matched_failure" => TrialOutcome::MatchedFailure,
                "different_failure" => TrialOutcome::DifferentFailure,
                "timeout" => TrialOutcome::Timeout,
                "skipped_budget" => TrialOutcome::SkippedBudget,
                _ => TrialOutcome::HarnessError,
            };
            crate::reduce::TrialRecord {
                id: t.trial_seq.max(0) as usize,
                phase,
                applied_files: t.applied_files,
                removed_files: t.removed_files,
                outcome,
                exit_code: t.exit_code,
                marker: t.marker,
                duration_ms: t.duration_ms,
                cached: t.cached,
                input_digest: t.input_digest,
                container_id: t.container_id,
                note: t.note,
            }
        })
        .collect();
    let evidence = EvidenceLabel::parse_lossy(&rep.evidence);
    let discarded_files: Vec<String> = all_changed_paths
        .iter()
        .filter(|p| !rep.candidate_files.contains(*p))
        .cloned()
        .collect();
    let elapsed_ms: u64 = trials
        .iter()
        .filter(|t| !t.cached)
        .map(|t| t.duration_ms)
        .sum();
    let one_change_minimal = evidence == EvidenceLabel::VerifiedForCheck
        && (rep.candidate_files.len() <= 1
            || trials
                .iter()
                .any(|t| t.phase == crate::reduce::TrialPhase::Minimality));
    let reason = if evidence == EvidenceLabel::VerifiedForCheck {
        format!(
            "Persisted result: {} passed subset and failed empty control ({} trials).",
            rep.candidate_files.join(", "),
            rep.trials.used
        )
    } else {
        format!(
            "Persisted result: {} ({} / {} trials).",
            evidence.display_label(),
            rep.trials.used,
            rep.trials.limit
        )
    };
    Some(IsolationResult {
        incident_id: rep.incident,
        check_name: rep.check,
        from_checkpoint_id: rep.from,
        to_checkpoint_id: rep.to,
        image_id: image_id.to_string(),
        runner_mode: runner_mode.to_string(),
        evidence,
        failure: crate::incident::FailureSignature {
            exit: rep.failure.exit,
            marker: rep.failure.marker,
            summary: String::new(),
        },
        candidate_files: rep.candidate_files.clone(),
        best_tested_set: rep.candidate_files,
        discarded_files,
        trials,
        trials_used: rep.trials.used,
        trials_limit: rep.trials.limit,
        elapsed_ms,
        time_limit_ms: 0,
        controls: rep.controls,
        one_change_minimal,
        limits: rep.limits,
        reason,
        cancelled: false,
    })
}

/// Rebuild export markdown and recall index entries in-memory after an in-TUI isolation completes.
pub fn refresh_workspace_after_isolation(dirs: &AppDirs, data: &mut LoadedWorkspaceData) {
    let Ok(store) = Store::open(&dirs.db_path()) else {
        return;
    };
    if let Ok(items) = store.search_recall("", None, None, None) {
        data.recall_items = items;
    }
    let Some(session) = &data.session else {
        return;
    };
    let project_cfg = load_project_config(&PathBuf::from(&session.root_path)).ok();
    if let Some(iso) = &data.isolation {
        let rep = build_incident_report_v1(
            &iso.incident_id,
            &iso.check_name,
            &iso.from_checkpoint_id,
            &iso.to_checkpoint_id,
            iso.evidence.as_str(),
            &iso.failure,
            &iso.candidate_files,
            iso.trials_used,
            iso.trials_limit,
            iso.controls.clone(),
            &iso.limits,
            &[],
        );
        let argv = project_cfg
            .as_ref()
            .and_then(|c| c.checks.get(&rep.check).map(|d| d.argv.clone()))
            .unwrap_or_else(|| vec!["/fixture/probe".into(), rep.check.clone()]);
        data.export_markdown =
            build_export_markdown(&session.project_alias, &argv, &rep, &iso.reason, true, &[]);
    }
}

pub fn load_workspace_data(
    dirs: &AppDirs,
    cwd: &Path,
    _warning: &mut Option<String>,
) -> LoadedWorkspaceData {
    let mut data = LoadedWorkspaceData::default();
    let repo_root = detect_git_root(cwd).ok();
    data.repo_root = repo_root.clone();

    let mut probed_image = repo_root
        .as_deref()
        .and_then(|r| load_project_config(r).ok())
        .and_then(|c| c.checks.values().next().map(|ch| ch.runner_image.clone()))
        .unwrap_or_else(|| "aftermath-fixture:local".to_string());
    data.replay_capability = DockerRunner::new().probe_capability(&probed_image);

    if let Some(root) = &repo_root {
        data.project_alias = root
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("project")
            .to_string();
        if let Ok(cfg) = load_project_config(root) {
            if let Some(p) = &cfg.project {
                data.project_alias = p.clone();
            }
            if let Ok(scope) = preview_scope(root, &cfg, &[]) {
                data.scope_included = scope.included_paths;
                data.scope_omitted = scope
                    .omitted_paths
                    .into_iter()
                    .map(|o| (o.path, o.reason))
                    .collect();
            }
        }
    }

    let store = match Store::open(&dirs.db_path()) {
        Ok(s) => s,
        Err(_) => return data,
    };
    let blobs = BlobStore::open(dirs.blobs_dir()).ok();

    if let Ok(items) = store.search_recall("", None, None, None) {
        data.recall_items = items;
    }

    let root_id = repo_root.as_deref().map(compute_root_id);
    let session = store
        .latest_session(root_id.as_deref())
        .ok()
        .flatten()
        .or_else(|| store.latest_session(None).ok().flatten());

    let Some(session) = session else {
        return data;
    };
    let session_root = PathBuf::from(&session.root_path);
    let cwd_matches_session = root_id.as_deref() == Some(session.root_id.as_str());
    let effective_root = if cwd_matches_session {
        repo_root.clone().unwrap_or_else(|| session_root.clone())
    } else {
        session_root.clone()
    };

    data.project_alias = session.project_alias.clone();
    data.events = store.list_events(&session.id).unwrap_or_default();
    data.checkpoints = store.list_checkpoints(&session.id).unwrap_or_default();
    data.runs = store.list_runs(&session.id).unwrap_or_default();

    let project_cfg = load_project_config(&effective_root).ok();
    if let Some(cfg) = &project_cfg {
        if let Some(img) = cfg.checks.values().next().map(|ch| ch.runner_image.clone()) {
            if img != probed_image {
                probed_image = img;
                data.replay_capability = DockerRunner::new().probe_capability(&probed_image);
            }
        }
        if !cwd_matches_session {
            if let Ok(scope) = preview_scope(&effective_root, cfg, &[]) {
                data.scope_included = scope.included_paths;
                data.scope_omitted = scope
                    .omitted_paths
                    .into_iter()
                    .map(|o| (o.path, o.reason))
                    .collect();
            }
        }
    }

    let linked_units = project_cfg
        .as_ref()
        .map(|c| c.linked_units.clone())
        .unwrap_or_default();
    let configured_checks: Vec<String> = project_cfg
        .as_ref()
        .map(|c| c.checks.keys().cloned().collect())
        .unwrap_or_default();

    let raw_pair = pair_incident(&data.runs, None, None, None);
    let pair = raw_pair.and_then(|rp| {
        let fc = data
            .checkpoints
            .iter()
            .find(|c| c.id == rp.fail_run.checkpoint_id);
        let pc = rp
            .pass_run
            .as_ref()
            .and_then(|pr| data.checkpoints.iter().find(|c| c.id == pr.checkpoint_id));
        pair_incident(&data.runs, fc, pc, None)
    });

    if let Some(ref p) = pair {
        if let (Some(b), Some(fc), Some(pc)) = (
            blobs.as_ref(),
            data.checkpoints
                .iter()
                .find(|c| c.id == p.fail_run.checkpoint_id),
            p.pass_run
                .as_ref()
                .and_then(|pr| data.checkpoints.iter().find(|c| c.id == pr.checkpoint_id)),
        ) {
            if let (Ok(fe), Ok(pe)) = (store.list_entries(&fc.id), store.list_entries(&pc.id)) {
                if let (Ok(ff), Ok(pf)) =
                    (load_checkpoint_files(&fe, b), load_checkpoint_files(&pe, b))
                {
                    data.diffs = compute_checkpoint_diff(&ff, &pf);
                    data.candidates = rank_candidates(
                        &data.diffs,
                        &p.check_name,
                        &p.failure_signature.marker,
                        &p.failure_signature.summary,
                        &linked_units,
                    );
                    let mut paths: Vec<String> = ff.keys().chain(pf.keys()).cloned().collect();
                    paths.sort();
                    paths.dedup();
                    let live = snapshot_working_tree_digests(&effective_root, &paths);
                    data.recovery_items = build_recovery_preview(&ff, &pf, &live);
                    data.review = Some(build_session_review(
                        &session.id,
                        Some(&fc.id),
                        Some(&pc.id),
                        &ff,
                        &pf,
                        &data.runs,
                        &configured_checks,
                    ));

                    if let (Some(cfg), Some(check_def)) = (
                        project_cfg.as_ref(),
                        project_cfg
                            .as_ref()
                            .and_then(|c| c.checks.get(&p.check_name)),
                    ) {
                        if let (Ok(fail_bytes), Ok(pass_bytes), Ok(check_digest)) = (
                            load_checkpoint_bytes(&fe, b),
                            load_checkpoint_bytes(&pe, b),
                            crate::config::ProjectConfig::check_digest(&p.check_name, check_def),
                        ) {
                            let pass_run_id =
                                p.pass_run.as_ref().map(|r| r.id.as_str()).unwrap_or("open");
                            let incident_id = format!(
                                "i-{}",
                                &blake3_hex(
                                    format!("{}:{}", p.fail_run.id, pass_run_id).as_bytes()
                                )[..8]
                            );
                            let mut all_linked = linked_units.clone();
                            for (old_p, new_p) in detect_git_renames(&effective_root) {
                                all_linked.push(vec![old_p, new_p]);
                            }
                            data.pending_isolation = Some(IsolationRequest {
                                incident_id,
                                check_name: p.check_name.clone(),
                                check: check_def.clone(),
                                check_digest,
                                from_checkpoint_id: fc.id.clone(),
                                to_checkpoint_id: pc.id.clone(),
                                from_cwd: fc.runtime.cwd.clone(),
                                to_cwd: pc.runtime.cwd.clone(),
                                from_completeness: fc.completeness.clone(),
                                omitted_paths: fc
                                    .omitted_paths
                                    .iter()
                                    .map(|o| o.path.clone())
                                    .collect(),
                                fail_files: fail_bytes,
                                pass_files: pass_bytes,
                                linked_units: all_linked,
                                failure: p.failure_signature.clone(),
                                max_trials: cfg.replay.max_trials,
                                max_seconds: cfg.replay.max_seconds,
                                repeats: cfg.replay.repeats,
                                extra_sentinels: vec![],
                            });
                        }
                    }
                }
            }
        }
    } else if let (Some(b), Some(fc), Some(pc)) = (
        blobs.as_ref(),
        data.checkpoints.first(),
        data.checkpoints
            .last()
            .filter(|_| data.checkpoints.len() >= 2),
    ) {
        if let (Ok(fe), Ok(pe)) = (store.list_entries(&fc.id), store.list_entries(&pc.id)) {
            if let (Ok(ff), Ok(pf)) = (load_checkpoint_files(&fe, b), load_checkpoint_files(&pe, b))
            {
                data.diffs = compute_checkpoint_diff(&ff, &pf);
                let mut paths: Vec<String> = ff.keys().chain(pf.keys()).cloned().collect();
                paths.sort();
                paths.dedup();
                let live = snapshot_working_tree_digests(&effective_root, &paths);
                data.recovery_items = build_recovery_preview(&ff, &pf, &live);
                data.review = Some(build_session_review(
                    &session.id,
                    Some(&fc.id),
                    Some(&pc.id),
                    &ff,
                    &pf,
                    &data.runs,
                    &configured_checks,
                ));
            }
        }
    }
    data.paired_incident = pair;

    let changed_paths: Vec<String> = data.diffs.iter().map(|d| d.path.clone()).collect();
    let (runner_mode, image_id) = match &data.replay_capability {
        ReplayCapability::Available {
            runner_kind,
            image_id,
            ..
        } => (runner_kind.as_str(), image_id.as_str()),
        ReplayCapability::Unavailable { .. } => ("persisted", "persisted"),
    };

    if let Ok(incidents) = store.list_incidents(&session.id) {
        if let Some(inc) = incidents.first() {
            data.isolation =
                load_isolation_from_store(&store, inc, &changed_paths, runner_mode, image_id);
            if let Some(raw) = &inc.report_json {
                if let Ok(rep) = serde_json::from_str::<crate::export::IncidentReportV1>(raw) {
                    let argv = project_cfg
                        .as_ref()
                        .and_then(|c| c.checks.get(&rep.check).map(|d| d.argv.clone()))
                        .unwrap_or_else(|| vec!["/fixture/probe".into(), rep.check.clone()]);
                    let summary = data
                        .isolation
                        .as_ref()
                        .map(|iso| iso.reason.as_str())
                        .unwrap_or("Persisted incident report.");
                    data.export_markdown = build_export_markdown(
                        &session.project_alias,
                        &argv,
                        &rep,
                        summary,
                        true,
                        &[],
                    );
                }
            }
        }
    }

    if data.isolation.is_none() {
        if let Ok((rep, argv, summary)) = build_fallback_report(&store, &session) {
            data.export_markdown =
                build_export_markdown(&session.project_alias, &argv, &rep, summary, true, &[]);
        }
    }

    data.session = Some(session);
    data
}

fn resolve_session(
    store: &Store,
    cwd: &Path,
    target: &str,
) -> AppResult<crate::store::SessionRecord> {
    if target == "latest" {
        let root_id = detect_git_root(cwd).ok().map(|p| compute_root_id(&p));
        store
            .latest_session(root_id.as_deref())?
            .or(store.latest_session(None)?)
            .ok_or_else(|| AppError::invalid("No recorded sessions found."))
    } else if let Some(s) = store.get_session(target)? {
        Ok(s)
    } else if let Some(inc) = store.get_incident(target)? {
        store
            .get_session(&inc.session_id)?
            .ok_or_else(|| AppError::invalid(format!("Session for incident `{target}` missing.")))
    } else {
        Err(AppError::invalid(format!(
            "Session or incident `{target}` not found."
        )))
    }
}

fn resolve_incident(store: &Store, cwd: &Path, target: &str) -> AppResult<IncidentRecord> {
    if let Some(inc) = store.get_incident(target)? {
        return Ok(inc);
    }
    let session = resolve_session(store, cwd, target)?;
    store
        .list_incidents(&session.id)?
        .into_iter()
        .next()
        .ok_or_else(|| {
            AppError::unsupported(format!(
                "No isolated incident recorded for session `{}`.",
                session.id
            ))
        })
}

fn build_fallback_report(
    store: &Store,
    session: &crate::store::SessionRecord,
) -> AppResult<(crate::export::IncidentReportV1, Vec<String>, &'static str)> {
    let runs = store.list_runs(&session.id)?;
    let pair = pair_incident(&runs, None, None, None);
    let (check, from_cp, to_cp, sig) = match pair {
        Some(p) => (
            p.check_name,
            p.fail_run.checkpoint_id,
            p.pass_run
                .map(|r| r.checkpoint_id)
                .unwrap_or_else(|| "open".into()),
            p.failure_signature,
        ),
        None => (
            "none".into(),
            "none".into(),
            "none".into(),
            crate::incident::FailureSignature {
                exit: 0,
                marker: "NONE".into(),
                summary: "No failing run recorded.".into(),
            },
        ),
    };
    let report = build_incident_report_v1(
        &format!("unisolated-{}", session.id),
        &check,
        &from_cp,
        &to_cp,
        "observed",
        &sig,
        &[],
        0,
        0,
        ReportControls {
            failing: "pending".into(),
            passing: "pending".into(),
            subset: "pending".into(),
            empty: "pending".into(),
        },
        &["Automated container isolation has not been executed for this session.".into()],
        &[],
    );
    Ok((
        report,
        vec!["/fixture/probe".into(), check],
        "Session recorded; automated isolation has not been run yet.",
    ))
}

pub fn persist_isolation_result(
    store: &Store,
    session: &crate::store::SessionRecord,
    failed_run_id: &str,
    recovered_run_id: Option<&str>,
    result: &IsolationResult,
) -> AppResult<()> {
    let report = build_incident_report_v1(
        &result.incident_id,
        &result.check_name,
        &result.from_checkpoint_id,
        &result.to_checkpoint_id,
        result.evidence.as_str(),
        &result.failure,
        &result.candidate_files,
        result.trials_used,
        result.trials_limit,
        result.controls.clone(),
        &result.limits,
        &[],
    );
    store.upsert_incident(&IncidentRecord {
        id: result.incident_id.clone(),
        session_id: session.id.clone(),
        check_name: result.check_name.clone(),
        failed_run: failed_run_id.to_string(),
        recovered_run: recovered_run_id.map(|s| s.to_string()),
        evidence: result.evidence.as_str().to_string(),
        report_json: Some(to_clean_json(&report)?),
        created_at: Utc::now().to_rfc3339(),
    })?;

    let persisted_trials: Vec<PersistedTrialRecord> = result
        .trials
        .iter()
        .map(|t| PersistedTrialRecord {
            incident_id: result.incident_id.clone(),
            trial_seq: t.id as i64,
            phase: t.phase.as_str().to_string(),
            input_digest: t.input_digest.clone(),
            applied_files: t.applied_files.clone(),
            removed_files: t.removed_files.clone(),
            outcome: t.outcome.as_str().to_string(),
            exit_code: t.exit_code,
            marker: t.marker.clone(),
            cached: t.cached,
            state: "done".to_string(),
            container_id: t.container_id.clone(),
            duration_ms: t.duration_ms,
            note: sanitise_text(&t.note, &[]).text,
        })
        .collect();
    store.replace_trials(&result.incident_id, &persisted_trials)?;

    store.upsert_recall(&RecallRecord {
        id: format!("rc-{}", result.incident_id),
        session_id: session.id.clone(),
        project_alias: session.project_alias.clone(),
        date: Utc::now().format("%Y-%m-%d").to_string(),
        check_name: result.check_name.clone(),
        error_marker: sanitise_text(&result.failure.marker, &[]).text,
        runtime_summary: format!("{} · {}", std::env::consts::OS, result.runner_mode),
        evidence: result.evidence.as_str().to_string(),
        candidate_files: result.candidate_files.clone(),
        context_summary: sanitise_text(&result.reason, &[]).text,
    })?;
    Ok(())
}

fn reconcile_crash_state(store: &Store) {
    if let Ok(stale) = store.reconcile_interrupted_trials() {
        let docker = DockerRunner::new();
        for cid in stale {
            docker.cleanup_owned(&cid);
            let _ = store.mark_owned_container_cleaned(&cid);
        }
    }
}

fn confirm_prompt(prompt: &str) -> AppResult<bool> {
    if !io::stdin().is_terminal() {
        return Err(AppError::invalid(
            "Non-interactive terminal requires `--yes` after reviewing the operation.",
        ));
    }
    print!("{prompt} [y/N]: ");
    io::stdout().flush()?;
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    Ok(matches!(
        line.trim().to_ascii_lowercase().as_str(),
        "y" | "yes"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn remove_dir_all_force_deletes_readonly_git_style_files() {
        let tmp = tempdir().unwrap();
        let target = tmp.path().join("demo");
        let obj_dir = target.join(".git/objects/ab");
        std::fs::create_dir_all(&obj_dir).unwrap();
        let ro_file = obj_dir.join("cdef1234");
        std::fs::write(&ro_file, b"immutable").unwrap();
        let mut perms = std::fs::metadata(&ro_file).unwrap().permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&ro_file, perms).unwrap();

        remove_dir_all_force(&target).unwrap();
        assert!(!target.exists());
    }
}
