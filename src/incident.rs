use serde::{Deserialize, Serialize};

use crate::store::{CheckpointRecord, RunRecord};

/// Spec §4 evidence vocabulary. Never invent alternative labels or numeric confidence scores.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceLabel {
    Observed,
    Candidate,
    Reproduced,
    VerifiedForCheck,
    Inconclusive,
}

impl EvidenceLabel {
    pub fn as_str(self) -> &'static str {
        match self {
            EvidenceLabel::Observed => "observed",
            EvidenceLabel::Candidate => "candidate",
            EvidenceLabel::Reproduced => "reproduced",
            EvidenceLabel::VerifiedForCheck => "verified_for_check",
            EvidenceLabel::Inconclusive => "inconclusive",
        }
    }

    pub fn display_label(self) -> &'static str {
        match self {
            EvidenceLabel::Observed => "Observed",
            EvidenceLabel::Candidate => "Candidate",
            EvidenceLabel::Reproduced => "Reproduced",
            EvidenceLabel::VerifiedForCheck => "Verified for this check",
            EvidenceLabel::Inconclusive => "Inconclusive",
        }
    }

    pub fn parse_lossy(s: &str) -> Self {
        match s {
            "observed" => EvidenceLabel::Observed,
            "candidate" => EvidenceLabel::Candidate,
            "reproduced" => EvidenceLabel::Reproduced,
            "verified_for_check" => EvidenceLabel::VerifiedForCheck,
            _ => EvidenceLabel::Inconclusive,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FailureSignature {
    pub exit: i32,
    pub marker: String,
    pub summary: String,
}

impl FailureSignature {
    pub fn from_run(run: &RunRecord) -> Self {
        let marker = run
            .signature
            .clone()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "UNKNOWN".to_string());
        Self {
            exit: run.exit_code,
            marker,
            summary: run.summary.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairedIncident {
    pub check_name: String,
    pub fail_run: RunRecord,
    pub pass_run: Option<RunRecord>,
    pub earlier_pass_run: Option<RunRecord>,
    pub failure_signature: FailureSignature,
    pub confounders: Vec<String>,
    pub missing_evidence: Vec<String>,
}

/// Pair the latest failing run with the next matching passing run (same check definition)
/// and record the most recent earlier pass separately. Never invents a recovery when open.
pub fn pair_incident(
    runs: &[RunRecord],
    fail_cp: Option<&CheckpointRecord>,
    pass_cp: Option<&CheckpointRecord>,
    check_filter: Option<&str>,
) -> Option<PairedIncident> {
    let filtered: Vec<&RunRecord> = runs
        .iter()
        .filter(|r| check_filter.is_none_or(|c| r.check_name == c))
        .collect();

    // Find the most recent failing/timeout run that has a subsequent pass, or else the latest failing run.
    let mut chosen_fail: Option<(usize, &RunRecord)> = None;
    let mut chosen_pass: Option<&RunRecord> = None;

    for (idx, run) in filtered.iter().enumerate() {
        if run.verdict == "fail" || run.verdict == "timeout" {
            let next_pass = filtered[idx + 1..]
                .iter()
                .copied()
                .find(|r| r.verdict == "pass" && r.check_name == run.check_name);
            if next_pass.is_some() {
                chosen_fail = Some((idx, *run));
                chosen_pass = next_pass;
            } else if chosen_fail.is_none() {
                chosen_fail = Some((idx, *run));
            }
        }
    }

    let (fail_idx, fail_run) = chosen_fail?;
    let earlier_pass_run = filtered[..fail_idx]
        .iter()
        .rev()
        .copied()
        .find(|r| r.verdict == "pass" && r.check_name == fail_run.check_name)
        .cloned();

    let mut confounders = Vec::new();
    let mut missing_evidence = Vec::new();

    if let Some(p) = chosen_pass {
        if p.check_digest != fail_run.check_digest {
            confounders.push(format!(
                "Check definition changed between runs ({} vs {}).",
                fail_run.check_digest, p.check_digest
            ));
        }
        if p.image_id != fail_run.image_id {
            confounders.push(format!(
                "Runner image ID changed between runs ({} vs {}).",
                fail_run.image_id, p.image_id
            ));
        }
    } else {
        missing_evidence.push(format!(
            "No matching passing run recorded after {} for check `{}` (open incident).",
            fail_run.id, fail_run.check_name
        ));
    }

    if let (Some(fc), Some(pc)) = (fail_cp, pass_cp) {
        if fc.runtime.cwd != pc.runtime.cwd {
            confounders.push(format!(
                "Working directory mismatch: before `{}` vs after `{}`.",
                fc.runtime.cwd, pc.runtime.cwd
            ));
        }
        if fc.completeness == "incomplete" || pc.completeness == "incomplete" {
            missing_evidence.push(
                "One or both checkpoints have incomplete coverage due to policy exclusions or budget caps."
                    .to_string(),
            );
        }
    }

    Some(PairedIncident {
        check_name: fail_run.check_name.clone(),
        failure_signature: FailureSignature::from_run(fail_run),
        fail_run: fail_run.clone(),
        pass_run: chosen_pass.cloned(),
        earlier_pass_run,
        confounders,
        missing_evidence,
    })
}
