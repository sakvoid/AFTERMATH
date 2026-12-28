# Security Boundaries & Data Retention

## Capture Boundaries

- Tracks only explicitly included Git-tracked UTF-8 text files under the detected Git root.
- Sensitive exclusions always override `include`: `.env`, `.env.*`, `.git/`, `.ssh/`, `.aws/`, `.gnupg/`, `.kube/`, `.docker/`, `.npmrc`, `.pypirc`, `.netrc`, `*.pem`, `*.key`, `*.p12`, `*.pfx`, `*.crt`, `*.jks`, `*.keystore`, `id_rsa`, `id_ed25519`, `credentials.json`, `secrets.{toml,yaml,yml,json}`, build/vendor dirs, and SQLite databases.
- Refuses path traversal (`..`), absolute paths, drive-prefixed paths, NUL bytes, reserved device names, symlinks, special files, binaries, and non-UTF-8 content.
- Enforces `max_file_kib` (default 256 KiB) and `max_session_mib` (default 64 MiB). Overflow halts content capture and marks the checkpoint `incomplete`.
- Scans content for known secret patterns (keys, tokens, PEM blocks, synthetic sentinels). Suspected secret-bearing files are skipped and coverage is marked `incomplete`. Automated scanning is best-effort and cannot guarantee detection of every secret format.
- Never records keystrokes, clipboard contents, arbitrary shell history, raw environment values, or full unredacted stdout by default.

## Untrusted Configuration

`aftermath.toml` inside any repository is treated as untrusted data. Consent/trust decisions are stored outside the repository (`trust.toml`) keyed by root ID and canonical config digest. Changing literal `argv`, `cwd`, `runner_image`, or capture scope requires re-review.

## Private Local Storage

- Source file copies inside `blobs/` are sensitive local data stored outside the monitored repository.
- On Unix, directory permissions are enforced at `0700` and blob files at `0600`.
- On Windows, NTFS ACLs are restricted to the current user SID via `icacls /inheritance:r /grant:r *<SID>:(OI)(CI)F`.
- Content capture fails closed if restrictive permissions cannot be applied.
- Raw source contents are never placed into the `recall_index` table.

## Container Replay Hardening

When executing `run` or `isolate`, `DockerRunner` enforces:

- `--pull=never` with trusted local image prefixes (`aftermath-fixture:`, `sha256:`) resolved to an immutable `sha256:` image ID
- `--network=none`
- Zero host directory mounts (`-v`/`--mount` forbidden)
- Zero Docker socket access
- Zero host environment values or secrets forwarded
- Ephemeral container rootfs (removed immediately after each trial) with bounded `/tmp` tmpfs (`noexec,nosuid,size=64m`), populated strictly via an in-memory POSIX ustar tar stream of approved snapshot files (`docker cp -`) — note: Docker Engine forbids `docker cp` into a `--read-only` rootfs and tmpfs mounts shadow pre-start copies, so rootfs is unprivileged ephemeral while `/fixture/probe` stays root-owned (`0755`) and non-writable by UID `65534`
- `--cap-drop=ALL`, `--security-opt=no-new-privileges`, `--user=65534:65534`
- `--cpus=1`, `--memory=256m`, `--memory-swap=256m`, `--pids-limit=64`
- Per-trial timeout and cancellation cleanup with `aftermath.owner=true` labels
- **No fallback to unisolated host execution.**

## Deletion & Retention

Sessions expire after `retention_days` (default 14 days). Delete a session explicitly:

```sh
aftermath forget <session-id>         # preview affected rows & blobs (dry run)
aftermath forget <session-id> --yes   # permanently delete session & unreferenced blobs
```

Note: Exported report files and OS/system backups remain outside AFTERMATH's control and must be deleted manually if desired.

## Recovery Safety

v0.1 provides **preview-only** conflict-aware inverse patches (`aftermath recover --preview`). Live-file digest drift triggers a three-way conflict warning and refuses automatic replacement. Destructive direct recovery is disabled in v0.1.
