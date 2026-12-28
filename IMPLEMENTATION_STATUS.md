# AFTERMATH Implementation Status

Source of truth: [AFTERMATH.md](AFTERMATH.md).

## Milestone Tracker

| Milestone | Scope | Status | Verification |
|---|---|---|---|
| **M0** | Preserve user changes, move browser prototype into `playground/`, retain TS tests/reference code, establish native Rust crate at root, write `IMPLEMENTATION_STATUS.md` | **Done** | 3,317 tracked renames, 0 deletions; `playground/` TS tests 18/18 passed |
| **M1** | Real Git root detection, explicit scope preview, consent/trust store outside repo, SQLite metadata, BLAKE3 app-private blob store, restrictive permissions (Unix `0700`/`0600`, Windows owner-only SID ACL via `icacls`), explicit checkpoints, ordered monotonic events, fixture generator + `/fixture/probe`, Event Horizon & Hourglass, live theme picker | **Done** | `integration_core` verifies restart persistence, stop boundary, duplicate active session rejection, scrub invariance |
| **M2** | Native delta-debugging isolation reducer (`ReplayRunner` trait + `FakeRunner` + hardened `DockerRunner`), simple itinerary, coupled pair, linked units, unrelated compile error, flaky check, timeout, 3-trial budget, cancellation, repeat control cache bypass, `fixture/Dockerfile` + `/fixture/probe` | **Done (Docker tests skipped on host)** | Reducer unit suite passed; `docker_integration` compiled under `--all-features` and explicitly `ignored` because Docker Desktop Linux engine pipe is stopped |
| **M3** | All 10 distinct themes, all TUI screens (Overview, Start, Timeline, Investigate, Isolate, Verify, Recall, Review, Recovery, Export, Theme Picker), 2.4s skippable splash, ambient mode, pause, high contrast, ASCII fallback, `NO_COLOR`, terminal panic/Drop guard, conflict-aware recovery preview, sanitised JSON/Markdown export, retention expiry & reviewed `forget` | **Done** | All 10 scenes deterministic & distinct; rendered at 136x42, 80x24, 56x20, 40x15; secret sentinel absent from blobs, DB, exports, TUI buffer |
| **M4** | GitHub Actions CI & release workflows, `README.md`, `SECURITY.md`, `WALKTHROUGH.md`, `Cargo.lock`, fmt/clippy/test/release build, 60s 120x36 perf measurement | **Done** | Clean `fmt`, `clippy -D warnings`, `cargo test --all-features`, `cargo build --release --locked` |

## Pre-Migration Audit (Baseline)

| Check | Result |
|---|---|
| `rustc --version` | `rustc 1.100.1 (20ddd0171 2026-11-25)` |
| `cargo --version` | `cargo 1.100.1 (3acc79c0c 2026-11-05)` |
| `git --version` | `git version 2.56.0.windows.2` |
| `docker --version` | `Docker version 29.9.3, build 5457199` (CLI installed) |
| `docker info` | Daemon unavailable (`npipe:////./pipe/dockerDesktopLinuxEngine` not found; WSL `docker-desktop` Stopped) |
| `node --version` | `v26.13.1` / `npm 11.20.0` |
| Rust crate before migration | None |
| Browser prototype tests (`npx tsx --test`) | 18/18 passed (before and after M0 move to `playground/`) |
| Browser prototype `tsc --noEmit` | Unavailable offline (`node_modules` not installed) |
| User files preserved | `AFTERMATH.md` at root; `public/plugins/` (3,291 files) cleanly `git mv`'d to `playground/public/plugins/` |

## Verification Results (Post-Migration)

| Command | Result |
|---|---|
| `cargo fmt --all --check` | Exit 0 |
| `cargo clippy --all-targets --all-features -- -D warnings` | Exit 0 (0 warnings) |
| `cargo test --all-features` | **31 passed, 0 failed, 1 ignored** (26 unit + 5 integration; `docker_integration` ignored) |
| `cargo build --release --locked` | Exit 0 (`target/release/aftermath.exe`) |
| `cargo build --release --manifest-path fixture/probe/Cargo.toml` | Exit 0 |
| Playground `npx tsx --test` (in `playground/`) | **18 passed, 0 failed** |
| Real Docker integration (`cargo test --features docker-tests -- --ignored`) | **Skipped** — Docker Desktop Linux engine pipe stopped on this Windows host; `aftermath-fixture:local` image not built on host |

### Release Binary Smoke Test

Executed `target/release/aftermath.exe` against a fresh temporary Git fixture with isolated `AFTERMATH_*_DIR`:
- `init --fixture` -> created Git repo + draft `aftermath.toml`
- `--json start --label "smoke test" --yes` -> `RECORDING`, initial checkpoint captured
- `checkpoint --label "after comment"` -> `c02 (complete)`
- `run --check itinerary` -> exit **3** (`Local trusted image aftermath-fixture:local is not available`; refused unisolated host fallback)
- `isolate latest --budget 24 --yes` -> exit **3** (`No failing check run found to isolate`)
- `stop` -> capture terminated cleanly
- `--json timeline latest` -> 2 checkpoints, 4 monotonic ordered events
- `--json review latest` -> `src/routes.rs` delta detected
- `--json recover latest --preview` -> `src/routes.rs=clean`
- `--json export latest --format json` -> `schema: 1`
- `--json theme list` -> 10 themes; `theme set hourglass` persisted `hourglass`
- `forget <sid> --yes` -> session deleted, 6 unreferenced blobs (613 bytes) reclaimed

### 60s Idle CPU & Latency Benchmark (`examples/perf_probe.rs`, release, 120x36 `TestBackend`)

- Wall duration: `60.03s` (`1425` frames @ 24 FPS cap)
- Busy render time: `0.468s` (**0.78% of 1 core**, spec target `< 5%`)
- Input-to-paint latency: **p50 `0.183 ms` | p95 `0.194 ms` | max `5.342 ms`** (spec target `< 100 ms` p95)
- Caveat: Measures Ratatui layout, scene dot-grid rendering, and `TestBackend` buffer flush; excludes outer terminal emulator rasterization.

## Remaining Limitations

- Real container replay end-to-end execution (`docker build -t aftermath-fixture:local fixture/` + `cargo test --features docker-tests -- --ignored`) was **not executed** here because Docker Desktop's Linux engine daemon is stopped. CI workflow `.github/workflows/ci.yml` includes the `docker-replay-linux` job on `ubuntu-latest`.
- Interactive terminal emulator rasterization and real PTY focus-loss/resize signals were exercised via unit tests (`TestBackend` and `AppState::handle_key`) rather than an attached interactive human PTY.
- Destructive direct recovery apply is intentionally omitted in v0.1 per spec (`recover --preview` + `--export-patch <new-path>` only).
- `aftermath` v0.1 targets Linux first for verified container replay; Windows/macOS support timeline, capture, persistence, review, recall, recovery preview, export, and all 10 native themes.
