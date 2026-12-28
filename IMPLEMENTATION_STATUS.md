# AFTERMATH Implementation Status

Source of truth: [AFTERMATH.md](AFTERMATH.md).

## Pre-Migration Audit (Baseline)

Recorded on Windows host before M0 restructuring:

| Check | Result |
|---|---|
| `rustc --version` | `rustc 1.100.1 (20ddd0171 2026-11-25)` |
| `cargo --version` | `cargo 1.100.1 (3acc79c0c 2026-11-05)` |
| `git --version` | `git version 2.56.0.windows.2` |
| `docker --version` | `Docker version 29.9.3, build 5457199` (CLI installed) |
| `docker info` | Daemon unavailable (`npipe:////./pipe/dockerDesktopLinuxEngine` not found; WSL `docker-desktop` Stopped) |
| `node --version` | `v26.13.1` / `npm 11.20.0` |
| Rust crate before migration | None (no `Cargo.toml` existed at root) |
| Browser prototype tests (`npx tsx --test`) | **18/18 passed** (`policy.test.ts`, `reducer.test.ts`, `scenes.test.ts`) |
| Browser prototype `tsc --noEmit` | Unavailable offline (`node_modules` not installed) |
| Untracked user files preserved | `AFTERMATH.md`, `public/plugins/` (moved to `playground/public/plugins/` without deletion) |

### Prototype Feature Classification (Pre-Migration)

| Area | Pre-migration state | Notes |
|---|---|---|
| Browser UI (`playground/src/App.tsx`, components) | Simulated prototype | Retained in `playground/` as reference only |
| Isolation reducer (`playground/src/engine/reducer.ts`) | Implemented (simulated runner) | Ported to native Rust `src/reduce.rs` |
| Policy/redaction/recovery (`playground/src/engine/policy.ts`) | Implemented (in-memory) | Ported & hardened in native Rust `src/capture.rs`, `src/recover.rs`, `src/config.rs` |
| Fixture scenarios (`playground/src/engine/fixtures.ts`) | Reference data | Ported into Rust tests + real Git fixture generator |
| 10 Braille/ASCII scenes (`playground/src/scenes/`) | Implemented (JS) | Ported to deterministic native Rust `src/scenes/` |
| Native `aftermath` CLI | Missing | Implemented in Rust (`src/cli.rs`, `src/main.rs`) |
| Real Git capture & SQLite store | Missing | Implemented in Rust (`src/session.rs`, `src/capture.rs`, `src/store.rs`, `src/blobs.rs`) |
| BLAKE3 content-addressed blob store | Missing | Implemented in Rust (`src/blobs.rs`) |
| Real restricted Docker replay | Missing | Implemented in Rust (`src/replay/docker.rs`, `fixture/probe`) |
| Native Ratatui/Crossterm TUI | Missing | Implemented in Rust (`src/ui/`) |

## Milestone Tracker

| Milestone | Scope | Status | Acceptance Criteria |
|---|---|---|---|
| **M0** | Preserve user changes, move browser app into `playground/`, retain TS tests/reference code, establish Rust root crate, write `IMPLEMENTATION_STATUS.md` | Done | Browser prototype isolated in `playground/`; `public/plugins/` preserved; baseline TS test results recorded |
| **M1** | Real Git root detection, consent/trust store outside repo, SQLite metadata, BLAKE3 app-private blob store, explicit checkpoints, ordered events, fixture generator + `/fixture/probe`, Event Horizon & Hourglass themes, live theme picker | In Progress | Session persists across restart; timeline scrubbing leaves Git status & file digests unchanged; capture exclusions enforced |
| **M2** | Native delta-debugging isolation reducer (fake & restricted Docker runner trait), all scenarios (simple, coupled pair, unrelated compile error, flaky, timeout, 3-trial budget, cancellation), repeat control cache bypass | Pending | Fake runner suite passes all invariants; real Docker runner enforces `--network=none`, no mounts, no Docker socket, CPU/mem/pids/timeout, immutable image ID; Docker tests report executed or skipped accurately |
| **M3** | Remaining 8 themes (10 total distinct geometry), all TUI screens (Start, Timeline, Investigate, Isolate, Verify, Recall, Review, Recovery, Export, Theme Picker), 2.4s skippable splash, ambient mode, NO_COLOR, conflict-aware recovery preview, sanitised JSON/Markdown export, retention & reviewed `forget` | Pending | All 10 themes deterministic & distinct at 136x42, 80x24, 56x20; secret sentinel absent from blobs/logs/indexes/UI/exports; Stop terminates capture; JSON output ANSI-free; terminal guard restores on error/panic |
| **M4** | CI workflows, release packaging, docs (prerequisites, storage, security boundaries, platforms, deletion, walkthrough), `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-features`, `cargo build --release`, idle CPU & p95 input-to-paint measurements | Pending | Clean fmt/clippy/test/release build; real measurements recorded; Docker integration status explicitly reported |

## Known Environment Constraints

- Real Docker integration tests require a running Docker daemon with a Linux engine (`aftermath-fixture:local`). On this Windows host, Docker Desktop is installed (`29.9.3`) but the Linux engine daemon pipe is currently stopped. Unisolated host fallback is strictly forbidden.
- POSIX restrictive permission modes (`0700`/`0600`) apply on Unix; on Windows, owner-only ACLs / restrictive attribute checks are applied and documented accurately.
