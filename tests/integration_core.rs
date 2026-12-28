use std::collections::BTreeMap;
use std::fs;
use std::process::Command;
use std::sync::atomic::AtomicBool;

use aftermath::blobs::BlobStore;
use aftermath::capture::{
    compute_root_id, git_status_porcelain, load_checkpoint_bytes, load_checkpoint_files,
    snapshot_working_tree_digests,
};
use aftermath::config::{load_project_config, AppDirs, AppearanceConfig};
use aftermath::export::{build_export_markdown, build_incident_report_v1, to_clean_json};
use aftermath::fixture_gen::{apply_itinerary_pass_edits, init_itinerary_fixture};
use aftermath::incident::{EvidenceLabel, FailureSignature};
use aftermath::policy::sanitise_text;
use aftermath::reduce::{run_isolation, IsolationRequest};
use aftermath::replay::fake::{FakeProbeMode, FakeRunner};
use aftermath::session::{record_checkpoint, record_run, start_session, stop_session};
use aftermath::store::{RuntimeFacts, Store};
use aftermath::ui::render::draw_frame;
use aftermath::ui::state::{AppState, AppView, LoadedWorkspaceData};
use chrono::{Duration, Utc};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::backend::TestBackend;
use ratatui::Terminal;
use std::time::Instant;
use tempfile::tempdir;

#[test]
fn real_git_fixture_session_persists_stops_and_scrubs_without_mutating_tree() {
    let tmp = tempdir().unwrap();
    let repo = tmp.path().join("itinerary-repo");
    let app_root = tmp.path().join("app-data");
    let dirs = AppDirs::from_root(&app_root);

    init_itinerary_fixture(&repo).unwrap();
    let cfg = load_project_config(&repo).unwrap();
    let blobs = BlobStore::open(dirs.blobs_dir()).unwrap();
    let store = Store::open(&dirs.db_path()).unwrap();

    let (session, cp1, _) = start_session(
        &repo,
        &cfg,
        "itinerary regression",
        &store,
        &blobs,
        "fake-runner",
        "aftermath-fixture:local",
        "sha256:fake",
        &[],
    )
    .unwrap();
    assert_eq!(session.state, "RECORDING");

    // Second active session in same root MUST be refused.
    assert!(start_session(
        &repo,
        &cfg,
        "duplicate",
        &store,
        &blobs,
        "fake-runner",
        "aftermath-fixture:local",
        "sha256:fake",
        &[]
    )
    .is_err());

    let r1 = record_run(
        &store,
        &session.id,
        &cp1.id,
        "itinerary",
        "chk1",
        "sha256:fake",
        "fail",
        1,
        38,
        Some("CACHE_MISS".into()),
        "exit 1 CACHE_MISS".into(),
    )
    .unwrap();

    // Apply passing edits (cache key + irrelevant route comment), record checkpoint 2 & pass run
    apply_itinerary_pass_edits(&repo).unwrap();
    let rt = RuntimeFacts {
        os: std::env::consts::OS.into(),
        runner_mode: "fake-runner".into(),
        runner_image: "aftermath-fixture:local".into(),
        image_id: "sha256:fake".into(),
        cwd: ".".into(),
        env_present: vec![],
    };
    let cp2 = record_checkpoint(
        &repo,
        &session,
        "adjusted cache lookup",
        &store,
        &blobs,
        rt.clone(),
        &[],
    )
    .unwrap();
    let _r2 = record_run(
        &store,
        &session.id,
        &cp2.id,
        "itinerary",
        "chk1",
        "sha256:fake",
        "pass",
        0,
        36,
        None,
        "exit 0 passed".into(),
    )
    .unwrap();

    // Stop terminates capture.
    let stopped = stop_session(&store, &session.id).unwrap();
    assert_eq!(stopped.state, "STOPPED");
    assert!(record_checkpoint(&repo, &stopped, "after stop", &store, &blobs, rt, &[]).is_err());

    // Snapshot live git status & file digests before TUI scrubbing.
    let tracked_paths = vec![
        "src/cache.rs".to_string(),
        "src/routes.rs".to_string(),
        "tests/itinerary.rs".to_string(),
    ];
    let status_before = git_status_porcelain(&repo).unwrap();
    let digests_before = snapshot_working_tree_digests(&repo, &tracked_paths);

    // Drop and reopen DB to verify restart persistence.
    drop(store);
    let reopened = Store::open(&dirs.db_path()).unwrap();
    let loaded_sess = reopened
        .latest_session(Some(&compute_root_id(&repo)))
        .unwrap()
        .unwrap();
    assert_eq!(loaded_sess.id, session.id);
    let cps = reopened.list_checkpoints(&loaded_sess.id).unwrap();
    assert_eq!(cps.len(), 2);
    let evs = reopened.list_events(&loaded_sess.id).unwrap();
    assert!(evs.windows(2).all(|w| w[0].seq < w[1].seq));

    // Scrub backward and forward in Timeline TUI state.
    let data = LoadedWorkspaceData {
        session: Some(loaded_sess),
        checkpoints: cps.clone(),
        events: evs,
        ..Default::default()
    };
    let mut state = AppState::new(
        dirs.clone(),
        AppearanceConfig::default(),
        None,
        None,
        false,
        AppView::Timeline,
        false,
        data,
    );
    state.handle_key(KeyEvent::from(KeyCode::Left));
    state.handle_key(KeyEvent::from(KeyCode::Left));
    state.handle_key(KeyEvent::from(KeyCode::Right));
    let mut term = Terminal::new(TestBackend::new(136, 42)).unwrap();
    term.draw(|f| draw_frame(f, &state, Instant::now()))
        .unwrap();

    // Working tree MUST be untouched after scrubbing.
    assert_eq!(git_status_porcelain(&repo).unwrap(), status_before);
    assert_eq!(
        snapshot_working_tree_digests(&repo, &tracked_paths),
        digests_before
    );

    // Content-evaluated isolation isolates src/cache.rs cleanly.
    let fail_files =
        load_checkpoint_bytes(&reopened.list_entries(&cp1.id).unwrap(), &blobs).unwrap();
    let pass_files =
        load_checkpoint_bytes(&reopened.list_entries(&cp2.id).unwrap(), &blobs).unwrap();
    let req = IsolationRequest {
        incident_id: "i-git-1".into(),
        check_name: "itinerary".into(),
        check: cfg.checks["itinerary"].clone(),
        check_digest: "chk1".into(),
        from_checkpoint_id: cp1.id.clone(),
        to_checkpoint_id: cp2.id.clone(),
        from_cwd: ".".into(),
        to_cwd: ".".into(),
        from_completeness: cp1.completeness.clone(),
        omitted_paths: vec![],
        fail_files,
        pass_files,
        linked_units: vec![],
        failure: FailureSignature {
            exit: r1.exit_code,
            marker: "CACHE_MISS".into(),
            summary: r1.summary,
        },
        max_trials: 24,
        max_seconds: 60,
        repeats: 2,
        extra_sentinels: vec![],
    };
    let cancel = AtomicBool::new(false);
    let iso = run_isolation(
        &req,
        &FakeRunner::new(FakeProbeMode::ContentEvaluated),
        &cancel,
        |_| {},
    )
    .unwrap();
    assert_eq!(iso.evidence, EvidenceLabel::VerifiedForCheck);
    assert_eq!(iso.candidate_files, vec!["src/cache.rs"]);
    assert_eq!(iso.discarded_files, vec!["src/routes.rs"]);

    // JSON export must parse as single value with zero ANSI bytes.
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
    let json_out = to_clean_json(&rep).unwrap();
    assert!(!json_out.contains('\x1b'));
    let parsed: serde_json::Value = serde_json::from_str(&json_out).unwrap();
    assert_eq!(parsed["schema"], 1);
    assert_eq!(parsed["evidence"], "verified_for_check");
}

#[test]
fn secret_sentinel_absent_from_blobs_db_exports_and_rendered_output() {
    let sentinel = "AM_SECRET_SENTINEL_77AA99BB";
    let tmp = tempdir().unwrap();
    let repo = tmp.path().join("sec-repo");
    let app_root = tmp.path().join("sec-app");
    let dirs = AppDirs::from_root(&app_root);

    init_itinerary_fixture(&repo).unwrap();
    // Place secret sentinel in tracked .env AND in a tracked source file AND error output.
    fs::write(repo.join(".env"), format!("API_KEY={sentinel}\n")).unwrap();
    fs::write(
        repo.join("src/secret_leak.rs"),
        format!("pub const SECRET: &str = \"{sentinel}\";\n"),
    )
    .unwrap();
    let _ = Command::new("git")
        .arg("-C")
        .arg(&repo)
        .args(["add", "-f", ".env", "src/secret_leak.rs"])
        .status();
    let _ = Command::new("git")
        .arg("-C")
        .arg(&repo)
        .args(["commit", "-m", "add secret sentinel test files"])
        .status();

    let cfg = load_project_config(&repo).unwrap();
    let blobs = BlobStore::open(dirs.blobs_dir()).unwrap();
    let store = Store::open(&dirs.db_path()).unwrap();

    let (session, cp, _) = start_session(
        &repo,
        &cfg,
        "redaction test",
        &store,
        &blobs,
        "fake-runner",
        "aftermath-fixture:local",
        "sha256:fake",
        &[sentinel.to_string()],
    )
    .unwrap();
    assert_eq!(cp.completeness, "incomplete");

    // Verify sentinel is absent from every single stored blob.
    for blob_id in blobs.list_all().unwrap() {
        let content = String::from_utf8_lossy(&blobs.get(&blob_id).unwrap()).into_owned();
        assert!(
            !content.contains(sentinel),
            "sentinel leaked into blob {blob_id}"
        );
    }

    // Verify sentinel is redacted from error text, exports, and TUI buffer.
    let raw_err = format!("\x1b[31mFAIL\x1b[0m CACHE_MISS token={sentinel}");
    let clean_err = sanitise_text(&raw_err, &[sentinel.to_string()]).text;
    let _ = record_run(
        &store,
        &session.id,
        &cp.id,
        "itinerary",
        "chk1",
        "sha256:fake",
        "fail",
        1,
        10,
        Some("CACHE_MISS".into()),
        clean_err.clone(),
    )
    .unwrap();

    let rep = build_incident_report_v1(
        "i-sec",
        "itinerary",
        &cp.id,
        &cp.id,
        "incomplete",
        &FailureSignature {
            exit: 1,
            marker: format!("CACHE_MISS {sentinel}"),
            summary: raw_err,
        },
        &[],
        0,
        24,
        aftermath::export::ReportControls {
            failing: "pending".into(),
            passing: "pending".into(),
            subset: "pending".into(),
            empty: "pending".into(),
        },
        &["Coverage incomplete due to excluded files.".into()],
        &[sentinel.to_string()],
    );
    let md = build_export_markdown(
        "demo",
        &["/fixture/probe".into()],
        &rep,
        &clean_err,
        true,
        &[sentinel.to_string()],
    );
    let js = to_clean_json(&rep).unwrap();
    assert!(!md.contains(sentinel));
    assert!(!js.contains(sentinel));
    assert!(!js.contains('\x1b'));

    // Also verify DB raw bytes do not contain the sentinel.
    let db_bytes = fs::read(dirs.db_path()).unwrap();
    assert!(!String::from_utf8_lossy(&db_bytes).contains(sentinel));

    // Verify checkpoint files loaded never contain sentinel.
    let cp_files = load_checkpoint_files(&store.list_entries(&cp.id).unwrap(), &blobs).unwrap();
    for (_p, txt) in cp_files {
        assert!(!txt.contains(sentinel));
    }

    // Verify TUI render does not contain sentinel.
    let data = LoadedWorkspaceData {
        session: Some(session),
        events: store.list_events(&cp.session_id).unwrap(),
        checkpoints: vec![cp],
        export_markdown: md,
        ..Default::default()
    };
    let state = AppState::new(
        dirs,
        AppearanceConfig::default(),
        None,
        None,
        false,
        AppView::Export,
        false,
        data,
    );
    let mut term = Terminal::new(TestBackend::new(136, 42)).unwrap();
    term.draw(|f| draw_frame(f, &state, Instant::now()))
        .unwrap();
    let rendered: String = term
        .backend()
        .buffer()
        .content
        .iter()
        .map(|c| c.symbol())
        .collect();
    assert!(!rendered.contains(sentinel));
}

#[test]
fn retention_expiry_removes_old_stopped_sessions_and_blobs() {
    let tmp = tempdir().unwrap();
    let blobs = BlobStore::open(tmp.path().join("blobs")).unwrap();
    let store = Store::open(&tmp.path().join("aftermath.db")).unwrap();
    let b = blobs.put(b"expired data").unwrap();

    store
        .insert_session(&aftermath::store::SessionRecord {
            id: "s-old".into(),
            root_id: "r1".into(),
            root_path: "/tmp/old".into(),
            project_alias: "old".into(),
            label: "old".into(),
            mode: "explicit".into(),
            state: "STOPPED".into(),
            started_at: (Utc::now() - Duration::days(30)).to_rfc3339(),
            stopped_at: Some((Utc::now() - Duration::days(30)).to_rfc3339()),
            include_patterns: vec![],
            exclude_patterns: vec![],
            max_file_kib: 256,
            max_session_mib: 64,
            retention_days: 14,
            config_digest: "d".into(),
            bytes_used: 12,
        })
        .unwrap();
    store
        .insert_checkpoint(
            &aftermath::store::CheckpointRecord {
                id: "c-old".into(),
                session_id: "s-old".into(),
                seq: 1,
                label: "old".into(),
                time: Utc::now().to_rfc3339(),
                manifest_digest: "m".into(),
                completeness: "complete".into(),
                omitted_paths: vec![],
                runtime: RuntimeFacts {
                    os: "linux".into(),
                    runner_mode: "fake-runner".into(),
                    runner_image: "aftermath-fixture:local".into(),
                    image_id: "sha256:fake".into(),
                    cwd: ".".into(),
                    env_present: vec![],
                },
                bytes_used: 12,
            },
            &[aftermath::store::EntryRecord {
                checkpoint_id: "c-old".into(),
                path: "src/a.rs".into(),
                blob_id: b.clone(),
                mode: "100644".into(),
                bytes: 12,
            }],
        )
        .unwrap();

    let expired = store.expire_old_sessions(&blobs, Utc::now()).unwrap();
    assert_eq!(expired.len(), 1);
    assert!(!blobs.exists(&b));
}

#[test]
fn cli_non_tty_prints_help_and_theme_json_is_ansi_free() {
    let bin = env!("CARGO_BIN_EXE_aftermath");
    let help = Command::new(bin).output().unwrap();
    assert!(help.status.success());
    let help_text = String::from_utf8_lossy(&help.stdout);
    assert!(help_text.contains("Usage: aftermath"));

    let tmp = tempdir().unwrap();
    let list = Command::new(bin)
        .env("AFTERMATH_CONFIG_DIR", tmp.path().join("cfg"))
        .env("AFTERMATH_DATA_DIR", tmp.path().join("data"))
        .env("AFTERMATH_STATE_DIR", tmp.path().join("state"))
        .args(["--json", "theme", "list"])
        .output()
        .unwrap();
    assert!(list.status.success());
    let raw = String::from_utf8(list.stdout).unwrap();
    assert!(!raw.contains('\x1b'));
    let parsed: serde_json::Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(parsed["themes"].as_array().unwrap().len(), 10);

    let bad = Command::new(bin)
        .env("AFTERMATH_CONFIG_DIR", tmp.path().join("cfg"))
        .args(["theme", "set", "not-a-theme"])
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(2));
}

#[test]
fn background_worker_preserves_job_id_while_switching_themes() {
    let tmp = tempdir().unwrap();
    let dirs = AppDirs::from_root(tmp.path());
    let mut state = AppState::new(
        dirs,
        AppearanceConfig::default(),
        None,
        None,
        false,
        AppView::Isolate,
        false,
        LoadedWorkspaceData::default(),
    );
    let mut fail_files = BTreeMap::new();
    fail_files.insert("src/cache.rs".into(), (b"v1".to_vec(), "100644".into()));
    fail_files.insert("src/routes.rs".into(), (b"r1".to_vec(), "100644".into()));
    let mut pass_files = BTreeMap::new();
    pass_files.insert("src/cache.rs".into(), (b"v2".to_vec(), "100644".into()));
    pass_files.insert("src/routes.rs".into(), (b"r2".to_vec(), "100644".into()));
    let req = IsolationRequest {
        incident_id: "i-job".into(),
        check_name: "itinerary".into(),
        check: aftermath::config::CheckDefinition {
            argv: vec!["/fixture/probe".into(), "itinerary".into()],
            cwd: ".".into(),
            timeout_s: 15,
            runner_image: "aftermath-fixture:local".into(),
            expected_exit: 0,
            failure_marker: "CACHE_MISS".into(),
            env_allowlist: vec![],
        },
        check_digest: "chk1".into(),
        from_checkpoint_id: "c1".into(),
        to_checkpoint_id: "c2".into(),
        from_cwd: ".".into(),
        to_cwd: ".".into(),
        from_completeness: "complete".into(),
        omitted_paths: vec![],
        fail_files,
        pass_files,
        linked_units: vec![],
        failure: FailureSignature {
            exit: 1,
            marker: "CACHE_MISS".into(),
            summary: "CACHE_MISS".into(),
        },
        max_trials: 24,
        max_seconds: 60,
        repeats: 2,
        extra_sentinels: vec![],
    };

    let job_id = state.start_background_job(
        req,
        std::sync::Arc::new(FakeRunner::new(FakeProbeMode::CacheKey)),
    );
    state.open_theme_picker();
    for _ in 0..10 {
        state.handle_key(KeyEvent::from(KeyCode::Down));
        if let Some(active) = &state.active_job {
            assert_eq!(active.job_id, job_id);
        }
    }
    state.handle_key(KeyEvent::from(KeyCode::Esc));

    // Wait briefly for worker completion and verify result surfaced cleanly.
    for _ in 0..50 {
        state.poll_worker();
        if state.data.isolation.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(
        state.data.isolation.as_ref().unwrap().evidence,
        EvidenceLabel::VerifiedForCheck
    );
}

#[test]
fn load_workspace_from_outside_repo_restores_persisted_isolation_and_config() {
    let tmp = tempdir().unwrap();
    let repo = tmp.path().join("demo-repo");
    let app_root = tmp.path().join("app");
    let outside_dir = tmp.path().join("somewhere-else");
    fs::create_dir_all(&outside_dir).unwrap();
    let dirs = AppDirs::from_root(&app_root);

    init_itinerary_fixture(&repo).unwrap();
    let cfg = load_project_config(&repo).unwrap();
    let blobs = BlobStore::open(dirs.blobs_dir()).unwrap();
    let store = Store::open(&dirs.db_path()).unwrap();

    let (session, cp1, _) = start_session(
        &repo,
        &cfg,
        "outside load test",
        &store,
        &blobs,
        "fake-runner",
        "aftermath-fixture:local",
        "sha256:fake",
        &[],
    )
    .unwrap();
    let r1 = record_run(
        &store,
        &session.id,
        &cp1.id,
        "itinerary",
        "chk1",
        "sha256:fake",
        "fail",
        1,
        10,
        Some("CACHE_MISS".into()),
        "CACHE_MISS".into(),
    )
    .unwrap();
    apply_itinerary_pass_edits(&repo).unwrap();
    let cp2 = record_checkpoint(
        &repo,
        &session,
        "fixed",
        &store,
        &blobs,
        RuntimeFacts {
            os: "windows".into(),
            runner_mode: "fake-runner".into(),
            runner_image: "aftermath-fixture:local".into(),
            image_id: "sha256:fake".into(),
            cwd: ".".into(),
            env_present: vec![],
        },
        &[],
    )
    .unwrap();
    let r2 = record_run(
        &store,
        &session.id,
        &cp2.id,
        "itinerary",
        "chk1",
        "sha256:fake",
        "pass",
        0,
        10,
        None,
        "ok".into(),
    )
    .unwrap();
    stop_session(&store, &session.id).unwrap();

    let fail_files = load_checkpoint_bytes(&store.list_entries(&cp1.id).unwrap(), &blobs).unwrap();
    let pass_files = load_checkpoint_bytes(&store.list_entries(&cp2.id).unwrap(), &blobs).unwrap();
    let req = IsolationRequest {
        incident_id: "i-outside".into(),
        check_name: "itinerary".into(),
        check: cfg.checks["itinerary"].clone(),
        check_digest: "chk1".into(),
        from_checkpoint_id: cp1.id.clone(),
        to_checkpoint_id: cp2.id.clone(),
        from_cwd: ".".into(),
        to_cwd: ".".into(),
        from_completeness: cp1.completeness.clone(),
        omitted_paths: vec![],
        fail_files,
        pass_files,
        linked_units: vec![],
        failure: FailureSignature {
            exit: 1,
            marker: "CACHE_MISS".into(),
            summary: "CACHE_MISS".into(),
        },
        max_trials: 24,
        max_seconds: 60,
        repeats: 2,
        extra_sentinels: vec![],
    };
    let iso = run_isolation(
        &req,
        &FakeRunner::new(FakeProbeMode::ContentEvaluated),
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    aftermath::cli::persist_isolation_result(&store, &session, &r1.id, Some(&r2.id), &iso).unwrap();

    let mut warn = None;
    let loaded = aftermath::cli::load_workspace_data(&dirs, &outside_dir, &mut warn);
    assert!(loaded.pending_isolation.is_some());
    assert!(loaded.isolation.is_some());
    let loaded_iso = loaded.isolation.unwrap();
    assert_eq!(loaded_iso.evidence, EvidenceLabel::VerifiedForCheck);
    assert_eq!(loaded_iso.candidate_files, vec!["src/cache.rs"]);
    assert_eq!(loaded_iso.discarded_files, vec!["src/routes.rs"]);
    assert!(loaded.export_markdown.contains("verified_for_check"));
    assert!(!loaded.scope_included.is_empty());
    assert!(!loaded.recall_items.is_empty());
}

#[test]
fn poll_worker_refreshes_export_and_recall_after_completion() {
    let tmp = tempdir().unwrap();
    let app_root = tmp.path().join("app");
    let dirs = AppDirs::from_root(&app_root);
    let store = Store::open(&dirs.db_path()).unwrap();
    let session = aftermath::store::SessionRecord {
        id: "s-poll".into(),
        root_id: "r-poll".into(),
        root_path: tmp.path().to_string_lossy().into_owned(),
        project_alias: "poll-svc".into(),
        label: "poll".into(),
        mode: "explicit".into(),
        state: "STOPPED".into(),
        started_at: Utc::now().to_rfc3339(),
        stopped_at: Some(Utc::now().to_rfc3339()),
        include_patterns: vec![],
        exclude_patterns: vec![],
        max_file_kib: 256,
        max_session_mib: 64,
        retention_days: 14,
        config_digest: "d".into(),
        bytes_used: 0,
    };
    store.insert_session(&session).unwrap();
    store
        .insert_checkpoint(
            &aftermath::store::CheckpointRecord {
                id: "c1".into(),
                session_id: "s-poll".into(),
                seq: 1,
                label: "fail".into(),
                time: Utc::now().to_rfc3339(),
                manifest_digest: "m1".into(),
                completeness: "complete".into(),
                omitted_paths: vec![],
                runtime: RuntimeFacts {
                    os: "windows".into(),
                    runner_mode: "fake-runner".into(),
                    runner_image: "aftermath-fixture:local".into(),
                    image_id: "sha256:fake".into(),
                    cwd: ".".into(),
                    env_present: vec![],
                },
                bytes_used: 0,
            },
            &[],
        )
        .unwrap();
    store
        .insert_checkpoint(
            &aftermath::store::CheckpointRecord {
                id: "c2".into(),
                session_id: "s-poll".into(),
                seq: 2,
                label: "pass".into(),
                time: Utc::now().to_rfc3339(),
                manifest_digest: "m2".into(),
                completeness: "complete".into(),
                omitted_paths: vec![],
                runtime: RuntimeFacts {
                    os: "windows".into(),
                    runner_mode: "fake-runner".into(),
                    runner_image: "aftermath-fixture:local".into(),
                    image_id: "sha256:fake".into(),
                    cwd: ".".into(),
                    env_present: vec![],
                },
                bytes_used: 0,
            },
            &[],
        )
        .unwrap();
    let r1 = record_run(
        &store,
        "s-poll",
        "c1",
        "itinerary",
        "d",
        "sha256:fake",
        "fail",
        1,
        10,
        Some("CACHE_MISS".into()),
        "fail".into(),
    )
    .unwrap();
    let r2 = record_run(
        &store,
        "s-poll",
        "c2",
        "itinerary",
        "d",
        "sha256:fake",
        "pass",
        0,
        10,
        None,
        "pass".into(),
    )
    .unwrap();
    let pair = aftermath::incident::pair_incident(&[r1, r2], None, None, None).unwrap();

    let data = LoadedWorkspaceData {
        session: Some(session),
        paired_incident: Some(pair),
        ..Default::default()
    };
    let mut state = AppState::new(
        dirs,
        AppearanceConfig::default(),
        None,
        None,
        false,
        AppView::Isolate,
        false,
        data,
    );
    let mut fail_files = BTreeMap::new();
    fail_files.insert("src/cache.rs".into(), (b"v1".to_vec(), "100644".into()));
    let mut pass_files = BTreeMap::new();
    pass_files.insert("src/cache.rs".into(), (b"v2".to_vec(), "100644".into()));
    let req = IsolationRequest {
        incident_id: "i-poll".into(),
        check_name: "itinerary".into(),
        check: aftermath::config::CheckDefinition {
            argv: vec!["/fixture/probe".into(), "itinerary".into()],
            cwd: ".".into(),
            timeout_s: 15,
            runner_image: "aftermath-fixture:local".into(),
            expected_exit: 0,
            failure_marker: "CACHE_MISS".into(),
            env_allowlist: vec![],
        },
        check_digest: "chk1".into(),
        from_checkpoint_id: "c1".into(),
        to_checkpoint_id: "c2".into(),
        from_cwd: ".".into(),
        to_cwd: ".".into(),
        from_completeness: "complete".into(),
        omitted_paths: vec![],
        fail_files,
        pass_files,
        linked_units: vec![],
        failure: FailureSignature {
            exit: 1,
            marker: "CACHE_MISS".into(),
            summary: "CACHE_MISS".into(),
        },
        max_trials: 24,
        max_seconds: 60,
        repeats: 2,
        extra_sentinels: vec![],
    };
    state.start_background_job(
        req,
        std::sync::Arc::new(FakeRunner::new(FakeProbeMode::CacheKey)),
    );
    for _ in 0..50 {
        state.poll_worker();
        if state.data.isolation.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(state.data.export_markdown.contains("verified_for_check"));
    assert!(state.data.export_markdown.contains("src/cache.rs"));
    assert_eq!(state.data.recall_items.len(), 1);
}
