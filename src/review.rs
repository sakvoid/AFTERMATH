use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::rank::{compute_checkpoint_diff, FileDiffEntry};
use crate::store::RunRecord;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckOutcomeComparison {
    pub check_name: String,
    pub status: String, // "newly_failing" | "recovered" | "unchanged_pass" | "unchanged_fail" | "untested"
    pub earlier_verdict: Option<String>,
    pub latest_verdict: Option<String>,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionReview {
    pub session_id: String,
    pub from_checkpoint: Option<String>,
    pub to_checkpoint: Option<String>,
    pub authorship_note: String,
    pub changed_files: Vec<FileDiffEntry>,
    pub check_comparisons: Vec<CheckOutcomeComparison>,
}

/// Build per-session comparison of file changes and comparable check outcomes.
/// Explicitly avoids claiming authorship from session timing.
pub fn build_session_review(
    session_id: &str,
    from_checkpoint: Option<&str>,
    to_checkpoint: Option<&str>,
    from_files: &BTreeMap<String, String>,
    to_files: &BTreeMap<String, String>,
    runs: &[RunRecord],
    configured_checks: &[String],
) -> SessionReview {
    let changed_files = compute_checkpoint_diff(from_files, to_files);

    let mut check_names: BTreeSet<String> = configured_checks.iter().cloned().collect();
    for r in runs {
        check_names.insert(r.check_name.clone());
    }

    let mut check_comparisons = Vec::new();
    for name in check_names {
        let matching: Vec<&RunRecord> = runs.iter().filter(|r| r.check_name == name).collect();
        if matching.is_empty() {
            check_comparisons.push(CheckOutcomeComparison {
                check_name: name,
                status: "untested".to_string(),
                earlier_verdict: None,
                latest_verdict: None,
                note: "No recorded run in this session.".to_string(),
            });
            continue;
        }
        let first = matching.first().unwrap();
        let last = matching.last().unwrap();
        let (status, note) = if matching.len() == 1 {
            if first.verdict == "pass" {
                ("unchanged_pass", "Single passing run recorded.")
            } else {
                ("newly_failing", "Single failing or timed-out run recorded.")
            }
        } else if first.verdict != "pass" && last.verdict == "pass" {
            ("recovered", "Earlier failure followed by matching pass.")
        } else if first.verdict == "pass" && last.verdict != "pass" {
            ("newly_failing", "Earlier pass followed by failing run.")
        } else if last.verdict == "pass" {
            ("unchanged_pass", "Passed across comparable runs.")
        } else {
            ("unchanged_fail", "Remained failing across recorded runs.")
        };

        check_comparisons.push(CheckOutcomeComparison {
            check_name: name,
            status: status.to_string(),
            earlier_verdict: Some(first.verdict.clone()),
            latest_verdict: Some(last.verdict.clone()),
            note: note.to_string(),
        });
    }

    SessionReview {
        session_id: session_id.to_string(),
        from_checkpoint: from_checkpoint.map(|s| s.to_string()),
        to_checkpoint: to_checkpoint.map(|s| s.to_string()),
        authorship_note: "Changes are marked as observed during the session window; timing alone does not establish authorship.".to_string(),
        changed_files,
        check_comparisons,
    }
}
