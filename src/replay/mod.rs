pub mod docker;
pub mod fake;

use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;

use serde::{Deserialize, Serialize};

use crate::config::CheckDefinition;
use crate::error::AppResult;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrialOutcome {
    Passed,
    MatchedFailure,
    DifferentFailure,
    Timeout,
    HarnessError,
    SkippedBudget,
}

impl TrialOutcome {
    pub fn as_str(&self) -> &'static str {
        match self {
            TrialOutcome::Passed => "passed",
            TrialOutcome::MatchedFailure => "matched_failure",
            TrialOutcome::DifferentFailure => "different_failure",
            TrialOutcome::Timeout => "timeout",
            TrialOutcome::HarnessError => "harness_error",
            TrialOutcome::SkippedBudget => "skipped_budget",
        }
    }
}

#[derive(Debug, Clone)]
pub struct TrialInput {
    pub incident_id: String,
    pub trial_seq: usize,
    pub check_name: String,
    pub check: CheckDefinition,
    pub expected_failure_exit: i32,
    pub expected_failure_marker: String,
    pub image_id: String,
    /// Complete snapshot file contents `(path -> (bytes, mode))` to place in fresh runner.
    pub files: BTreeMap<String, (Vec<u8>, String)>,
    /// Applied relative unit paths (used by FakeRunner and logging).
    pub applied_paths: Vec<String>,
    pub extra_sentinels: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct TrialExecution {
    pub outcome: TrialOutcome,
    pub exit_code: Option<i32>,
    pub marker: Option<String>,
    pub duration_ms: u64,
    pub container_id: Option<String>,
    pub note: String,
    pub cancelled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ReplayCapability {
    Available {
        runner_kind: String,
        image: String,
        image_id: String,
    },
    Unavailable {
        reason: String,
    },
}

/// Abstract clean-room replay runner implemented by both FakeRunner and DockerRunner.
pub trait ReplayRunner: Send + Sync {
    fn mode_name(&self) -> &'static str;

    /// Resolve an immutable image identifier (e.g. `sha256:...`) once per isolation run.
    fn resolve_image(&self, image_ref: &str) -> AppResult<String>;

    /// Execute one check against a fresh disposable environment populated only with `input.files`.
    fn run_trial(&self, input: &TrialInput, cancel: &AtomicBool) -> AppResult<TrialExecution>;

    /// Best-effort cleanup of any owned container ID left behind by a crash.
    fn cleanup_owned(&self, _container_id: &str) {}
}

/// Classify raw check process output + exit code against expected pass / original failure signature.
pub fn classify_output(
    exit_code: i32,
    expected_exit: i32,
    expected_failure_exit: i32,
    expected_failure_marker: &str,
    combined_output: &str,
    extra_sentinels: &[String],
) -> (TrialOutcome, Option<String>, String) {
    let clean = crate::policy::sanitise_text(combined_output, extra_sentinels).text;
    if exit_code == expected_exit
        && (expected_failure_marker.is_empty() || !clean.contains(expected_failure_marker))
    {
        return (
            TrialOutcome::Passed,
            None,
            format!("Check exited {exit_code} cleanly."),
        );
    }
    if exit_code == expected_failure_exit
        && (!expected_failure_marker.is_empty() && clean.contains(expected_failure_marker))
    {
        return (
            TrialOutcome::MatchedFailure,
            Some(expected_failure_marker.to_string()),
            format!(
                "Matched original failure signature ({expected_failure_marker}, exit {exit_code})."
            ),
        );
    }
    let detected_marker = extract_marker(&clean).unwrap_or_else(|| format!("EXIT_{exit_code}"));
    (
        TrialOutcome::DifferentFailure,
        Some(detected_marker.clone()),
        format!("Different failure signature ({detected_marker}, exit {exit_code}). Treated as unknown, not necessity."),
    )
}

pub fn extract_marker(sanitised_output: &str) -> Option<String> {
    for token in sanitised_output.split(|c: char| !c.is_ascii_alphanumeric() && c != '_') {
        if token.len() >= 4
            && token.contains('_')
            && token
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        {
            return Some(token.to_string());
        }
    }
    None
}
