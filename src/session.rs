use std::path::Path;

use chrono::Utc;

use crate::blobs::BlobStore;
use crate::capture::{
    capture_checkpoint, collect_env_presence, compute_root_id, preview_scope, ScopePreview,
};
use crate::config::ProjectConfig;
use crate::error::{AppError, AppResult};
use crate::policy::{sanitise_single_line, short_digest};
use crate::store::{CheckpointRecord, EventRecord, RunRecord, RuntimeFacts, SessionRecord, Store};

/// Start a new explicit-checkpoint session after consent verification.
/// Refuses to start a second active session for the same Git root.
#[allow(clippy::too_many_arguments)]
pub fn start_session(
    repo_root: &Path,
    cfg: &ProjectConfig,
    label: &str,
    store: &Store,
    blobs: &BlobStore,
    runner_mode: &str,
    runner_image: &str,
    image_id: &str,
    extra_sentinels: &[String],
) -> AppResult<(SessionRecord, CheckpointRecord, ScopePreview)> {
    let root_id = compute_root_id(repo_root);
    if let Some(existing) = store.active_session_for_root(&root_id)? {
        return Err(AppError::invalid(format!(
            "Session `{}` is already RECORDING in this Git root ({}). Stop it before starting another.",
            existing.id, existing.label
        ))
        .with_hint("Run `aftermath stop` first."));
    }

    let preview = preview_scope(repo_root, cfg, extra_sentinels)?;
    let now = Utc::now();
    let suffix =
        short_digest(format!("{root_id}:{}", now.timestamp_nanos_opt().unwrap_or(0)).as_bytes());
    let session_id = format!("s-{}-{}", now.format("%Y%m%d%H%M%S"), &suffix[..4]);
    let config_digest = cfg.canonical_digest()?;

    let session = SessionRecord {
        id: session_id.clone(),
        root_id,
        root_path: repo_root.to_string_lossy().into_owned(),
        project_alias: preview.project_alias.clone(),
        label: sanitise_single_line(label),
        mode: "explicit".to_string(),
        state: "RECORDING".to_string(),
        started_at: now.to_rfc3339(),
        stopped_at: None,
        include_patterns: cfg.include.clone(),
        exclude_patterns: cfg.exclude.clone(),
        max_file_kib: cfg.max_file_kib,
        max_session_mib: cfg.max_session_mib,
        retention_days: cfg.retention_days,
        config_digest,
        bytes_used: 0,
    };
    store.insert_session(&session)?;

    append_event(
        store,
        &session_id,
        "session_start",
        &format!("Started session \"{}\"", session.label),
        None,
        None,
        Some("info"),
        Some(&format!(
            "Root alias: {} · Cap: {} MiB · Explicit checkpoint mode",
            session.project_alias, session.max_session_mib
        )),
    )?;

    let env_names: Vec<String> = cfg
        .checks
        .values()
        .flat_map(|c| c.env_allowlist.iter().cloned())
        .collect();
    let runtime = RuntimeFacts {
        os: format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH),
        runner_mode: runner_mode.to_string(),
        runner_image: runner_image.to_string(),
        image_id: image_id.to_string(),
        cwd: ".".to_string(),
        env_present: collect_env_presence(&env_names),
    };

    let cp = record_checkpoint(
        repo_root,
        &session,
        "initial session snapshot",
        store,
        blobs,
        runtime,
        extra_sentinels,
    )?;

    let updated = store.get_session(&session_id)?.unwrap_or(session);
    Ok((updated, cp, preview))
}

/// Record a new immutable checkpoint for an active RECORDING session.
/// Refuses capture if the session has already been stopped!
pub fn record_checkpoint(
    repo_root: &Path,
    session: &SessionRecord,
    label: &str,
    store: &Store,
    blobs: &BlobStore,
    runtime: RuntimeFacts,
    extra_sentinels: &[String],
) -> AppResult<CheckpointRecord> {
    if session.state != "RECORDING" {
        return Err(AppError::invalid(format!(
            "Session `{}` is {} (capture stopped). Start a new session to capture further checkpoints.",
            session.id, session.state
        )));
    }

    let cp_num = store.next_checkpoint_seq(&session.id)?;
    let checkpoint_id = format!("{}-c{:02}", session.id, cp_num);
    let seq = store.next_event_seq(&session.id)?;

    let captured = capture_checkpoint(
        repo_root,
        &session.id,
        &checkpoint_id,
        seq,
        &sanitise_single_line(label),
        &session.include_patterns,
        &session.exclude_patterns,
        session.max_file_kib,
        session.max_session_mib,
        session.bytes_used,
        blobs,
        runtime,
        extra_sentinels,
    )?;

    store.insert_checkpoint(&captured.checkpoint, &captured.entries)?;
    store.add_session_bytes(&session.id, captured.checkpoint.bytes_used)?;

    for omitted in &captured.checkpoint.omitted_paths {
        let ev_seq = store.next_event_seq(&session.id)?;
        store.append_event(&EventRecord {
            session_id: session.id.clone(),
            seq: ev_seq,
            time: Utc::now().to_rfc3339(),
            kind: "policy_skip".to_string(),
            summary: format!(
                "Skipped {} ({})",
                sanitise_single_line(&omitted.path),
                omitted.reason
            ),
            checkpoint_id: Some(checkpoint_id.clone()),
            run_id: None,
            verdict: Some("info".to_string()),
            detail: None,
        })?;
    }

    append_event(
        store,
        &session.id,
        "checkpoint",
        &format!(
            "Captured {} — {} ({} files, {})",
            checkpoint_id,
            captured.checkpoint.label,
            captured.entries.len(),
            captured.checkpoint.completeness
        ),
        Some(&checkpoint_id),
        None,
        Some("info"),
        None,
    )?;

    Ok(captured.checkpoint)
}

/// Stop an active recording session cleanly so no further capture is permitted.
pub fn stop_session(store: &Store, session_id: &str) -> AppResult<SessionRecord> {
    let session = store
        .get_session(session_id)?
        .ok_or_else(|| AppError::invalid(format!("Session `{session_id}` not found")))?;
    if session.state != "RECORDING" {
        return Ok(session);
    }
    let stopped_at = Utc::now().to_rfc3339();
    store.update_session_state(session_id, "STOPPED", Some(&stopped_at))?;
    append_event(
        store,
        session_id,
        "session_stop",
        "Stopped capture boundary cleanly",
        None,
        None,
        Some("info"),
        None,
    )?;
    store
        .get_session(session_id)?
        .ok_or_else(|| AppError::storage("Session vanished after stop"))
}

/// Persist a check run outcome linked to an immutable checkpoint and emit an ordered timeline event.
#[allow(clippy::too_many_arguments)]
pub fn record_run(
    store: &Store,
    session_id: &str,
    checkpoint_id: &str,
    check_name: &str,
    check_digest: &str,
    image_id: &str,
    verdict: &str,
    exit_code: i32,
    duration_ms: u64,
    signature: Option<String>,
    summary: String,
) -> AppResult<RunRecord> {
    let run_num = store.next_run_count(session_id)?;
    let run_id = format!("{session_id}-r{run_num:02}");
    let seq = store.next_event_seq(session_id)?;
    let clean_summary = sanitise_single_line(&summary);
    let run = RunRecord {
        id: run_id.clone(),
        session_id: session_id.to_string(),
        checkpoint_id: checkpoint_id.to_string(),
        seq,
        time: Utc::now().to_rfc3339(),
        check_name: check_name.to_string(),
        check_digest: check_digest.to_string(),
        image_id: image_id.to_string(),
        verdict: verdict.to_string(),
        exit_code,
        duration_ms,
        signature: signature.map(|s| sanitise_single_line(&s)),
        summary: clean_summary.clone(),
    };
    store.insert_run(&run)?;

    append_event(
        store,
        session_id,
        "check_run",
        &format!(
            "Run {} {} · {} exit {} · {}",
            run_id,
            check_name,
            verdict.to_ascii_uppercase(),
            exit_code,
            clean_summary
        ),
        Some(checkpoint_id),
        Some(&run_id),
        Some(verdict),
        run.signature.as_deref(),
    )?;

    Ok(run)
}

#[allow(clippy::too_many_arguments)]
pub fn append_event(
    store: &Store,
    session_id: &str,
    kind: &str,
    summary: &str,
    checkpoint_id: Option<&str>,
    run_id: Option<&str>,
    verdict: Option<&str>,
    detail: Option<&str>,
) -> AppResult<EventRecord> {
    let seq = store.next_event_seq(session_id)?;
    let ev = EventRecord {
        session_id: session_id.to_string(),
        seq,
        time: Utc::now().to_rfc3339(),
        kind: kind.to_string(),
        summary: sanitise_single_line(summary),
        checkpoint_id: checkpoint_id.map(|s| s.to_string()),
        run_id: run_id.map(|s| s.to_string()),
        verdict: verdict.map(|s| s.to_string()),
        detail: detail.map(sanitise_single_line),
    };
    store.append_event(&ev)?;
    Ok(ev)
}
