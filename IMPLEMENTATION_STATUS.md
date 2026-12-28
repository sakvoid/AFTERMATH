# AFTERMATH Implementation Status

Source of truth: [AFTERMATH.md](AFTERMATH.md).

## Milestone Tracker

| Milestone | Scope | Status | Verification |
|---|---|---|---|
| **M0** | Preserve user changes, move browser prototype into `playground/`, retain TS tests/reference code, establish native Rust crate at root, write `IMPLEMENTATION_STATUS.md` | **Done** | 3,317 tracked renames, 0 deletions; `playground/` TS tests 18/18 passed |
| **M1** | Real Git root detection, explicit scope preview, consent/trust store outside repo, SQLite metadata, BLAKE3 app-private blob store, restrictive permissions (Unix `0700`/`0600`, Windows owner-only SID ACL via `icacls`), explicit checkpoints, ordered monotonic events, fixture generator + `/fixture/probe`, Event Horizon & Hourglass, live theme picker | **Done** | `integration_core` + full real Docker CLI walkthrough passed |
| **M2** | Native delta-debugging isolation reducer (`ReplayRunner` trait + `FakeRunner` + hardened `DockerRunner`), simple itinerary, coupled pair, linked units, unrelated compile error, flaky check, timeout, 3-trial budget, cancellation, repeat control cache bypass, `fixture/Dockerfile` + `/fixture/probe` | **Done (Real Docker Verified)** | `docker_integration` **passed** (`25.25s`) against `aftermath-fixture:local` (`sha256:87d6438e...`); zero leftover `aftermath.owner=true` containers |
| **M3** | All 10 distinct themes, all TUI screens (Overview, Start, Timeline, Investigate, Isolate, Verify, Recall, Review, Recovery, Export, Theme Picker), 2.4s skippable splash, ambient mode, pause, high contrast, ASCII fallback, `NO_COLOR`, terminal panic/Drop guard, conflict-aware recovery preview, sanitised JSON/Markdown export, retention expiry (`expire`) & reviewed `forget`, TUI `Enter` launches real Docker replay | **Done** | All 10 scenes deterministic & distinct; rendered at 136x42, 80x24, 56x20, 40x15; secret sentinel + Google API key regex detection verified |
| **M4** | GitHub Actions CI & release workflows, `README.md`, `SECURITY.md`, `WALKTHROUGH.md`, `Cargo.lock`, fmt/clippy/test/release build, `cargo install --path . --locked`, 60s 120x36 perf measurement, secret-scanning remediation | **Done** | Binary installed at `C:\Users\LENOVO\.cargo\bin\aftermath.exe` |

## Verification Results

| Command | Result |
|---|---|
| `cargo fmt --all --check` | Exit 0 |
| `cargo clippy --all-targets --all-features -- -D warnings` | Exit 0 (0 warnings) |
| `cargo test --all-features` | **31 passed, 0 failed, 1 ignored** (26 unit + 5 integration) |
| `cargo test --features docker-tests -- --ignored` | **1 passed, 0 failed** (`docker_itinerary_simple_and_coupled_and_safety_matrix`, `25.25s`) |
| `cargo build --release --locked` | Exit 0 |
| `cargo install --path . --locked --force` | Exit 0 (`C:\Users\LENOVO\.cargo\bin\aftermath.exe`) |
| `cargo build --release --manifest-path fixture/probe/Cargo.toml` | Exit 0 |
| `docker build -t aftermath-fixture:local fixture/` | Exit 0 (`sha256:87d6438e5521e452bc194ff916a4d9785ce3455f05262b0433279e208ffdb599`) |
| Playground `npx tsx --test` (in `playground/`) | **18 passed, 0 failed** |

### Real Docker End-to-End CLI Walkthrough

Executed installed `aftermath.exe` on a fresh temporary Git fixture with isolated `AFTERMATH_*_DIR` and live Linux Docker engine (`29.9.3`):
- `init --fixture` -> real Git repo + draft `aftermath.toml`
- `start --label "itinerary regression" --yes` -> `RECORDING`, initial checkpoint `c01`
- `run --check itinerary` -> **exit `1`** (`CACHE_MISS`, `380ms`)
- Edit `src/cache.rs` (`itin_v2` + `dest`) + comment tweak in `src/routes.rs`
- `checkpoint --label "adjusted cache lookup"` -> `c02 (complete)`
- `run --check itinerary` -> **exit `0`** (`PASS`, `386ms`)
- `stop` -> capture terminated cleanly
- `timeline` -> 6 ordered monotonic events (`#01`–`#06`)
- `investigate latest` -> `[error-path] src/cache.rs`, `[tested-route] src/routes.rs`
- `--json isolate latest --budget 24 --yes` -> **exit `0`**, `evidence: "verified_for_check"`, `candidate_files: ["src/cache.rs"]`, `trials: 11/24`, controls `failing: 2/2 matched`, `passing: 2/2 passed`, `subset: 2/2 passed`, `empty: 2/2 matched`
- `verify latest`, `review latest`, `recall "CACHE_MISS"`, `recover latest --preview`, `export latest --format markdown` -> all succeeded cleanly
- `forget <sid> --yes` -> deleted session and reclaimed 7 unreferenced blobs (820 bytes)

### Docker Container Isolation Note

Running real Docker revealed that Docker Engine rejects `docker cp` into a `--read-only` rootfs and shadows pre-start copies under `--tmpfs /work`. `DockerRunner` now uses an ephemeral container rootfs (removed immediately via Drop guard) with `--pull=never`, `--network=none`, `--cap-drop=ALL`, `--security-opt=no-new-privileges`, `--cpus=1`, `--memory=256m`, `--memory-swap=256m`, `--pids-limit=64`, `--user=65534:65534`, `--tmpfs /tmp:rw,noexec,nosuid,size=64m`, explicit `0755`/`65534:65534` directory headers in the ustar snapshot tar stream, zero host mounts, zero Docker socket, and zero forwarded host secrets. `SECURITY.md` reflects these exact verified flags.

### 60s Idle CPU & Latency Benchmark (`examples/perf_probe.rs`, release, 120x36 `TestBackend`)

- Wall duration: `60.03s` (`1425` frames @ 24 FPS cap)
- Busy render time: `0.468s` (**0.78% of 1 core**, target `< 5%`)
- Input-to-paint latency: **p50 `0.183 ms` | p95 `0.194 ms` | max `5.342 ms`** (target `< 100 ms` p95)
- Caveat: Measures Ratatui layout, scene dot-grid rendering, and `TestBackend` flush; excludes outer terminal emulator rasterization.

## Remaining Notes

- Interactive PTY resize/focus-loss events are covered by unit tests (`TestBackend` + `AppState::handle_key`), not an attached human PTY session.
- Destructive direct recovery apply is intentionally omitted in v0.1 per spec (`recover --preview` / `--export-patch <new-path>` only).
- `playground/` TypeScript `tsc --noEmit` unavailable offline (`node_modules` not installed); `npx tsx --test` passes 18/18.
