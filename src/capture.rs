use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::blobs::BlobStore;
use crate::config::ProjectConfig;
use crate::error::{AppError, AppResult};
use crate::policy::{
    blake3_hex, compile_globset, evaluate_capture_policy, is_sensitive_path, short_digest,
    validate_relative_path, CapturePolicyInput,
};
use crate::store::{CheckpointRecord, EntryRecord, OmittedPath, RuntimeFacts};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScopePreview {
    pub root_path: String,
    pub root_id: String,
    pub project_alias: String,
    pub included_paths: Vec<String>,
    pub omitted_paths: Vec<OmittedPath>,
    pub total_candidate_bytes: u64,
    pub max_file_kib: u64,
    pub max_session_mib: u64,
    pub retention_days: u64,
    pub capture_mode: String,
}

#[derive(Debug, Clone)]
pub struct CaptureResult {
    pub checkpoint: CheckpointRecord,
    pub entries: Vec<EntryRecord>,
}

/// Detect the enclosing Git repository root using `git rev-parse --show-toplevel`.
pub fn detect_git_root(start_dir: &Path) -> AppResult<PathBuf> {
    let output = Command::new("git")
        .arg("-C")
        .arg(start_dir)
        .args(["rev-parse", "--show-toplevel"])
        .output()
        .map_err(|e| AppError::runner(format!("Git CLI unavailable: {e}")))?;

    if !output.status.success() {
        return Err(AppError::invalid(format!(
            "Not inside a Git repository: {}",
            start_dir.display()
        ))
        .with_hint("Run inside a Git work tree or initialize a fixture with `aftermath init --fixture <dir>`."));
    }

    let raw = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let path = PathBuf::from(raw);
    fs::canonicalize(&path).or(Ok(path))
}

/// Compute a stable opaque repository root identifier without embedding sensitive paths.
pub fn compute_root_id(repo_root: &Path) -> String {
    let canon = fs::canonicalize(repo_root).unwrap_or_else(|_| repo_root.to_path_buf());
    let text = canon.to_string_lossy().replace('\\', "/");
    short_digest(text.as_bytes())
}

pub fn git_status_porcelain(repo_root: &Path) -> AppResult<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo_root)
        .args(["status", "--porcelain=v1", "-z"])
        .output()
        .map_err(|e| AppError::runner(format!("Git status failed: {e}")))?;
    if !output.status.success() {
        return Err(AppError::runner(format!(
            "git status exited with {}",
            output.status
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// List Git-tracked file paths (NUL-separated for safety with spaces/special characters).
pub fn list_tracked_files(repo_root: &Path) -> AppResult<Vec<String>> {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo_root)
        .args(["ls-files", "-z"])
        .output()
        .map_err(|e| AppError::runner(format!("git ls-files failed: {e}")))?;
    if !output.status.success() {
        return Err(AppError::runner(format!(
            "git ls-files exited with {}",
            output.status
        )));
    }
    let mut files = Vec::new();
    for chunk in output.stdout.split(|b| *b == 0) {
        if chunk.is_empty() {
            continue;
        }
        let s = String::from_utf8_lossy(chunk).replace('\\', "/");
        files.push(s);
    }
    files.sort();
    files.dedup();
    Ok(files)
}

/// List ignored paths reported by Git so we refuse ignored files even if somehow matched.
pub fn list_ignored_files(repo_root: &Path) -> HashSet<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo_root)
        .args([
            "ls-files",
            "--others",
            "--ignored",
            "--exclude-standard",
            "-z",
        ])
        .output();
    let mut set = HashSet::new();
    if let Ok(out) = output {
        if out.status.success() {
            for chunk in out.stdout.split(|b| *b == 0) {
                if !chunk.is_empty() {
                    set.insert(String::from_utf8_lossy(chunk).replace('\\', "/"));
                }
            }
        }
    }
    set
}

/// Detect renames in current Git status (`R ` entries) as linked pairs `(old_path, new_path)`.
pub fn detect_git_renames(repo_root: &Path) -> Vec<(String, String)> {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo_root)
        .args(["diff", "--name-status", "-M", "-z", "HEAD"])
        .output();
    let mut pairs = Vec::new();
    if let Ok(out) = output {
        if out.status.success() {
            let parts: Vec<&[u8]> = out
                .stdout
                .split(|b| *b == 0)
                .filter(|p| !p.is_empty())
                .collect();
            let mut i = 0;
            while i < parts.len() {
                let status = String::from_utf8_lossy(parts[i]);
                if status.starts_with('R') && i + 2 < parts.len() {
                    let old_p = String::from_utf8_lossy(parts[i + 1]).replace('\\', "/");
                    let new_p = String::from_utf8_lossy(parts[i + 2]).replace('\\', "/");
                    pairs.push((old_p, new_p));
                    i += 3;
                } else if (status.starts_with('C')) && i + 2 < parts.len() {
                    i += 3;
                } else {
                    i += 2;
                }
            }
        }
    }
    pairs
}

/// Preview exactly which tracked files will be included and excluded before consent.
pub fn preview_scope(
    repo_root: &Path,
    cfg: &ProjectConfig,
    extra_sentinels: &[String],
) -> AppResult<ScopePreview> {
    let include_set = compile_globset(&cfg.include)?;
    let exclude_set = compile_globset(&cfg.exclude)?;
    let tracked = list_tracked_files(repo_root)?;
    let max_file_bytes = cfg.max_file_kib.saturating_mul(1024);
    let max_session_bytes = cfg.max_session_mib.saturating_mul(1024 * 1024);

    let mut included_paths = Vec::new();
    let mut omitted_paths = Vec::new();
    let mut remaining = max_session_bytes;
    let mut total_bytes = 0u64;

    for rel in tracked {
        let normalised = match validate_relative_path(&rel) {
            Ok(p) => p,
            Err(e) => {
                omitted_paths.push(OmittedPath {
                    path: rel,
                    reason: e.message,
                });
                continue;
            }
        };

        if is_sensitive_path(&normalised) {
            omitted_paths.push(OmittedPath {
                path: normalised,
                reason: "Sensitive or generated path excluded by policy".to_string(),
            });
            continue;
        }
        if exclude_set.is_match(&normalised) {
            omitted_paths.push(OmittedPath {
                path: normalised,
                reason: "Matches configured exclude pattern".to_string(),
            });
            continue;
        }
        if !include_set.is_match(&normalised) {
            continue;
        }

        let full = repo_root.join(&normalised);
        let meta = match fs::symlink_metadata(&full) {
            Ok(m) => m,
            Err(_) => {
                omitted_paths.push(OmittedPath {
                    path: normalised,
                    reason: "Missing from working tree".to_string(),
                });
                continue;
            }
        };
        let is_symlink = meta.file_type().is_symlink();
        let is_special = !meta.file_type().is_file() && !is_symlink;
        if is_symlink || is_special {
            omitted_paths.push(OmittedPath {
                path: normalised,
                reason: if is_symlink {
                    "Symlink refused".to_string()
                } else {
                    "Device or special file refused".to_string()
                },
            });
            continue;
        }

        let bytes = match fs::read(&full) {
            Ok(b) => b,
            Err(e) => {
                omitted_paths.push(OmittedPath {
                    path: normalised,
                    reason: format!("Unreadable: {e}"),
                });
                continue;
            }
        };

        let eval = evaluate_capture_policy(CapturePolicyInput {
            path: &normalised,
            bytes: &bytes,
            is_symlink: false,
            is_special_file: false,
            max_file_bytes,
            remaining_session_bytes: remaining,
            extra_sentinels,
            include_set: Some(&include_set),
            exclude_set: Some(&exclude_set),
        });
        if eval.allowed {
            let len = bytes.len() as u64;
            remaining = remaining.saturating_sub(len);
            total_bytes = total_bytes.saturating_add(len);
            included_paths.push(normalised);
        } else {
            omitted_paths.push(OmittedPath {
                path: normalised,
                reason: eval
                    .reason
                    .unwrap_or_else(|| "Excluded by policy".to_string()),
            });
        }
    }

    let project_alias = cfg
        .project
        .clone()
        .or_else(|| {
            repo_root
                .file_name()
                .and_then(|n| n.to_str())
                .map(|s| s.to_string())
        })
        .unwrap_or_else(|| "project".to_string());

    Ok(ScopePreview {
        root_path: repo_root.to_string_lossy().into_owned(),
        root_id: compute_root_id(repo_root),
        project_alias,
        included_paths,
        omitted_paths,
        total_candidate_bytes: total_bytes,
        max_file_kib: cfg.max_file_kib,
        max_session_mib: cfg.max_session_mib,
        retention_days: cfg.retention_days,
        capture_mode: "explicit-checkpoints".to_string(),
    })
}

/// Capture an immutable checkpoint from Git-tracked UTF-8 text files into the private BLAKE3 blob store.
/// NEVER modifies the monitored repository working tree.
#[allow(clippy::too_many_arguments)]
pub fn capture_checkpoint(
    repo_root: &Path,
    session_id: &str,
    checkpoint_id: &str,
    seq: i64,
    label: &str,
    include_patterns: &[String],
    exclude_patterns: &[String],
    max_file_kib: u64,
    max_session_mib: u64,
    session_bytes_used: u64,
    blobs: &BlobStore,
    runtime: RuntimeFacts,
    extra_sentinels: &[String],
) -> AppResult<CaptureResult> {
    blobs.ensure_outside_repo(repo_root)?;

    let include_set = compile_globset(include_patterns)?;
    let exclude_set = compile_globset(exclude_patterns)?;
    let tracked = list_tracked_files(repo_root)?;

    let max_file_bytes = max_file_kib.saturating_mul(1024);
    let max_session_bytes = max_session_mib.saturating_mul(1024 * 1024);
    let mut remaining = max_session_bytes.saturating_sub(session_bytes_used);
    let mut checkpoint_bytes = 0u64;
    let mut omitted_paths = Vec::new();
    let mut entries = Vec::new();
    let mut incomplete = false;

    for rel in tracked {
        let normalised = match validate_relative_path(&rel) {
            Ok(p) => p,
            Err(e) => {
                incomplete = true;
                omitted_paths.push(OmittedPath {
                    path: rel,
                    reason: e.message,
                });
                continue;
            }
        };

        if is_sensitive_path(&normalised) {
            // Tracked sensitive files explicitly recorded as omitted and mark coverage incomplete.
            omitted_paths.push(OmittedPath {
                path: normalised,
                reason: "Sensitive or generated path excluded by policy".to_string(),
            });
            incomplete = true;
            continue;
        }
        if exclude_set.is_match(&normalised) {
            omitted_paths.push(OmittedPath {
                path: normalised,
                reason: "Matches configured exclude pattern".to_string(),
            });
            continue;
        }
        if !include_set.is_match(&normalised) {
            continue;
        }

        let full = repo_root.join(&normalised);
        let meta = match fs::symlink_metadata(&full) {
            Ok(m) => m,
            Err(_) => {
                incomplete = true;
                omitted_paths.push(OmittedPath {
                    path: normalised,
                    reason: "Tracked file missing from working tree".to_string(),
                });
                continue;
            }
        };

        let is_symlink = meta.file_type().is_symlink();
        let is_special = !meta.file_type().is_file() && !is_symlink;
        if is_symlink || is_special {
            incomplete = true;
            omitted_paths.push(OmittedPath {
                path: normalised,
                reason: if is_symlink {
                    "Symlink refused".to_string()
                } else {
                    "Device or special file refused".to_string()
                },
            });
            continue;
        }

        // Prevent symlink escape through parent directory components inside the repo.
        let repo_canon = fs::canonicalize(repo_root).unwrap_or_else(|_| repo_root.to_path_buf());
        let file_canon = fs::canonicalize(&full)
            .map_err(|e| AppError::storage(format!("Failed to canonicalize {normalised}: {e}")))?;
        if !file_canon.starts_with(&repo_canon) {
            incomplete = true;
            omitted_paths.push(OmittedPath {
                path: normalised,
                reason: "Resolved path escapes repository root".to_string(),
            });
            continue;
        }

        let bytes = fs::read(&full)?;
        let eval = evaluate_capture_policy(CapturePolicyInput {
            path: &normalised,
            bytes: &bytes,
            is_symlink: false,
            is_special_file: false,
            max_file_bytes,
            remaining_session_bytes: remaining,
            extra_sentinels,
            include_set: Some(&include_set),
            exclude_set: Some(&exclude_set),
        });

        if !eval.allowed {
            let reason = eval
                .reason
                .unwrap_or_else(|| "Excluded by policy".to_string());
            if reason.contains("budget") {
                incomplete = true;
                omitted_paths.push(OmittedPath {
                    path: normalised,
                    reason,
                });
                // Stop capturing further contents on storage overflow.
                break;
            }
            incomplete = true;
            omitted_paths.push(OmittedPath {
                path: normalised,
                reason,
            });
            continue;
        }

        let len = bytes.len() as u64;
        let blob_id = blobs.put(&bytes)?;
        let mode = file_mode_string(&meta);

        remaining = remaining.saturating_sub(len);
        checkpoint_bytes = checkpoint_bytes.saturating_add(len);
        entries.push(EntryRecord {
            checkpoint_id: checkpoint_id.to_string(),
            path: normalised,
            blob_id,
            mode,
            bytes: len,
        });
    }

    // Build deterministic manifest digest from sorted (path, blob_id, mode)
    let mut manifest_buf = String::new();
    for e in &entries {
        manifest_buf.push_str(&e.path);
        manifest_buf.push(':');
        manifest_buf.push_str(&e.blob_id);
        manifest_buf.push(':');
        manifest_buf.push_str(&e.mode);
        manifest_buf.push('\n');
    }
    let manifest_digest = blake3_hex(manifest_buf.as_bytes())[..16].to_string();

    let checkpoint = CheckpointRecord {
        id: checkpoint_id.to_string(),
        session_id: session_id.to_string(),
        seq,
        label: label.to_string(),
        time: Utc::now().to_rfc3339(),
        manifest_digest,
        completeness: if incomplete {
            "incomplete".to_string()
        } else {
            "complete".to_string()
        },
        omitted_paths,
        runtime,
        bytes_used: checkpoint_bytes,
    };

    Ok(CaptureResult {
        checkpoint,
        entries,
    })
}

/// Read-only digest map of files in a working tree (used for scrub invariance and recovery drift checks).
pub fn snapshot_working_tree_digests(
    repo_root: &Path,
    paths: &[String],
) -> BTreeMap<String, Option<String>> {
    let mut map = BTreeMap::new();
    for p in paths {
        if validate_relative_path(p).is_err() {
            map.insert(p.clone(), None);
            continue;
        }
        let full = repo_root.join(p);
        match fs::symlink_metadata(&full) {
            Ok(meta) if meta.file_type().is_file() => match fs::read(&full) {
                Ok(bytes) => {
                    map.insert(p.clone(), Some(blake3_hex(&bytes)));
                }
                Err(_) => {
                    map.insert(p.clone(), None);
                }
            },
            _ => {
                map.insert(p.clone(), None);
            }
        }
    }
    map
}

#[cfg(unix)]
fn file_mode_string(meta: &fs::Metadata) -> String {
    use std::os::unix::fs::PermissionsExt;
    if meta.permissions().mode() & 0o111 != 0 {
        "100755".to_string()
    } else {
        "100644".to_string()
    }
}

#[cfg(not(unix))]
fn file_mode_string(_meta: &fs::Metadata) -> String {
    "100644".to_string()
}

/// Hydrate a checkpoint's file map `(path -> utf8 content)` from the private blob store.
pub fn load_checkpoint_files(
    entries: &[EntryRecord],
    blobs: &BlobStore,
) -> AppResult<BTreeMap<String, String>> {
    let mut out = BTreeMap::new();
    for e in entries {
        let bytes = blobs.get(&e.blob_id)?;
        let content = String::from_utf8(bytes).map_err(|err| {
            AppError::storage(format!("Non-UTF-8 content in blob {}: {err}", e.blob_id))
        })?;
        out.insert(e.path.clone(), content);
    }
    Ok(out)
}

/// Hydrate a checkpoint's raw byte map `(path -> bytes)` for replay container tar assembly.
pub fn load_checkpoint_bytes(
    entries: &[EntryRecord],
    blobs: &BlobStore,
) -> AppResult<BTreeMap<String, (Vec<u8>, String)>> {
    let mut out = BTreeMap::new();
    for e in entries {
        let bytes = blobs.get(&e.blob_id)?;
        out.insert(e.path.clone(), (bytes, e.mode.clone()));
    }
    Ok(out)
}

/// Collect approved environment variable NAMES (never values!).
pub fn collect_env_presence(allowlist: &[String]) -> Vec<String> {
    let mut present: Vec<String> = allowlist
        .iter()
        .filter(|name| std::env::var_os(name.as_str()).is_some())
        .cloned()
        .collect();
    present.sort();
    present
}
