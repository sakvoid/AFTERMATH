use serde::{Deserialize, Serialize};

use crate::incident::FailureSignature;
use crate::policy::{sanitise_single_line, sanitise_text};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportFailure {
    pub exit: i32,
    pub marker: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportTrials {
    pub used: usize,
    pub limit: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportControls {
    pub failing: String,
    pub passing: String,
    pub subset: String,
    pub empty: String,
}

/// Versioned incident JSON schema matching AFTERMATH.md §4 Example incident report.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IncidentReportV1 {
    pub schema: u32,
    pub incident: String,
    pub check: String,
    pub from: String,
    pub to: String,
    pub evidence: String,
    pub failure: ReportFailure,
    pub candidate_files: Vec<String>,
    pub trials: ReportTrials,
    pub controls: ReportControls,
    pub limits: Vec<String>,
}

#[allow(clippy::too_many_arguments)]
pub fn build_incident_report_v1(
    incident_id: &str,
    check_name: &str,
    from_checkpoint: &str,
    to_checkpoint: &str,
    evidence: &str,
    failure: &FailureSignature,
    candidate_files: &[String],
    trials_used: usize,
    trials_limit: usize,
    controls: ReportControls,
    limits: &[String],
    extra_sentinels: &[String],
) -> IncidentReportV1 {
    let clean_marker = sanitise_text(&failure.marker, extra_sentinels).text;
    let clean_files = candidate_files
        .iter()
        .map(|f| sanitise_text(&sanitise_single_line(f), extra_sentinels).text)
        .collect();
    let clean_limits = limits
        .iter()
        .map(|l| sanitise_text(l, extra_sentinels).text)
        .collect();

    IncidentReportV1 {
        schema: 1,
        incident: sanitise_text(incident_id, extra_sentinels).text,
        check: sanitise_text(check_name, extra_sentinels).text,
        from: sanitise_text(from_checkpoint, extra_sentinels).text,
        to: sanitise_text(to_checkpoint, extra_sentinels).text,
        evidence: evidence.to_string(),
        failure: ReportFailure {
            exit: failure.exit,
            marker: clean_marker,
        },
        candidate_files: clean_files,
        trials: ReportTrials {
            used: trials_used,
            limit: trials_limit,
        },
        controls,
        limits: clean_limits,
    }
}

/// Sanitised Markdown export omitting source content by default (per §3 & §4).
pub fn build_export_markdown(
    project_alias: &str,
    check_argv: &[String],
    report: &IncidentReportV1,
    summary_reason: &str,
    include_procedure: bool,
    extra_sentinels: &[String],
) -> String {
    let candidates = if report.candidate_files.is_empty() {
        "(none)".to_string()
    } else {
        report.candidate_files.join(", ")
    };

    let mut lines = vec![
        format!("# AFTERMATH Incident Report — {}", report.incident),
        String::new(),
        format!("- Project: `{}`", sanitise_single_line(project_alias)),
        format!("- Check: `{}` (`{}`)", report.check, check_argv.join(" ")),
        format!("- Pair: `{}` (fail) -> `{}` (pass)", report.from, report.to),
        format!("- Evidence: **{}**", report.evidence),
        format!(
            "- Failure signature: exit `{}` · `{}`",
            report.failure.exit, report.failure.marker
        ),
        format!("- Candidate files: {candidates}"),
        String::new(),
        "## Summary".to_string(),
        String::new(),
        sanitise_text(summary_reason, extra_sentinels).text,
        String::new(),
        "## Controls".to_string(),
        String::new(),
        format!("- Failing replay: {}", report.controls.failing),
        format!("- Passing replay: {}", report.controls.passing),
        format!("- Subset replay: {}", report.controls.subset),
        format!("- Empty control: {}", report.controls.empty),
        format!(
            "- Trials used: {} / {}",
            report.trials.used, report.trials.limit
        ),
        String::new(),
        "## Known limits".to_string(),
        String::new(),
    ];

    for lim in &report.limits {
        lines.push(format!("- {}", sanitise_text(lim, extra_sentinels).text));
    }

    if include_procedure {
        lines.push(String::new());
        lines.push("## Reproduction procedure".to_string());
        lines.push(String::new());
        lines.push("```sh".to_string());
        lines.push(format!("aftermath investigate {}", report.incident));
        lines.push(format!(
            "aftermath isolate {} --budget {}",
            report.incident, report.trials.limit
        ));
        lines.push(format!("aftermath verify {}", report.incident));
        lines.push("```".to_string());
        lines.push(String::new());
        lines.push("_Source contents are omitted by default from teammate exports._".to_string());
    }

    sanitise_text(&lines.join("\n"), extra_sentinels).text
}

/// Serialize any JSON value with ANSI/OSC/CSI stripping guaranteed on the final string output.
pub fn to_clean_json<T: Serialize>(val: &T) -> Result<String, serde_json::Error> {
    let raw = serde_json::to_string_pretty(val)?;
    Ok(crate::policy::strip_terminal_controls(&raw))
}
