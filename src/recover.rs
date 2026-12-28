use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::policy::{blake3_hex, sanitise_single_line, validate_relative_path};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecoveryPatchItem {
    pub path: String,
    pub status: String, // "clean" | "conflict" | "missing_live"
    pub base_digest: String,
    pub target_digest: String,
    pub live_digest: String,
    pub patch_text: String,
    pub conflict_reason: Option<String>,
}

/// Build a readable unified inverse patch preview restoring `target` (post-change) back to `base` (pre-change).
pub fn build_unified_inverse_patch(path: &str, base_content: &str, target_content: &str) -> String {
    let base_lines: Vec<&str> = base_content.lines().collect();
    let target_lines: Vec<&str> = target_content.lines().collect();

    let mut out = vec![
        format!("--- a/{path} (current)"),
        format!("+++ b/{path} (restored)"),
    ];

    let max_len = base_lines.len().max(target_lines.len());
    let mut hunk_start: Option<usize> = None;
    let mut hunk_lines = Vec::new();

    for i in 0..max_len {
        let t = target_lines.get(i).copied();
        let b = base_lines.get(i).copied();
        if t != b {
            if hunk_start.is_none() {
                hunk_start = Some(i + 1);
            }
            if let Some(tl) = t {
                hunk_lines.push(format!("-{tl}"));
            }
            if let Some(bl) = b {
                hunk_lines.push(format!("+{bl}"));
            }
        } else if hunk_start.is_some() && i + 1 < max_len {
            if let Some(ctx) = t {
                hunk_lines.push(format!(" {ctx}"));
            }
        }
    }

    if hunk_lines.is_empty() {
        out.push("@@ -0,0 +0,0 @@".to_string());
        out.push(" (no textual delta)".to_string());
    } else {
        let start = hunk_start.unwrap_or(1);
        out.push(format!(
            "@@ -{start},{} +{start},{} @@",
            target_lines.len(),
            base_lines.len()
        ));
        out.extend(hunk_lines);
    }

    out.join("\n")
}

/// Conflict-aware recovery preview between `base_files` (earlier) and `target_files` (later)
/// checked against `live_digests`. Refuses automatic replacement on drift or missing live files.
/// Destructive direct apply is intentionally omitted in v0.1.
pub fn build_recovery_preview(
    base_files: &BTreeMap<String, String>,
    target_files: &BTreeMap<String, String>,
    live_digests: &BTreeMap<String, Option<String>>,
) -> Vec<RecoveryPatchItem> {
    let mut all_paths = BTreeSet::new();
    for k in base_files.keys() {
        all_paths.insert(k.as_str());
    }
    for k in target_files.keys() {
        all_paths.insert(k.as_str());
    }

    let mut items = Vec::new();
    for path in all_paths {
        let base = base_files.get(path);
        let target = target_files.get(path);
        let base_digest = base
            .map(|s| blake3_hex(s.as_bytes()))
            .unwrap_or_else(|| "absent".to_string());
        let target_digest = target
            .map(|s| blake3_hex(s.as_bytes()))
            .unwrap_or_else(|| "absent".to_string());
        if base_digest == target_digest {
            continue;
        }

        let patch_text = build_unified_inverse_patch(
            &sanitise_single_line(path),
            base.map(String::as_str).unwrap_or(""),
            target.map(String::as_str).unwrap_or(""),
        );

        let live_opt = live_digests
            .get(path)
            .cloned()
            .unwrap_or_else(|| Some(target_digest.clone()));

        match live_opt {
            None => items.push(RecoveryPatchItem {
                path: path.to_string(),
                status: "missing_live".to_string(),
                base_digest,
                target_digest,
                live_digest: "missing".to_string(),
                patch_text,
                conflict_reason: Some(
                    "Live file is missing from working tree; automatic replacement refused."
                        .to_string(),
                ),
            }),
            Some(live) if live != target_digest => items.push(RecoveryPatchItem {
                path: path.to_string(),
                status: "conflict".to_string(),
                base_digest,
                target_digest: target_digest.clone(),
                live_digest: live.clone(),
                patch_text,
                conflict_reason: Some(format!(
                    "Three-way conflict: live digest {} differs from recorded checkpoint {}. Automatic replacement refused.",
                    &live[..live.len().min(12)],
                    &target_digest[..target_digest.len().min(12)]
                )),
            }),
            Some(live) => items.push(RecoveryPatchItem {
                path: path.to_string(),
                status: "clean".to_string(),
                base_digest,
                target_digest,
                live_digest: live,
                patch_text,
                conflict_reason: None,
            }),
        }
    }

    items
}

/// Export reviewed inverse patch text to a NEW destination file only (refuses overwrite).
pub fn export_recovery_patch(items: &[RecoveryPatchItem], destination: &Path) -> AppResult<()> {
    if destination.exists() {
        return Err(AppError::invalid(format!(
            "Refusing to overwrite existing file {}",
            destination.display()
        )));
    }
    if let Some(p) = destination.parent() {
        if !p.as_os_str().is_empty() {
            fs::create_dir_all(p)?;
        }
    }
    let mut combined = String::new();
    for item in items {
        let _ = validate_relative_path(&item.path)?;
        combined.push_str(&format!("# status: {}\n", item.status));
        if let Some(reason) = &item.conflict_reason {
            combined.push_str(&format!("# conflict: {reason}\n"));
        }
        combined.push_str(&item.patch_text);
        combined.push_str("\n\n");
    }

    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(destination)?;
    file.write_all(combined.as_bytes())?;
    file.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn detects_drift_and_refuses_overwrite_on_export() {
        let mut base = BTreeMap::new();
        base.insert("src/cache.rs".into(), "v1".into());
        let mut target = BTreeMap::new();
        target.insert("src/cache.rs".into(), "v2".into());

        let mut clean_live = BTreeMap::new();
        clean_live.insert("src/cache.rs".into(), Some(blake3_hex(b"v2")));
        let clean = build_recovery_preview(&base, &target, &clean_live);
        assert_eq!(clean[0].status, "clean");

        let mut drifted_live = BTreeMap::new();
        drifted_live.insert("src/cache.rs".into(), Some(blake3_hex(b"v3-local")));
        let conflict = build_recovery_preview(&base, &target, &drifted_live);
        assert_eq!(conflict[0].status, "conflict");
        assert!(conflict[0]
            .conflict_reason
            .as_ref()
            .unwrap()
            .contains("Three-way conflict"));

        let mut missing_live = BTreeMap::new();
        missing_live.insert("src/cache.rs".into(), None);
        let missing = build_recovery_preview(&base, &target, &missing_live);
        assert_eq!(missing[0].status, "missing_live");

        let tmp = tempdir().unwrap();
        let dest = tmp.path().join("inverse.patch");
        export_recovery_patch(&clean, &dest).unwrap();
        assert!(export_recovery_patch(&clean, &dest).is_err());
    }
}
