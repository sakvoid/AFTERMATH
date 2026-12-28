use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::config::CheckDefinition;
use crate::error::AppResult;
use crate::export::ReportControls;
use crate::incident::{EvidenceLabel, FailureSignature};
use crate::policy::{sanitise_text, short_digest};
use crate::replay::{ReplayRunner, TrialInput, TrialOutcome};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrialPhase {
    ControlFail,
    ControlPass,
    Reduce,
    VerifySubset,
    VerifyEmpty,
    Minimality,
}

impl TrialPhase {
    pub fn as_str(&self) -> &'static str {
        match self {
            TrialPhase::ControlFail => "control_fail",
            TrialPhase::ControlPass => "control_pass",
            TrialPhase::Reduce => "reduce",
            TrialPhase::VerifySubset => "verify_subset",
            TrialPhase::VerifyEmpty => "verify_empty",
            TrialPhase::Minimality => "minimality",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrialRecord {
    pub id: usize,
    pub phase: TrialPhase,
    pub applied_files: Vec<String>,
    pub removed_files: Vec<String>,
    pub outcome: TrialOutcome,
    pub exit_code: Option<i32>,
    pub marker: Option<String>,
    pub duration_ms: u64,
    pub cached: bool,
    pub input_digest: String,
    pub container_id: Option<String>,
    pub note: String,
}

/// Indivisible change unit (single file, linked rename pair, or configured dependency group).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeUnit {
    pub label: String,
    pub paths: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct IsolationRequest {
    pub incident_id: String,
    pub check_name: String,
    pub check: CheckDefinition,
    pub check_digest: String,
    pub from_checkpoint_id: String,
    pub to_checkpoint_id: String,
    pub from_cwd: String,
    pub to_cwd: String,
    pub from_completeness: String,
    pub omitted_paths: Vec<String>,
    pub fail_files: BTreeMap<String, (Vec<u8>, String)>,
    pub pass_files: BTreeMap<String, (Vec<u8>, String)>,
    pub linked_units: Vec<Vec<String>>,
    pub failure: FailureSignature,
    pub max_trials: usize,
    pub max_seconds: u64,
    pub repeats: usize,
    pub extra_sentinels: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IsolationResult {
    pub incident_id: String,
    pub check_name: String,
    pub from_checkpoint_id: String,
    pub to_checkpoint_id: String,
    pub image_id: String,
    pub runner_mode: String,
    pub evidence: EvidenceLabel,
    pub failure: FailureSignature,
    pub candidate_files: Vec<String>,
    pub best_tested_set: Vec<String>,
    pub discarded_files: Vec<String>,
    pub trials: Vec<TrialRecord>,
    pub trials_used: usize,
    pub trials_limit: usize,
    pub elapsed_ms: u64,
    pub time_limit_ms: u64,
    pub controls: ReportControls,
    pub one_change_minimal: bool,
    pub limits: Vec<String>,
    pub reason: String,
    pub cancelled: bool,
}

/// Group changed paths into sorted change units, keeping linked renames/dependencies together.
pub fn build_change_units(
    fail_files: &BTreeMap<String, (Vec<u8>, String)>,
    pass_files: &BTreeMap<String, (Vec<u8>, String)>,
    linked_units: &[Vec<String>],
) -> Vec<ChangeUnit> {
    let mut changed = BTreeSet::new();
    for k in fail_files.keys() {
        changed.insert(k.clone());
    }
    for k in pass_files.keys() {
        changed.insert(k.clone());
    }
    let changed_paths: Vec<String> = changed
        .into_iter()
        .filter(|p| fail_files.get(p) != pass_files.get(p))
        .collect();

    let mut assigned = BTreeSet::new();
    let mut units = Vec::new();

    for group in linked_units {
        let mut present: Vec<String> = group
            .iter()
            .filter(|p| changed_paths.binary_search(p).is_ok() && !assigned.contains(*p))
            .cloned()
            .collect();
        if !present.is_empty() {
            present.sort();
            present.dedup();
            for p in &present {
                assigned.insert(p.clone());
            }
            let label = if present.len() == 1 {
                present[0].clone()
            } else {
                format!("[{}]", present.join(" + "))
            };
            units.push(ChangeUnit {
                label,
                paths: present,
            });
        }
    }

    for p in changed_paths {
        if !assigned.contains(&p) {
            units.push(ChangeUnit {
                label: p.clone(),
                paths: vec![p],
            });
        }
    }

    units.sort_by(|a, b| a.paths.cmp(&b.paths));
    units
}

/// Snapshot map from repository-relative path to `(file_bytes, mode_string)`.
pub type SnapshotFiles = BTreeMap<String, (Vec<u8>, String)>;

fn materialize_snapshot(
    fail_files: &SnapshotFiles,
    pass_files: &SnapshotFiles,
    applied_units: &[ChangeUnit],
) -> (SnapshotFiles, Vec<String>) {
    let mut out = fail_files.clone();
    let mut applied_paths = Vec::new();
    for u in applied_units {
        for p in &u.paths {
            applied_paths.push(p.clone());
            match pass_files.get(p) {
                Some(entry) => {
                    out.insert(p.clone(), entry.clone());
                }
                None => {
                    out.remove(p);
                }
            }
        }
    }
    applied_paths.sort();
    applied_paths.dedup();
    (out, applied_paths)
}

fn flatten_paths(units: &[ChangeUnit]) -> Vec<String> {
    let mut out: Vec<String> = units.iter().flat_map(|u| u.paths.iter().cloned()).collect();
    out.sort();
    out.dedup();
    out
}

/// Pure, deterministic Delta Debugging file-level isolation engine implementing AFTERMATH.md §4.
/// - Repeats clean F and P controls bypassing the cache
/// - Reserves budget for final subset and empty controls
/// - Caches only deterministic reduction & minimality trials
/// - Never grants `verified_for_check` on unrelated failures, timeouts, flaky controls, missing inputs,
///   budget exhaustion, or cancellation.
pub fn run_isolation(
    req: &IsolationRequest,
    runner: &dyn ReplayRunner,
    cancel: &AtomicBool,
    mut on_trial: impl FnMut(&TrialRecord),
) -> AppResult<IsolationResult> {
    let wall_start = Instant::now();
    let time_limit_ms = req.max_seconds.saturating_mul(1000);
    let repeats = req.repeats.max(1);
    let max_trials = req.max_trials;

    let image_id = runner.resolve_image(&req.check.runner_image)?;
    let all_units = build_change_units(&req.fail_files, &req.pass_files, &req.linked_units);
    let all_paths = flatten_paths(&all_units);

    let mut limits = vec![format!("Only the {} check was replayed.", req.check_name)];
    if runner.mode_name() == "fake-runner" {
        limits.push("Executed in deterministic fake runner (unit/reference mode, not real container isolation).".to_string());
    } else {
        limits.push(format!(
            "Executed in restricted container runner ({}) with --network=none and no host mounts.",
            runner.mode_name()
        ));
    }
    if req.from_completeness == "incomplete" {
        limits.push(format!(
            "Source coverage incomplete: {} omitted by capture policy.",
            if req.omitted_paths.is_empty() {
                "sensitive/excluded files".to_string()
            } else {
                req.omitted_paths.join(", ")
            }
        ));
    }

    let mut trials: Vec<TrialRecord> = Vec::new();
    let mut cache: BTreeMap<String, (TrialOutcome, Option<i32>, Option<String>, String)> =
        BTreeMap::new();
    let mut elapsed_ms = 0u64;

    let mut fail_matched = 0usize;
    let mut fail_total = 0usize;
    let mut pass_matched = 0usize;
    let mut pass_total = 0usize;
    let mut subset_matched = 0usize;
    let mut subset_total = 0usize;
    let mut empty_matched = 0usize;
    let mut empty_total = 0usize;

    let fmt_controls =
        |fm: usize, ft: usize, pm: usize, pt: usize, sm: usize, st: usize, em: usize, et: usize| {
            ReportControls {
                failing: format!("{fm}/{} matched", if ft == 0 { repeats } else { ft }),
                passing: format!("{pm}/{} passed", if pt == 0 { repeats } else { pt }),
                subset: format!("{sm}/{} passed", if st == 0 { repeats } else { st }),
                empty: format!("{em}/{} matched", if et == 0 { repeats } else { et }),
            }
        };

    // Guard 0: Incomparable working directories
    if req.from_cwd != req.to_cwd {
        let mut l = limits;
        l.push("Working directory mismatch between snapshots; candidate label retained.".into());
        return Ok(make_inconclusive(
            req,
            image_id,
            runner.mode_name(),
            all_paths.clone(),
            all_paths,
            vec![],
            trials,
            0,
            time_limit_ms,
            fmt_controls(0, 0, 0, 0, 0, 0, 0, 0),
            l,
            format!("Incomparable cwd: {} vs {}", req.from_cwd, req.to_cwd),
            false,
        ));
    }

    let mut execute = |phase: TrialPhase,
                       applied: &[ChangeUnit],
                       allow_cache: bool,
                       trials: &mut Vec<TrialRecord>,
                       elapsed_ms: &mut u64|
     -> AppResult<Option<(TrialRecord, bool)>> {
        if cancel.load(Ordering::SeqCst) {
            return Ok(None);
        }
        if trials.len() >= max_trials {
            return Ok(None);
        }
        if wall_start.elapsed().as_millis() as u64 >= time_limit_ms && time_limit_ms > 0 {
            return Ok(None);
        }

        let (snapshot, applied_paths) =
            materialize_snapshot(&req.fail_files, &req.pass_files, applied);
        let removed_paths: Vec<String> = all_paths
            .iter()
            .filter(|p| !applied_paths.contains(p))
            .cloned()
            .collect();

        let cache_key_raw = format!(
            "{image_id}|{}|{}",
            req.check_digest,
            applied_paths.join(",")
        );
        let input_digest = short_digest(cache_key_raw.as_bytes());

        let (outcome, exit_code, marker, note, duration_ms, cached, container_id, was_cancelled) =
            if allow_cache {
                if let Some((o, ex, m, n)) = cache.get(&input_digest) {
                    (
                        o.clone(),
                        *ex,
                        m.clone(),
                        format!("{n} (cache hit)"),
                        0u64,
                        true,
                        None,
                        false,
                    )
                } else {
                    let exec = runner.run_trial(
                        &TrialInput {
                            incident_id: req.incident_id.clone(),
                            trial_seq: trials.len() + 1,
                            check_name: req.check_name.clone(),
                            check: req.check.clone(),
                            expected_failure_exit: req.failure.exit,
                            expected_failure_marker: req.failure.marker.clone(),
                            image_id: image_id.clone(),
                            files: snapshot,
                            applied_paths: applied_paths.clone(),
                            extra_sentinels: req.extra_sentinels.clone(),
                        },
                        cancel,
                    )?;
                    let clean_note = sanitise_text(&exec.note, &req.extra_sentinels).text;
                    cache.insert(
                        input_digest.clone(),
                        (
                            exec.outcome.clone(),
                            exec.exit_code,
                            exec.marker.clone(),
                            clean_note.clone(),
                        ),
                    );
                    (
                        exec.outcome,
                        exec.exit_code,
                        exec.marker,
                        clean_note,
                        exec.duration_ms,
                        false,
                        exec.container_id,
                        exec.cancelled,
                    )
                }
            } else {
                let exec = runner.run_trial(
                    &TrialInput {
                        incident_id: req.incident_id.clone(),
                        trial_seq: trials.len() + 1,
                        check_name: req.check_name.clone(),
                        check: req.check.clone(),
                        expected_failure_exit: req.failure.exit,
                        expected_failure_marker: req.failure.marker.clone(),
                        image_id: image_id.clone(),
                        files: snapshot,
                        applied_paths: applied_paths.clone(),
                        extra_sentinels: req.extra_sentinels.clone(),
                    },
                    cancel,
                )?;
                let clean_note = sanitise_text(&exec.note, &req.extra_sentinels).text;
                (
                    exec.outcome,
                    exec.exit_code,
                    exec.marker,
                    clean_note,
                    exec.duration_ms,
                    false,
                    exec.container_id,
                    exec.cancelled,
                )
            };

        let rec = TrialRecord {
            id: trials.len() + 1,
            phase,
            applied_files: applied_paths,
            removed_files: removed_paths,
            outcome,
            exit_code,
            marker,
            duration_ms,
            cached,
            input_digest,
            container_id,
            note,
        };
        *elapsed_ms = elapsed_ms.saturating_add(rec.duration_ms);
        on_trial(&rec);
        trials.push(rec.clone());
        Ok(Some((rec, was_cancelled)))
    };

    // Step 1: Failing controls (F repeated `repeats` times, cache bypassed)
    for _ in 0..repeats {
        let Some((rec, was_cancelled)) = execute(
            TrialPhase::ControlFail,
            &[],
            false,
            &mut trials,
            &mut elapsed_ms,
        )?
        else {
            let reason = if cancel.load(Ordering::SeqCst) {
                "Cancelled safely during failing controls.".into()
            } else {
                format!(
                    "Trial or time budget exhausted ({}/{max_trials}) during failing controls.",
                    trials.len()
                )
            };
            return Ok(make_inconclusive(
                req,
                image_id,
                runner.mode_name(),
                all_paths.clone(),
                all_paths,
                vec![],
                trials,
                elapsed_ms,
                time_limit_ms,
                fmt_controls(
                    fail_matched,
                    fail_total,
                    pass_matched,
                    pass_total,
                    subset_matched,
                    subset_total,
                    empty_matched,
                    empty_total,
                ),
                limits,
                reason,
                cancel.load(Ordering::SeqCst),
            ));
        };
        if was_cancelled {
            return Ok(make_inconclusive(
                req,
                image_id,
                runner.mode_name(),
                all_paths.clone(),
                all_paths,
                vec![],
                trials,
                elapsed_ms,
                time_limit_ms,
                fmt_controls(
                    fail_matched,
                    fail_total,
                    pass_matched,
                    pass_total,
                    subset_matched,
                    subset_total,
                    empty_matched,
                    empty_total,
                ),
                limits,
                "Cancelled safely during failing controls.".into(),
                true,
            ));
        }
        fail_total += 1;
        if rec.outcome == TrialOutcome::MatchedFailure {
            fail_matched += 1;
        } else {
            let reason = match rec.outcome {
                TrialOutcome::Timeout => format!(
                    "Failing control timed out ({}). Timeout is inconclusive.",
                    rec.marker.as_deref().unwrap_or("TIMEOUT")
                ),
                TrialOutcome::DifferentFailure => format!(
                    "Failing control produced a different failure signature ({}).",
                    rec.marker.as_deref().unwrap_or("UNKNOWN")
                ),
                TrialOutcome::HarnessError => format!("Runner harness error: {}", rec.note),
                _ => "Failing control did not reproduce the original failure consistently (flaky or non-deterministic).".into(),
            };
            return Ok(make_inconclusive(
                req,
                image_id,
                runner.mode_name(),
                all_paths.clone(),
                all_paths,
                vec![],
                trials,
                elapsed_ms,
                time_limit_ms,
                fmt_controls(
                    fail_matched,
                    fail_total,
                    pass_matched,
                    pass_total,
                    subset_matched,
                    subset_total,
                    empty_matched,
                    empty_total,
                ),
                limits,
                reason,
                false,
            ));
        }
    }

    // Step 2: Passing controls (P repeated `repeats` times, cache bypassed)
    for _ in 0..repeats {
        let Some((rec, was_cancelled)) = execute(
            TrialPhase::ControlPass,
            &all_units,
            false,
            &mut trials,
            &mut elapsed_ms,
        )?
        else {
            let reason = if cancel.load(Ordering::SeqCst) {
                "Cancelled safely during passing controls.".into()
            } else {
                format!(
                    "Trial or time budget exhausted ({}/{max_trials}) before passing controls completed.",
                    trials.len()
                )
            };
            return Ok(make_inconclusive(
                req,
                image_id,
                runner.mode_name(),
                all_paths.clone(),
                all_paths,
                vec![],
                trials,
                elapsed_ms,
                time_limit_ms,
                fmt_controls(
                    fail_matched,
                    fail_total,
                    pass_matched,
                    pass_total,
                    subset_matched,
                    subset_total,
                    empty_matched,
                    empty_total,
                ),
                limits,
                reason,
                cancel.load(Ordering::SeqCst),
            ));
        };
        if was_cancelled {
            return Ok(make_inconclusive(
                req,
                image_id,
                runner.mode_name(),
                all_paths.clone(),
                all_paths,
                vec![],
                trials,
                elapsed_ms,
                time_limit_ms,
                fmt_controls(
                    fail_matched,
                    fail_total,
                    pass_matched,
                    pass_total,
                    subset_matched,
                    subset_total,
                    empty_matched,
                    empty_total,
                ),
                limits,
                "Cancelled safely during passing controls.".into(),
                true,
            ));
        }
        pass_total += 1;
        if rec.outcome == TrialOutcome::Passed {
            pass_matched += 1;
        } else {
            return Ok(make_inconclusive(
                req,
                image_id,
                runner.mode_name(),
                all_paths.clone(),
                all_paths,
                vec![],
                trials,
                elapsed_ms,
                time_limit_ms,
                fmt_controls(
                    fail_matched,
                    fail_total,
                    pass_matched,
                    pass_total,
                    subset_matched,
                    subset_total,
                    empty_matched,
                    empty_total,
                ),
                limits,
                "Reference passing snapshot failed clean replay.".into(),
                false,
            ));
        }
    }

    // Reserve enough trials for final verification controls (subset + empty repeats)
    let reserved_controls = repeats * 2;
    let mut current_units = all_units.clone();
    let mut discarded: Vec<String> = Vec::new();
    let mut saw_different_or_timeout = false;
    let mut saw_unknown_note: Option<String> = None;

    // Step 3: Stable-order delta debugging reduction (chunked ddmin)
    if current_units.len() > 1 {
        let mut chunk_size = (current_units.len() / 2).max(1);
        while chunk_size >= 1 && current_units.len() > 1 {
            let mut reduced = false;
            let mut i = 0usize;
            while i < current_units.len() {
                if trials.len() + reserved_controls >= max_trials {
                    break;
                }
                let end = (i + chunk_size).min(current_units.len());
                let remaining: Vec<ChangeUnit> = current_units
                    .iter()
                    .enumerate()
                    .filter(|(idx, _)| *idx < i || *idx >= end)
                    .map(|(_, u)| u.clone())
                    .collect();
                if remaining.is_empty() {
                    i += chunk_size;
                    continue;
                }

                let Some((rec, was_cancelled)) = execute(
                    TrialPhase::Reduce,
                    &remaining,
                    true,
                    &mut trials,
                    &mut elapsed_ms,
                )?
                else {
                    let cur_paths = flatten_paths(&current_units);
                    let cancelled = cancel.load(Ordering::SeqCst);
                    let reason = if cancelled {
                        "Cancelled safely during reduction.".into()
                    } else {
                        format!(
                            "Trial or time budget exhausted ({}/{max_trials}) during reduction.",
                            trials.len()
                        )
                    };
                    return Ok(make_inconclusive(
                        req,
                        image_id,
                        runner.mode_name(),
                        cur_paths.clone(),
                        cur_paths,
                        discarded,
                        trials,
                        elapsed_ms,
                        time_limit_ms,
                        fmt_controls(
                            fail_matched,
                            fail_total,
                            pass_matched,
                            pass_total,
                            subset_matched,
                            subset_total,
                            empty_matched,
                            empty_total,
                        ),
                        limits,
                        reason,
                        cancelled,
                    ));
                };
                if was_cancelled {
                    let cur_paths = flatten_paths(&current_units);
                    return Ok(make_inconclusive(
                        req,
                        image_id,
                        runner.mode_name(),
                        cur_paths.clone(),
                        cur_paths,
                        discarded,
                        trials,
                        elapsed_ms,
                        time_limit_ms,
                        fmt_controls(
                            fail_matched,
                            fail_total,
                            pass_matched,
                            pass_total,
                            subset_matched,
                            subset_total,
                            empty_matched,
                            empty_total,
                        ),
                        limits,
                        "Cancelled safely during reduction.".into(),
                        true,
                    ));
                }

                if rec.outcome == TrialOutcome::Passed {
                    for u in &current_units[i..end] {
                        for p in &u.paths {
                            if !discarded.contains(p) {
                                discarded.push(p.clone());
                            }
                        }
                    }
                    current_units = remaining;
                    reduced = true;
                    break;
                } else if matches!(
                    rec.outcome,
                    TrialOutcome::DifferentFailure
                        | TrialOutcome::Timeout
                        | TrialOutcome::HarnessError
                ) {
                    saw_different_or_timeout = true;
                    if saw_unknown_note.is_none() {
                        saw_unknown_note = Some(rec.note.clone());
                    }
                }
                i += chunk_size;
            }

            if !reduced {
                if chunk_size == 1 {
                    break;
                }
                chunk_size = (chunk_size / 2).max(1);
            }
            if trials.len() + reserved_controls >= max_trials {
                break;
            }
        }
    }

    let current_paths = flatten_paths(&current_units);

    // Step 4: Final subset verification (repeats fresh runs, cache bypassed)
    for _ in 0..repeats {
        let Some((rec, was_cancelled)) = execute(
            TrialPhase::VerifySubset,
            &current_units,
            false,
            &mut trials,
            &mut elapsed_ms,
        )?
        else {
            let cancelled = cancel.load(Ordering::SeqCst);
            let reason = if cancelled {
                "Cancelled safely before subset verification completed.".into()
            } else {
                format!(
                    "Trial budget exhausted ({}/{max_trials}) before subset verification completed.",
                    trials.len()
                )
            };
            return Ok(make_inconclusive(
                req,
                image_id,
                runner.mode_name(),
                current_paths.clone(),
                current_paths,
                discarded,
                trials,
                elapsed_ms,
                time_limit_ms,
                fmt_controls(
                    fail_matched,
                    fail_total,
                    pass_matched,
                    pass_total,
                    subset_matched,
                    subset_total,
                    empty_matched,
                    empty_total,
                ),
                limits,
                reason,
                cancelled,
            ));
        };
        if was_cancelled {
            return Ok(make_inconclusive(
                req,
                image_id,
                runner.mode_name(),
                current_paths.clone(),
                current_paths,
                discarded,
                trials,
                elapsed_ms,
                time_limit_ms,
                fmt_controls(
                    fail_matched,
                    fail_total,
                    pass_matched,
                    pass_total,
                    subset_matched,
                    subset_total,
                    empty_matched,
                    empty_total,
                ),
                limits,
                "Cancelled safely before subset verification completed.".into(),
                true,
            ));
        }
        subset_total += 1;
        if rec.outcome == TrialOutcome::Passed {
            subset_matched += 1;
        }
    }

    // Step 5: Final empty control verification (repeats fresh runs, cache bypassed)
    for _ in 0..repeats {
        let Some((rec, was_cancelled)) = execute(
            TrialPhase::VerifyEmpty,
            &[],
            false,
            &mut trials,
            &mut elapsed_ms,
        )?
        else {
            let cancelled = cancel.load(Ordering::SeqCst);
            let reason = if cancelled {
                "Cancelled safely before empty controls completed.".into()
            } else {
                format!(
                    "Trial budget exhausted ({}/{max_trials}) before empty controls completed.",
                    trials.len()
                )
            };
            return Ok(make_inconclusive(
                req,
                image_id,
                runner.mode_name(),
                current_paths.clone(),
                current_paths,
                discarded,
                trials,
                elapsed_ms,
                time_limit_ms,
                fmt_controls(
                    fail_matched,
                    fail_total,
                    pass_matched,
                    pass_total,
                    subset_matched,
                    subset_total,
                    empty_matched,
                    empty_total,
                ),
                limits,
                reason,
                cancelled,
            ));
        };
        if was_cancelled {
            return Ok(make_inconclusive(
                req,
                image_id,
                runner.mode_name(),
                current_paths.clone(),
                current_paths,
                discarded,
                trials,
                elapsed_ms,
                time_limit_ms,
                fmt_controls(
                    fail_matched,
                    fail_total,
                    pass_matched,
                    pass_total,
                    subset_matched,
                    subset_total,
                    empty_matched,
                    empty_total,
                ),
                limits,
                "Cancelled safely before empty controls completed.".into(),
                true,
            ));
        }
        empty_total += 1;
        if rec.outcome == TrialOutcome::MatchedFailure {
            empty_matched += 1;
        }
    }

    if saw_different_or_timeout {
        if let Some(note) = saw_unknown_note {
            limits.push(note);
        }
        return Ok(make_inconclusive(
            req,
            image_id,
            runner.mode_name(),
            current_paths.clone(),
            current_paths,
            discarded,
            trials,
            elapsed_ms,
            time_limit_ms,
            fmt_controls(fail_matched, fail_total, pass_matched, pass_total, subset_matched, subset_total, empty_matched, empty_total),
            limits,
            "Cannot grant verified label: unrelated failure signature, timeout, or runner error interrupted isolation.".into(),
            false,
        ));
    }

    // Step 6: Optional 1-change minimality proof when budget allows
    let mut one_change_minimal = false;
    if !current_units.is_empty() && trials.len() + current_units.len() <= max_trials {
        let mut all_restored_original = true;
        for idx in 0..current_units.len() {
            let without: Vec<ChangeUnit> = current_units
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != idx)
                .map(|(_, u)| u.clone())
                .collect();
            let Some((rec, was_cancelled)) = execute(
                TrialPhase::Minimality,
                &without,
                true,
                &mut trials,
                &mut elapsed_ms,
            )?
            else {
                all_restored_original = false;
                if cancel.load(Ordering::SeqCst) {
                    return Ok(make_inconclusive(
                        req,
                        image_id,
                        runner.mode_name(),
                        current_paths.clone(),
                        current_paths,
                        discarded,
                        trials,
                        elapsed_ms,
                        time_limit_ms,
                        fmt_controls(
                            fail_matched,
                            fail_total,
                            pass_matched,
                            pass_total,
                            subset_matched,
                            subset_total,
                            empty_matched,
                            empty_total,
                        ),
                        limits,
                        "Cancelled safely during minimality check.".into(),
                        true,
                    ));
                }
                break;
            };
            if was_cancelled {
                return Ok(make_inconclusive(
                    req,
                    image_id,
                    runner.mode_name(),
                    current_paths.clone(),
                    current_paths,
                    discarded,
                    trials,
                    elapsed_ms,
                    time_limit_ms,
                    fmt_controls(
                        fail_matched,
                        fail_total,
                        pass_matched,
                        pass_total,
                        subset_matched,
                        subset_total,
                        empty_matched,
                        empty_total,
                    ),
                    limits,
                    "Cancelled safely during minimality check.".into(),
                    true,
                ));
            }
            if rec.outcome != TrialOutcome::MatchedFailure {
                all_restored_original = false;
            }
        }
        one_change_minimal = all_restored_original;
    }

    let verified = fail_matched == repeats
        && pass_matched == repeats
        && subset_matched == repeats
        && empty_matched == repeats;

    if !verified {
        return Ok(make_inconclusive(
            req,
            image_id,
            runner.mode_name(),
            current_paths.clone(),
            current_paths,
            discarded,
            trials,
            elapsed_ms,
            time_limit_ms,
            fmt_controls(
                fail_matched,
                fail_total,
                pass_matched,
                pass_total,
                subset_matched,
                subset_total,
                empty_matched,
                empty_total,
            ),
            limits,
            "Verification repeat controls did not agree cleanly.".into(),
            false,
        ));
    }

    discarded.sort();
    let reason = if current_paths.len() == 1 {
        format!(
            "The {} change passed {} in {} fresh runs. The empty control failed {}/{} with {}.",
            current_paths[0], req.check_name, repeats, empty_matched, repeats, req.failure.marker
        )
    } else if one_change_minimal {
        format!(
            "The {}-file set ({}) passed {} in {} fresh runs. Removing any single unit restored {}.",
            current_paths.len(),
            current_paths.join(", "),
            req.check_name,
            repeats,
            req.failure.marker
        )
    } else {
        format!(
            "The {}-file set ({}) passed {} in {} fresh runs (one-change minimality not proven within budget).",
            current_paths.len(),
            current_paths.join(", "),
            req.check_name,
            repeats
        )
    };

    Ok(IsolationResult {
        incident_id: req.incident_id.clone(),
        check_name: req.check_name.clone(),
        from_checkpoint_id: req.from_checkpoint_id.clone(),
        to_checkpoint_id: req.to_checkpoint_id.clone(),
        image_id,
        runner_mode: runner.mode_name().to_string(),
        evidence: EvidenceLabel::VerifiedForCheck,
        failure: req.failure.clone(),
        candidate_files: current_paths.clone(),
        best_tested_set: current_paths,
        discarded_files: discarded,
        trials_used: trials.len(),
        trials_limit: max_trials,
        trials,
        elapsed_ms,
        time_limit_ms,
        controls: fmt_controls(
            fail_matched,
            fail_total,
            pass_matched,
            pass_total,
            subset_matched,
            subset_total,
            empty_matched,
            empty_total,
        ),
        one_change_minimal,
        limits,
        reason,
        cancelled: false,
    })
}

#[allow(clippy::too_many_arguments)]
fn make_inconclusive(
    req: &IsolationRequest,
    image_id: String,
    runner_mode: &str,
    candidate_files: Vec<String>,
    best_tested_set: Vec<String>,
    discarded_files: Vec<String>,
    trials: Vec<TrialRecord>,
    elapsed_ms: u64,
    time_limit_ms: u64,
    controls: ReportControls,
    limits: Vec<String>,
    reason: String,
    cancelled: bool,
) -> IsolationResult {
    IsolationResult {
        incident_id: req.incident_id.clone(),
        check_name: req.check_name.clone(),
        from_checkpoint_id: req.from_checkpoint_id.clone(),
        to_checkpoint_id: req.to_checkpoint_id.clone(),
        image_id,
        runner_mode: runner_mode.to_string(),
        evidence: EvidenceLabel::Inconclusive,
        failure: req.failure.clone(),
        candidate_files,
        best_tested_set,
        discarded_files,
        trials_used: trials.len(),
        trials_limit: req.max_trials,
        trials,
        elapsed_ms,
        time_limit_ms,
        controls,
        one_change_minimal: false,
        limits,
        reason,
        cancelled,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::CheckDefinition;
    use crate::replay::fake::{FakeProbeMode, FakeRunner};

    fn make_req(
        check_name: &str,
        marker: &str,
        fail: &[(&str, &str)],
        pass: &[(&str, &str)],
        max_trials: usize,
    ) -> IsolationRequest {
        let mut fail_files = BTreeMap::new();
        for (p, c) in fail {
            fail_files.insert((*p).to_string(), (c.as_bytes().to_vec(), "100644".into()));
        }
        let mut pass_files = BTreeMap::new();
        for (p, c) in pass {
            pass_files.insert((*p).to_string(), (c.as_bytes().to_vec(), "100644".into()));
        }
        IsolationRequest {
            incident_id: "i-test".into(),
            check_name: check_name.into(),
            check: CheckDefinition {
                argv: vec!["/fixture/probe".into(), check_name.into()],
                cwd: ".".into(),
                timeout_s: 15,
                runner_image: "aftermath-fixture:local".into(),
                expected_exit: 0,
                failure_marker: marker.into(),
                env_allowlist: vec![],
            },
            check_digest: "chk1".into(),
            from_checkpoint_id: "c04".into(),
            to_checkpoint_id: "c08".into(),
            from_cwd: ".".into(),
            to_cwd: ".".into(),
            from_completeness: "complete".into(),
            omitted_paths: vec![],
            fail_files,
            pass_files,
            linked_units: vec![],
            failure: FailureSignature {
                exit: 1,
                marker: marker.into(),
                summary: marker.into(),
            },
            max_trials,
            max_seconds: 60,
            repeats: 2,
            extra_sentinels: vec![],
        }
    }

    #[test]
    fn itinerary_simple_isolates_cache_file_and_bypasses_cache_for_controls() {
        let req = make_req(
            "itinerary",
            "CACHE_MISS",
            &[("src/cache.rs", "v1"), ("src/routes.rs", "r1")],
            &[("src/cache.rs", "v2"), ("src/routes.rs", "r2")],
            24,
        );
        let cancel = AtomicBool::new(false);
        let runner = FakeRunner::new(FakeProbeMode::CacheKey);
        let res = run_isolation(&req, &runner, &cancel, |_| {}).unwrap();

        assert_eq!(res.evidence, EvidenceLabel::VerifiedForCheck);
        assert_eq!(res.candidate_files, vec!["src/cache.rs"]);
        assert_eq!(res.discarded_files, vec!["src/routes.rs"]);
        assert!(res.one_change_minimal);
        assert_eq!(res.controls.failing, "2/2 matched");
        assert_eq!(res.controls.passing, "2/2 passed");
        assert_eq!(res.controls.subset, "2/2 passed");
        assert_eq!(res.controls.empty, "2/2 matched");
        for t in &res.trials {
            if matches!(
                t.phase,
                TrialPhase::ControlFail
                    | TrialPhase::ControlPass
                    | TrialPhase::VerifySubset
                    | TrialPhase::VerifyEmpty
            ) {
                assert!(!t.cached, "controls must bypass trial cache");
            }
        }
    }

    #[test]
    fn coupled_pair_keeps_both_files_as_one_change_minimal_pair() {
        let req = make_req(
            "token-handshake",
            "TOKEN_MISMATCH",
            &[
                ("src/token.rs", "v1"),
                ("src/validator.rs", "v1"),
                ("src/metrics.rs", "m1"),
            ],
            &[
                ("src/token.rs", "v2"),
                ("src/validator.rs", "v2"),
                ("src/metrics.rs", "m2"),
            ],
            24,
        );
        let cancel = AtomicBool::new(false);
        let res = run_isolation(
            &req,
            &FakeRunner::new(FakeProbeMode::CoupledPair),
            &cancel,
            |_| {},
        )
        .unwrap();
        assert_eq!(res.evidence, EvidenceLabel::VerifiedForCheck);
        assert_eq!(
            res.candidate_files,
            vec!["src/token.rs", "src/validator.rs"]
        );
        assert_eq!(res.discarded_files, vec!["src/metrics.rs"]);
        assert!(res.one_change_minimal);
    }

    #[test]
    fn unrelated_flaky_timeout_budget_and_cancel_never_verify() {
        let cancel = AtomicBool::new(false);

        let unrel = make_req(
            "itinerary",
            "CACHE_MISS",
            &[("src/cache.rs", "bad"), ("src/types.rs", "u32")],
            &[("src/cache.rs", "good"), ("src/types.rs", "u64")],
            24,
        );
        let r_unrel = run_isolation(
            &unrel,
            &FakeRunner::new(FakeProbeMode::UnrelatedCompile),
            &cancel,
            |_| {},
        )
        .unwrap();
        assert_eq!(r_unrel.evidence, EvidenceLabel::Inconclusive);
        assert!(r_unrel
            .trials
            .iter()
            .any(|t| t.outcome == TrialOutcome::DifferentFailure));

        let flaky = make_req(
            "lease-order",
            "LEASE_RACE",
            &[("src/lease.rs", "5")],
            &[("src/lease.rs", "50")],
            24,
        );
        let r_flaky = run_isolation(
            &flaky,
            &FakeRunner::new(FakeProbeMode::Flaky),
            &cancel,
            |_| {},
        )
        .unwrap();
        assert_eq!(r_flaky.evidence, EvidenceLabel::Inconclusive);
        assert!(!r_flaky.one_change_minimal);

        let to = make_req(
            "join-plan",
            "PLAN_TIMEOUT",
            &[("src/planner.rs", "10000")],
            &[("src/planner.rs", "512")],
            24,
        );
        let r_to = run_isolation(
            &to,
            &FakeRunner::new(FakeProbeMode::Timeout),
            &cancel,
            |_| {},
        )
        .unwrap();
        assert_eq!(r_to.evidence, EvidenceLabel::Inconclusive);

        let bud = make_req(
            "itinerary",
            "CACHE_MISS",
            &[("src/cache.rs", "v1"), ("src/routes.rs", "r1")],
            &[("src/cache.rs", "v2"), ("src/routes.rs", "r2")],
            3,
        );
        let r_bud = run_isolation(
            &bud,
            &FakeRunner::new(FakeProbeMode::CacheKey),
            &cancel,
            |_| {},
        )
        .unwrap();
        assert_eq!(r_bud.evidence, EvidenceLabel::Inconclusive);
        assert_eq!(r_bud.trials_used, 3);
        assert_eq!(r_bud.trials_limit, 3);

        let cancel_after = AtomicBool::new(false);
        let r_can = run_isolation(
            &bud,
            &FakeRunner::new(FakeProbeMode::CacheKey),
            &cancel_after,
            |t| {
                if t.id >= 2 {
                    cancel_after.store(true, Ordering::SeqCst);
                }
            },
        )
        .unwrap();
        assert_eq!(r_can.evidence, EvidenceLabel::Inconclusive);
        assert!(r_can.cancelled);
        assert_eq!(r_can.trials_used, 2);
    }

    #[test]
    fn linked_units_move_together_as_single_group() {
        let mut req = make_req(
            "token-handshake",
            "TOKEN_MISMATCH",
            &[
                ("src/token.rs", "v1"),
                ("src/validator.rs", "v1"),
                ("src/metrics.rs", "m1"),
            ],
            &[
                ("src/token.rs", "v2"),
                ("src/validator.rs", "v2"),
                ("src/metrics.rs", "m2"),
            ],
            24,
        );
        req.linked_units = vec![vec!["src/token.rs".into(), "src/validator.rs".into()]];
        let units = build_change_units(&req.fail_files, &req.pass_files, &req.linked_units);
        assert_eq!(units.len(), 2);
        let cancel = AtomicBool::new(false);
        let res = run_isolation(
            &req,
            &FakeRunner::new(FakeProbeMode::CoupledPair),
            &cancel,
            |_| {},
        )
        .unwrap();
        assert_eq!(res.evidence, EvidenceLabel::VerifiedForCheck);
        assert_eq!(
            res.candidate_files,
            vec!["src/token.rs", "src/validator.rs"]
        );
    }
}
