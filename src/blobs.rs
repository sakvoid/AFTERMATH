use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::policy::blake3_hex;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GcReport {
    pub removed_blobs: usize,
    pub reclaimed_bytes: u64,
    pub remaining_blobs: usize,
}

#[derive(Debug, Clone)]
pub struct BlobStore {
    root: PathBuf,
}

impl BlobStore {
    /// Open or create the app-private BLAKE3 content-addressed blob store.
    /// Fails closed if restrictive permissions cannot be applied.
    pub fn open(root: PathBuf) -> AppResult<Self> {
        fs::create_dir_all(&root).map_err(|e| {
            AppError::storage(format!(
                "Cannot create blob store {}: {e}",
                root.display()
            ))
        })?;
        enforce_private_dir_permissions(&root)?;
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Ensure the blob store lives outside the monitored repository root.
    pub fn ensure_outside_repo(&self, repo_root: &Path) -> AppResult<()> {
        let store_canon = fs::canonicalize(&self.root).unwrap_or_else(|_| self.root.clone());
        let repo_canon = fs::canonicalize(repo_root).unwrap_or_else(|_| repo_root.to_path_buf());
        if store_canon.starts_with(&repo_canon) {
            return Err(AppError::storage(format!(
                "Blob store {} must reside outside monitored repository {}",
                store_canon.display(),
                repo_canon.display()
            )));
        }
        Ok(())
    }

    fn validate_blob_id(blob_id: &str) -> AppResult<()> {
        if blob_id.len() != 64 || !blob_id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(AppError::invalid(format!(
                "Invalid BLAKE3 blob ID `{blob_id}`"
            )));
        }
        Ok(())
    }

    fn blob_path(&self, blob_id: &str) -> AppResult<PathBuf> {
        Self::validate_blob_id(blob_id)?;
        let lower = blob_id.to_ascii_lowercase();
        Ok(self.root.join(&lower[..2]).join(&lower))
    }

    pub fn put(&self, bytes: &[u8]) -> AppResult<String> {
        let id = blake3_hex(bytes);
        let target = self.blob_path(&id)?;
        let shard = target
            .parent()
            .ok_or_else(|| AppError::storage("Invalid blob shard path"))?;

        if target.exists() {
            let existing = fs::read(&target)?;
            if blake3_hex(&existing) != id {
                return Err(AppError::storage(format!(
                    "Blob integrity violation detected for {id}"
                )));
            }
            return Ok(id);
        }

        fs::create_dir_all(shard)?;
        #[cfg(unix)]
        enforce_private_dir_permissions(shard)?;

        let tmp = shard.join(format!(".{id}.tmp.{}", std::process::id()));
        {
            let mut f = File::create(&tmp)?;
            f.write_all(bytes)?;
            f.sync_all()?;
        }
        #[cfg(unix)]
        enforce_private_file_permissions(&tmp)?;

        fs::rename(&tmp, &target).or_else(|e| {
            let _ = fs::remove_file(&tmp);
            if target.exists() {
                Ok(())
            } else {
                Err(AppError::storage(format!("Blob commit failed: {e}")))
            }
        })?;
        Ok(id)
    }

    pub fn get(&self, blob_id: &str) -> AppResult<Vec<u8>> {
        let path = self.blob_path(blob_id)?;
        let bytes = fs::read(&path).map_err(|e| {
            AppError::storage(format!("Missing or unreadable blob {blob_id}: {e}"))
        })?;
        let actual = blake3_hex(&bytes);
        if actual != blob_id.to_ascii_lowercase() {
            return Err(AppError::storage(format!(
                "Blob digest mismatch for {blob_id} (got {actual})"
            )));
        }
        Ok(bytes)
    }

    pub fn exists(&self, blob_id: &str) -> bool {
        self.blob_path(blob_id).is_ok_and(|p| p.is_file())
    }

    pub fn delete(&self, blob_id: &str) -> AppResult<u64> {
        let path = self.blob_path(blob_id)?;
        if !path.exists() {
            return Ok(0);
        }
        let len = fs::metadata(&path)?.len();
        fs::remove_file(&path)?;
        Ok(len)
    }

    pub fn list_all(&self) -> AppResult<Vec<String>> {
        let mut ids = Vec::new();
        if !self.root.exists() {
            return Ok(ids);
        }
        for shard in fs::read_dir(&self.root)? {
            let shard = shard?;
            if !shard.file_type()?.is_dir() {
                continue;
            }
            for entry in fs::read_dir(shard.path())? {
                let entry = entry?;
                if !entry.file_type()?.is_file() {
                    continue;
                }
                if let Some(name) = entry.file_name().to_str() {
                    if name.len() == 64 && name.bytes().all(|b| b.is_ascii_hexdigit()) {
                        ids.push(name.to_ascii_lowercase());
                    }
                }
            }
        }
        ids.sort();
        Ok(ids)
    }

    pub fn total_bytes(&self) -> AppResult<u64> {
        let mut total = 0u64;
        for id in self.list_all()? {
            if let Ok(p) = self.blob_path(&id) {
                if let Ok(meta) = fs::metadata(p) {
                    total = total.saturating_add(meta.len());
                }
            }
        }
        Ok(total)
    }

    /// Delete any blob not referenced by `referenced` and prune empty shard directories.
    pub fn gc_unreferenced(&self, referenced: &HashSet<String>) -> AppResult<GcReport> {
        let all = self.list_all()?;
        let mut removed = 0usize;
        let mut reclaimed = 0u64;
        let mut remaining = 0usize;

        for id in all {
            if referenced.contains(&id) {
                remaining += 1;
            } else {
                reclaimed = reclaimed.saturating_add(self.delete(&id)?);
                removed += 1;
            }
        }

        if let Ok(shards) = fs::read_dir(&self.root) {
            for shard in shards.flatten() {
                if shard.path().is_dir() {
                    let _ = fs::remove_dir(shard.path());
                }
            }
        }

        Ok(GcReport {
            removed_blobs: removed,
            reclaimed_bytes: reclaimed,
            remaining_blobs: remaining,
        })
    }

    pub fn find_missing(&self, referenced: &HashSet<String>) -> Vec<String> {
        let mut missing: Vec<String> = referenced
            .iter()
            .filter(|id| !self.exists(id))
            .cloned()
            .collect();
        missing.sort();
        missing
    }
}

#[cfg(unix)]
fn enforce_private_dir_permissions(path: &Path) -> AppResult<()> {
    use std::os::unix::fs::PermissionsExt;
    let mut perms = fs::metadata(path)?.permissions();
    perms.set_mode(0o700);
    fs::set_permissions(path, perms).map_err(|e| {
        AppError::storage(format!(
            "Refusing capture: could not set 0700 on {}: {e}",
            path.display()
        ))
    })?;
    let actual = fs::metadata(path)?.permissions().mode() & 0o777;
    if actual != 0o700 {
        return Err(AppError::storage(format!(
            "Refusing capture: expected 0700 on {}, got {:o}",
            path.display(),
            actual
        )));
    }
    Ok(())
}

#[cfg(unix)]
fn enforce_private_file_permissions(path: &Path) -> AppResult<()> {
    use std::os::unix::fs::PermissionsExt;
    let mut perms = fs::metadata(path)?.permissions();
    perms.set_mode(0o600);
    fs::set_permissions(path, perms).map_err(|e| {
        AppError::storage(format!(
            "Refusing capture: could not set 0600 on {}: {e}",
            path.display()
        ))
    })?;
    Ok(())
}

#[cfg(windows)]
fn enforce_private_dir_permissions(path: &Path) -> AppResult<()> {
    use std::process::Command;
    // Resolve current user SID so owner-only ACL works independent of locale.
    let whoami = Command::new("whoami")
        .args(["/user", "/fo", "csv", "/nh"])
        .output()
        .map_err(|e| AppError::storage(format!("Failed to resolve current user SID: {e}")))?;
    if !whoami.status.success() {
        return Err(AppError::storage(
            "Refusing capture: could not determine owner SID for private blob directory",
        ));
    }
    let line = String::from_utf8_lossy(&whoami.stdout);
    let sid = line
        .trim()
        .rsplit(',')
        .next()
        .map(|s| s.trim_matches('"').trim())
        .filter(|s| s.starts_with("S-1-"))
        .ok_or_else(|| {
            AppError::storage("Refusing capture: unexpected `whoami /user` SID format")
        })?;

    let grant = format!("*{sid}:(OI)(CI)F");
    let status = Command::new("icacls")
        .arg(path)
        .args(["/inheritance:r", "/grant:r", &grant])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map_err(|e| AppError::storage(format!("Failed to invoke icacls: {e}")))?;
    if !status.success() {
        return Err(AppError::storage(format!(
            "Refusing capture: could not restrict ACLs on {}",
            path.display()
        )));
    }
    Ok(())
}

#[cfg(not(any(unix, windows)))]
fn enforce_private_dir_permissions(_path: &Path) -> AppResult<()> {
    Err(AppError::storage(
        "Refusing capture: platform does not implement restrictive blob permissions",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn roundtrips_blake3_and_gcs_unreferenced() {
        let tmp = tempdir().unwrap();
        let store = BlobStore::open(tmp.path().join("blobs")).unwrap();

        let id1 = store.put(b"hello aftermath").unwrap();
        let id2 = store.put(b"unused blob").unwrap();
        assert_eq!(store.get(&id1).unwrap(), b"hello aftermath");
        assert!(store.exists(&id2));

        let mut keep = HashSet::new();
        keep.insert(id1.clone());
        let report = store.gc_unreferenced(&keep).unwrap();
        assert_eq!(report.removed_blobs, 1);
        assert_eq!(report.remaining_blobs, 1);
        assert!(store.exists(&id1));
        assert!(!store.exists(&id2));
    }

    #[test]
    fn refuses_store_inside_repo_and_invalid_ids() {
        let tmp = tempdir().unwrap();
        let inside = tmp.path().join("repo").join(".aftermath-blobs");
        let store = BlobStore::open(inside).unwrap();
        assert!(store.ensure_outside_repo(&tmp.path().join("repo")).is_err());
        assert!(store.get("../etc/passwd").is_err());
    }
}
