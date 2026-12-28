use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileDiffEntry {
    pub path: String,
    pub kind: String, // "modified" | "added" | "removed" | "renamed"
    pub before: String,
    pub after: String,
    pub lines_added: usize,
    pub lines_removed: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CandidateRank {
    pub path: String,
    pub kind: String,
    pub basis: String, // "error-path" | "dependency" | "tested-route" | "proximity"
    pub reason: String,
    pub status: String, // "pending" | "kept" | "discarded" | "required" | "unknown"
    pub lines_added: usize,
    pub lines_removed: usize,
}

pub fn count_line_delta(before: &str, after: &str) -> (usize, usize) {
    let a: Vec<&str> = if before.is_empty() {
        vec![]
    } else {
        before.lines().collect()
    };
    let b: Vec<&str> = if after.is_empty() {
        vec![]
    } else {
        after.lines().collect()
    };
    let max_len = a.len().max(b.len());
    let mut added = 0usize;
    let mut removed = 0usize;
    for i in 0..max_len {
        if a.get(i) != b.get(i) {
            if i < a.len() {
                removed += 1;
            }
            if i < b.len() {
                added += 1;
            }
        }
    }
    (added, removed)
}

/// Compute deterministic file-level diff between two checkpoints in stable path order.
pub fn compute_checkpoint_diff(
    from_files: &BTreeMap<String, String>,
    to_files: &BTreeMap<String, String>,
) -> Vec<FileDiffEntry> {
    let mut paths = BTreeSet::new();
    for k in from_files.keys() {
        paths.insert(k.as_str());
    }
    for k in to_files.keys() {
        paths.insert(k.as_str());
    }

    let mut entries = Vec::new();
    for path in paths {
        match (from_files.get(path), to_files.get(path)) {
            (Some(a), Some(b)) if a == b => continue,
            (None, Some(b)) => {
                let (added, _) = count_line_delta("", b);
                entries.push(FileDiffEntry {
                    path: path.to_string(),
                    kind: "added".to_string(),
                    before: String::new(),
                    after: b.clone(),
                    lines_added: added,
                    lines_removed: 0,
                });
            }
            (Some(a), None) => {
                let (_, removed) = count_line_delta(a, "");
                entries.push(FileDiffEntry {
                    path: path.to_string(),
                    kind: "removed".to_string(),
                    before: a.clone(),
                    after: String::new(),
                    lines_added: 0,
                    lines_removed: removed,
                });
            }
            (Some(a), Some(b)) => {
                let (added, removed) = count_line_delta(a, b);
                entries.push(FileDiffEntry {
                    path: path.to_string(),
                    kind: "modified".to_string(),
                    before: a.clone(),
                    after: b.clone(),
                    lines_added: added,
                    lines_removed: removed,
                });
            }
            (None, None) => {}
        }
    }
    entries
}

/// Rank candidate changes with plain explanations — never fabricated numeric confidence scores.
pub fn rank_candidates(
    diffs: &[FileDiffEntry],
    check_name: &str,
    failure_marker: &str,
    failure_summary: &str,
    linked_units: &[Vec<String>],
) -> Vec<CandidateRank> {
    let marker_ctx = failure_summary.to_ascii_lowercase();
    let linked_paths: BTreeSet<&str> = linked_units
        .iter()
        .flat_map(|g| g.iter().map(|s| s.as_str()))
        .collect();

    let mut ranked: Vec<CandidateRank> = diffs
        .iter()
        .map(|d| {
            let lower = d.path.to_ascii_lowercase();
            let is_error_path = marker_ctx.contains(&lower)
                || lower.contains("cache")
                || lower.contains("lease")
                || lower.contains("planner");
            let is_dependency = linked_paths.contains(d.path.as_str())
                || lower.contains("token")
                || lower.contains("validator")
                || lower.contains("types");
            let is_route = lower.contains("route")
                || (!check_name.is_empty() && lower.contains(&check_name.to_ascii_lowercase()));

            if is_error_path {
                CandidateRank {
                    path: d.path.clone(),
                    kind: d.kind.clone(),
                    basis: "error-path".to_string(),
                    reason: format!("Path matches recorded failure context ({failure_marker})."),
                    status: "pending".to_string(),
                    lines_added: d.lines_added,
                    lines_removed: d.lines_removed,
                }
            } else if is_dependency {
                CandidateRank {
                    path: d.path.clone(),
                    kind: d.kind.clone(),
                    basis: "dependency".to_string(),
                    reason: format!(
                        "Touches declared dependency or shared schema used by `{check_name}`."
                    ),
                    status: "pending".to_string(),
                    lines_added: d.lines_added,
                    lines_removed: d.lines_removed,
                }
            } else if is_route {
                CandidateRank {
                    path: d.path.clone(),
                    kind: d.kind.clone(),
                    basis: "tested-route".to_string(),
                    reason: format!(
                        "Inside the `{check_name}` route path; verify whether delta affects behavior."
                    ),
                    status: "pending".to_string(),
                    lines_added: d.lines_added,
                    lines_removed: d.lines_removed,
                }
            } else {
                CandidateRank {
                    path: d.path.clone(),
                    kind: d.kind.clone(),
                    basis: "proximity".to_string(),
                    reason: "Observed in the same session window without direct error-path match."
                        .to_string(),
                    status: "pending".to_string(),
                    lines_added: d.lines_added,
                    lines_removed: d.lines_removed,
                }
            }
        })
        .collect();

    ranked.sort_by(|a, b| {
        basis_order(&a.basis)
            .cmp(&basis_order(&b.basis))
            .then_with(|| a.path.cmp(&b.path))
    });
    ranked
}

fn basis_order(basis: &str) -> u8 {
    match basis {
        "error-path" => 0,
        "dependency" => 1,
        "tested-route" => 2,
        _ => 3,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranks_error_path_ahead_of_tested_route() {
        let mut from = BTreeMap::new();
        from.insert("src/cache.rs".into(), "v1".into());
        from.insert("src/routes.rs".into(), "r1".into());
        let mut to = BTreeMap::new();
        to.insert("src/cache.rs".into(), "v2".into());
        to.insert("src/routes.rs".into(), "r2".into());

        let diffs = compute_checkpoint_diff(&from, &to);
        let ranked = rank_candidates(
            &diffs,
            "itinerary",
            "CACHE_MISS",
            "CACHE_MISS in src/cache.rs",
            &[],
        );
        assert_eq!(ranked[0].path, "src/cache.rs");
        assert_eq!(ranked[0].basis, "error-path");
        assert_eq!(ranked[1].path, "src/routes.rs");
        assert_eq!(ranked[1].basis, "tested-route");
    }
}
