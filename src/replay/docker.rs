use std::collections::BTreeMap;
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use crate::error::{AppError, AppResult};
use crate::policy::{sanitise_text, validate_relative_path};
use crate::replay::{
    classify_output, ReplayCapability, ReplayRunner, TrialExecution, TrialInput, TrialOutcome,
};

/// Hardened local Docker container runner enforcing AFTERMATH.md §4.6:
/// - No network (`--network=none`)
/// - No host directory mounts
/// - No Docker socket inside container
/// - No host secrets / env values forwarded
/// - No `--privileged`, `--cap-drop=ALL`, `--security-opt=no-new-privileges`
/// - Ephemeral container rootfs (removed immediately after trial) populated only via `docker cp -`
///   tar stream; bounded writable `/tmp` tmpfs (`noexec,nosuid,size=64m`); probe runs unprivileged as `65534:65534`
/// - CPU, memory, PID and wall-clock timeout limits
/// - Trusted local images only (`--pull=never`), resolved to immutable `sha256:` image ID
/// - Owned container tracking & guaranteed cleanup via Drop guard
/// - NEVER falls back to unisolated host execution
pub struct DockerRunner {
    docker_bin: String,
    allowlist_prefix: Vec<String>,
}

impl Default for DockerRunner {
    fn default() -> Self {
        Self::new()
    }
}

impl DockerRunner {
    pub fn new() -> Self {
        Self {
            docker_bin: "docker".to_string(),
            allowlist_prefix: vec!["aftermath-fixture:".to_string(), "sha256:".to_string()],
        }
    }

    pub fn with_allowed_image_prefixes(mut self, prefixes: Vec<String>) -> Self {
        self.allowlist_prefix = prefixes;
        self
    }

    /// Probe whether Docker CLI and a Linux daemon are usable, and whether `image_ref` exists locally.
    pub fn probe_capability(&self, image_ref: &str) -> ReplayCapability {
        let info = match Command::new(&self.docker_bin)
            .args(["version", "--format", "{{.Server.Os}}"])
            .output()
        {
            Ok(out) => out,
            Err(e) => {
                return ReplayCapability::Unavailable {
                    reason: format!("Docker CLI unavailable: {e}"),
                }
            }
        };

        if !info.status.success() {
            let err = sanitise_text(&String::from_utf8_lossy(&info.stderr), &[]).text;
            return ReplayCapability::Unavailable {
                reason: format!(
                    "Docker daemon unavailable: {}",
                    err.lines().next().unwrap_or("connection failed")
                ),
            };
        }

        let server_os = String::from_utf8_lossy(&info.stdout)
            .trim()
            .to_ascii_lowercase();
        if server_os != "linux" {
            return ReplayCapability::Unavailable {
                reason: format!(
                    "Verified replay requires a Linux container engine (found `{server_os}`)."
                ),
            };
        }

        match self.resolve_image(image_ref) {
            Ok(image_id) => ReplayCapability::Available {
                runner_kind: "docker-restricted".to_string(),
                image: image_ref.to_string(),
                image_id,
            },
            Err(e) => ReplayCapability::Unavailable { reason: e.message },
        }
    }

    fn check_trusted_image(&self, image_ref: &str) -> AppResult<()> {
        if image_ref.is_empty() || image_ref.contains('\0') || image_ref.starts_with('-') {
            return Err(AppError::invalid(format!(
                "Invalid container image reference `{image_ref}`"
            )));
        }
        let trusted = self
            .allowlist_prefix
            .iter()
            .any(|p| image_ref.starts_with(p));
        if !trusted {
            return Err(AppError::unsupported(format!(
                "Refusing untrusted image `{image_ref}`. Only local trusted images matching {:?} are permitted.",
                self.allowlist_prefix
            )));
        }
        Ok(())
    }

    fn force_remove_container(&self, container_id: &str) {
        if container_id.is_empty() {
            return;
        }
        let _ = Command::new(&self.docker_bin)
            .args(["rm", "-f", container_id])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }

    /// Remove any leftover containers carrying `aftermath.owner=true` and matching incident ID.
    pub fn cleanup_incident_containers(&self, incident_id: &str) {
        let filter = format!("label=aftermath.incident={incident_id}");
        if let Ok(out) = Command::new(&self.docker_bin)
            .args([
                "ps",
                "-aq",
                "--filter",
                "label=aftermath.owner=true",
                "--filter",
                &filter,
            ])
            .output()
        {
            if out.status.success() {
                for line in String::from_utf8_lossy(&out.stdout).lines() {
                    let id = line.trim();
                    if !id.is_empty() {
                        self.force_remove_container(id);
                    }
                }
            }
        }
    }
}

struct OwnedContainerGuard<'a> {
    runner: &'a DockerRunner,
    container_id: String,
    cleaned: bool,
}

impl<'a> OwnedContainerGuard<'a> {
    fn new(runner: &'a DockerRunner, container_id: String) -> Self {
        Self {
            runner,
            container_id,
            cleaned: false,
        }
    }

    fn cleanup(&mut self) {
        if !self.cleaned {
            self.runner.force_remove_container(&self.container_id);
            self.cleaned = true;
        }
    }
}

impl Drop for OwnedContainerGuard<'_> {
    fn drop(&mut self) {
        self.cleanup();
    }
}

impl ReplayRunner for DockerRunner {
    fn mode_name(&self) -> &'static str {
        "docker-restricted"
    }

    fn resolve_image(&self, image_ref: &str) -> AppResult<String> {
        self.check_trusted_image(image_ref)?;
        let out = Command::new(&self.docker_bin)
            .args(["image", "inspect", "--format", "{{.Id}}", image_ref])
            .output()
            .map_err(|e| AppError::runner(format!("Docker CLI unavailable: {e}")))?;

        if !out.status.success() {
            return Err(AppError::unsupported(format!(
                "Local trusted image `{image_ref}` is not available. Build it first or use review-only mode."
            )));
        }

        let id = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !id.starts_with("sha256:") || id.len() < 20 {
            return Err(AppError::runner(format!(
                "Unexpected image ID returned for `{image_ref}`: `{id}`"
            )));
        }
        Ok(id)
    }

    fn run_trial(&self, input: &TrialInput, cancel: &AtomicBool) -> AppResult<TrialExecution> {
        let start = Instant::now();
        if cancel.load(Ordering::SeqCst) {
            return Ok(TrialExecution {
                outcome: TrialOutcome::HarnessError,
                exit_code: None,
                marker: None,
                duration_ms: 0,
                container_id: None,
                note: "Cancelled before container creation.".into(),
                cancelled: true,
            });
        }

        if !input.image_id.starts_with("sha256:") {
            return Err(AppError::invalid(
                "DockerRunner requires a resolved immutable sha256: image ID",
            ));
        }

        let workdir = if input.check.cwd == "." {
            "/work".to_string()
        } else {
            let rel = validate_relative_path(&input.check.cwd)?;
            format!("/work/{rel}")
        };

        let argv_args = build_docker_create_args(
            &input.incident_id,
            input.trial_seq,
            &input.image_id,
            &workdir,
            &input.check.argv,
        );

        let create_out = Command::new(&self.docker_bin)
            .args(&argv_args)
            .output()
            .map_err(|e| AppError::runner(format!("docker create failed: {e}")))?;

        if !create_out.status.success() {
            let stderr = sanitise_text(
                &String::from_utf8_lossy(&create_out.stderr),
                &input.extra_sentinels,
            )
            .text;
            return Ok(TrialExecution {
                outcome: TrialOutcome::HarnessError,
                exit_code: create_out.status.code(),
                marker: Some("CONTAINER_CREATE_FAILED".into()),
                duration_ms: start.elapsed().as_millis() as u64,
                container_id: None,
                note: format!(
                    "Failed to create restricted container: {}",
                    stderr.lines().next().unwrap_or("unknown error")
                ),
                cancelled: false,
            });
        }

        let container_id = String::from_utf8_lossy(&create_out.stdout)
            .trim()
            .to_string();
        let mut guard = OwnedContainerGuard::new(self, container_id.clone());

        // Populate ONLY approved snapshot files via in-memory tar stream (`docker cp - id:/work`).
        let tar_bytes = build_snapshot_tar(&input.files)?;
        let mut cp_child = Command::new(&self.docker_bin)
            .args(["cp", "-", &format!("{container_id}:/work")])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| AppError::runner(format!("docker cp failed: {e}")))?;

        if let Some(mut stdin) = cp_child.stdin.take() {
            stdin.write_all(&tar_bytes)?;
        }
        let cp_out = cp_child.wait_with_output()?;
        if !cp_out.status.success() {
            let stderr = sanitise_text(
                &String::from_utf8_lossy(&cp_out.stderr),
                &input.extra_sentinels,
            )
            .text;
            guard.cleanup();
            return Ok(TrialExecution {
                outcome: TrialOutcome::HarnessError,
                exit_code: cp_out.status.code(),
                marker: Some("SNAPSHOT_COPY_FAILED".into()),
                duration_ms: start.elapsed().as_millis() as u64,
                container_id: Some(container_id),
                note: format!(
                    "Failed to populate container snapshot: {}",
                    stderr.lines().next().unwrap_or("copy failed")
                ),
                cancelled: false,
            });
        }

        let mut run_child = Command::new(&self.docker_bin)
            .args(["start", "-a", &container_id])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| AppError::runner(format!("docker start failed: {e}")))?;

        let timeout = Duration::from_secs(input.check.timeout_s.max(1));
        let mut timed_out = false;
        let mut cancelled = false;

        loop {
            if cancel.load(Ordering::SeqCst) {
                cancelled = true;
                let _ = Command::new(&self.docker_bin)
                    .args(["kill", &container_id])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
                break;
            }
            if start.elapsed() >= timeout {
                timed_out = true;
                let _ = Command::new(&self.docker_bin)
                    .args(["kill", &container_id])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
                break;
            }
            if run_child.try_wait()?.is_some() {
                break;
            }
            thread::sleep(Duration::from_millis(25));
        }

        let output = run_child.wait_with_output()?;
        let duration_ms = start.elapsed().as_millis() as u64;
        guard.cleanup();

        if cancelled {
            return Ok(TrialExecution {
                outcome: TrialOutcome::HarnessError,
                exit_code: None,
                marker: None,
                duration_ms,
                container_id: Some(container_id),
                note: "Cancelled safely; owned container removed.".into(),
                cancelled: true,
            });
        }

        if timed_out {
            return Ok(TrialExecution {
                outcome: TrialOutcome::Timeout,
                exit_code: Some(124),
                marker: Some("TIMEOUT".into()),
                duration_ms,
                container_id: Some(container_id),
                note: format!(
                    "Container exceeded {}s timeout; owned container removed. Timeout is inconclusive.",
                    input.check.timeout_s
                ),
                cancelled: false,
            });
        }

        let exit_code = output.status.code().unwrap_or(1);
        let mut combined = String::from_utf8_lossy(&output.stdout).into_owned();
        if !output.stderr.is_empty() {
            combined.push('\n');
            combined.push_str(&String::from_utf8_lossy(&output.stderr));
        }

        let (outcome, marker, note) = classify_output(
            exit_code,
            input.check.expected_exit,
            input.expected_failure_exit,
            &input.expected_failure_marker,
            &combined,
            &input.extra_sentinels,
        );

        Ok(TrialExecution {
            outcome,
            exit_code: Some(exit_code),
            marker,
            duration_ms,
            container_id: Some(container_id),
            note,
            cancelled: false,
        })
    }

    fn cleanup_owned(&self, container_id: &str) {
        self.force_remove_container(container_id);
    }
}

/// Pure function constructing the hardened `docker create` argv (unit-testable without Docker daemon).
pub fn build_docker_create_args(
    incident_id: &str,
    trial_seq: usize,
    image_id: &str,
    workdir: &str,
    check_argv: &[String],
) -> Vec<String> {
    let mut args = vec![
        "create".to_string(),
        "--pull=never".to_string(),
        "--network=none".to_string(),
        "--cap-drop=ALL".to_string(),
        "--security-opt=no-new-privileges".to_string(),
        "--cpus=1".to_string(),
        "--memory=256m".to_string(),
        "--memory-swap=256m".to_string(),
        "--pids-limit=64".to_string(),
        "--user=65534:65534".to_string(),
        "--tmpfs".to_string(),
        "/tmp:rw,noexec,nosuid,size=64m".to_string(),
        "--workdir".to_string(),
        workdir.to_string(),
        "--env".to_string(),
        "HOME=/tmp".to_string(),
        "--env".to_string(),
        "PATH=/usr/local/bin:/usr/bin:/bin".to_string(),
        "--label".to_string(),
        "aftermath.owner=true".to_string(),
        "--label".to_string(),
        format!("aftermath.incident={incident_id}"),
        "--label".to_string(),
        format!("aftermath.trial={trial_seq}"),
        "--entrypoint".to_string(),
        check_argv.first().cloned().unwrap_or_default(),
        image_id.to_string(),
    ];
    for a in check_argv.iter().skip(1) {
        args.push(a.clone());
    }
    args
}

/// Build an uncompressed POSIX ustar tar archive purely in memory from validated relative paths.
pub fn build_snapshot_tar(files: &BTreeMap<String, (Vec<u8>, String)>) -> AppResult<Vec<u8>> {
    let mut out = Vec::new();
    let mut created_dirs = std::collections::BTreeSet::new();

    for (path, (bytes, mode_str)) in files {
        let rel = validate_relative_path(path)?;
        let mut prefix = String::new();
        let parts: Vec<&str> = rel.split('/').collect();
        for dir in &parts[..parts.len().saturating_sub(1)] {
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(dir);
            if created_dirs.insert(prefix.clone()) {
                let dir_name = format!("{prefix}/");
                let (name_b, prefix_b) = split_ustar_path(&dir_name)?;
                let mut hdr = [0u8; 512];
                hdr[..name_b.len()].copy_from_slice(name_b);
                write_octal(&mut hdr[100..108], 0o755);
                write_octal(&mut hdr[108..116], 65534);
                write_octal(&mut hdr[116..124], 65534);
                write_octal(&mut hdr[124..136], 0);
                write_octal(&mut hdr[136..148], 0);
                hdr[148..156].fill(b' ');
                hdr[156] = b'5';
                hdr[257..263].copy_from_slice(b"ustar\0");
                hdr[263..265].copy_from_slice(b"00");
                hdr[345..345 + prefix_b.len()].copy_from_slice(prefix_b);
                let cksum: u32 = hdr.iter().map(|b| *b as u32).sum();
                hdr[148..156].copy_from_slice(format!("{cksum:06o}\0 ").as_bytes());
                out.extend_from_slice(&hdr);
            }
        }

        let (name_bytes, prefix_bytes) = split_ustar_path(&rel)?;
        let mode: u32 = if mode_str.ends_with("755") {
            0o755
        } else {
            0o644
        };

        let mut header = [0u8; 512];
        header[..name_bytes.len()].copy_from_slice(name_bytes);
        write_octal(&mut header[100..108], mode as u64);
        write_octal(&mut header[108..116], 65534);
        write_octal(&mut header[116..124], 65534);
        write_octal(&mut header[124..136], bytes.len() as u64);
        write_octal(&mut header[136..148], 0);
        header[148..156].fill(b' ');
        header[156] = b'0'; // regular file
        header[257..263].copy_from_slice(b"ustar\0");
        header[263..265].copy_from_slice(b"00");
        header[345..345 + prefix_bytes.len()].copy_from_slice(prefix_bytes);

        let checksum: u32 = header.iter().map(|b| *b as u32).sum();
        let cksum_str = format!("{checksum:06o}\0 ");
        header[148..156].copy_from_slice(cksum_str.as_bytes());

        out.extend_from_slice(&header);
        out.extend_from_slice(bytes);
        let pad = (512 - (bytes.len() % 512)) % 512;
        if pad > 0 {
            out.resize(out.len() + pad, 0);
        }
    }
    // Two 512-byte zero blocks terminate the tar archive.
    out.resize(out.len() + 1024, 0);
    Ok(out)
}

fn split_ustar_path(path: &str) -> AppResult<(&[u8], &[u8])> {
    let b = path.as_bytes();
    if b.len() <= 100 {
        return Ok((b, &[]));
    }
    if let Some(pos) = path.rfind('/') {
        let (prefix, rest) = path.split_at(pos);
        let name = &rest[1..];
        if prefix.len() <= 155 && name.len() <= 100 {
            return Ok((name.as_bytes(), prefix.as_bytes()));
        }
    }
    Err(AppError::invalid(format!(
        "Snapshot path too long for ustar archive: {path}"
    )))
}

fn write_octal(field: &mut [u8], val: u64) {
    let width = field.len();
    let s = format!("{val:0>width$o}", width = width - 1);
    let bytes = s.as_bytes();
    let start = width.saturating_sub(bytes.len() + 1);
    field.fill(b'0');
    field[start..start + bytes.len().min(width - 1)]
        .copy_from_slice(&bytes[..bytes.len().min(width - 1)]);
    field[width - 1] = 0;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn docker_create_args_enforce_all_security_boundaries() {
        let args = build_docker_create_args(
            "i042",
            1,
            "sha256:0123456789abcdef0123456789abcdef",
            "/work",
            &["/fixture/probe".into(), "itinerary".into()],
        );
        assert!(args.contains(&"--network=none".to_string()));
        assert!(args.contains(&"--pull=never".to_string()));
        assert!(args.contains(&"--cap-drop=ALL".to_string()));
        assert!(args.contains(&"--security-opt=no-new-privileges".to_string()));
        assert!(args.contains(&"--cpus=1".to_string()));
        assert!(args.contains(&"--memory=256m".to_string()));
        assert!(args.contains(&"--pids-limit=64".to_string()));
        assert!(args.contains(&"--user=65534:65534".to_string()));
        assert!(args.contains(&"/tmp:rw,noexec,nosuid,size=64m".to_string()));
        assert!(!args
            .iter()
            .any(|a| a == "-v" || a == "--volume" || a == "--mount" || a == "--privileged"));
        assert!(!args.iter().any(|a| a.contains("docker.sock")));
    }

    #[test]
    fn rejects_untrusted_image_reference() {
        let runner = DockerRunner::new();
        assert!(runner.resolve_image("alpine:latest").is_err());
        assert!(runner.resolve_image("evil.example/probe:v1").is_err());
    }

    #[test]
    fn snapshot_tar_builds_valid_ustar_header_and_blocks_traversal() {
        let mut files = BTreeMap::new();
        files.insert(
            "src/cache.rs".into(),
            (b"pub const X: u8 = 1;".to_vec(), "100644".into()),
        );
        let tar = build_snapshot_tar(&files).unwrap();
        assert_eq!(tar.len() % 512, 0);
        assert_eq!(&tar[257..263], b"ustar\0");
        assert!(tar.ends_with(&[0u8; 1024]));

        let mut bad = BTreeMap::new();
        bad.insert("../escape.txt".into(), (b"nope".to_vec(), "100644".into()));
        assert!(build_snapshot_tar(&bad).is_err());
    }
}
