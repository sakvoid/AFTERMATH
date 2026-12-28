# AFTERMATH

Reconstruct a debugging session, isolate a change, and verify a fix against a specific failure.

Local-first, opt-in native Rust terminal application (`aftermath`). No browser, Node.js, web server, cloud service, or AI API required.

Source specification: [AFTERMATH.md](AFTERMATH.md). Implementation progress: [IMPLEMENTATION_STATUS.md](IMPLEMENTATION_STATUS.md).

## Prerequisites

- Rust stable (`cargo`, `rustc`) for building from source
- Git CLI (`git`)
- Docker with a **Linux container engine** for verified isolated replay (optional for timeline, review, recall, recovery preview, and export)

## Installation

From this repository:

```sh
cargo install --path . --locked
```

Build the local fixture image for container replay:

```sh
docker build -t aftermath-fixture:local fixture/
```

## Quick Start / Fixture Walkthrough

See [WALKTHROUGH.md](WALKTHROUGH.md) for the complete guided flow.

```sh
aftermath init --fixture /tmp/aftermath-demo
cd /tmp/aftermath-demo
aftermath start --label "itinerary regression" --yes
aftermath run --check itinerary          # expects exit 1 (CACHE_MISS)
# Edit src/cache.rs (itin_v1 -> itin_v2, add dest) + harmless comment in src/routes.rs
aftermath checkpoint --label "adjusted cache lookup"
aftermath run --check itinerary          # expects exit 0
aftermath stop
aftermath timeline
aftermath investigate latest
aftermath isolate latest --budget 24 --yes
aftermath verify latest
aftermath review latest
aftermath recall "CACHE_MISS"
aftermath recover latest --preview
aftermath export latest --format markdown
```

Launch the interactive native TUI:

```sh
aftermath
```

Without a TTY, bare `aftermath` prints help. With `--json`, commands emit a single versioned JSON value with no ANSI sequences.

## Themes

All ten distinct procedural themes render natively using deterministic 2x4 Braille sampling with an ASCII density fallback:

`event-horizon` (default), `supernova`, `andromeda`, `eclipse`, `singularity`, `hourglass`, `saturn`, `clockwork`, `butterfly`, `nebula`.

```sh
aftermath theme list
aftermath theme preview hourglass
aftermath theme set hourglass
aftermath ambient --theme hourglass
aftermath --no-splash --reduced-motion
```

## Storage Locations

Resolved via OS-native user directories (`directories::ProjectDirs`), outside the monitored Git repo:

- Appearance preferences: `<config_dir>/aftermath/appearance.toml`
- Splash completion state: `<state_dir>/aftermath/state.toml`
- SQLite metadata & recall index: `<data_dir>/aftermath/aftermath.db`
- Trust store (consent outside repo): `<data_dir>/aftermath/trust.toml`
- BLAKE3 content-addressed blobs: `<data_dir>/aftermath/blobs/`

Overrides for isolated environments: `AFTERMATH_CONFIG_DIR`, `AFTERMATH_DATA_DIR`, `AFTERMATH_STATE_DIR`.

## Evidence Vocabulary

| Label | Meaning |
|---|---|
| `observed` | Event recorded with timestamp and scope. No causal claim. |
| `candidate` | Change between comparable runs, ranked with explanations (no fabricated confidence numbers). |
| `reproduced` | Clean replays of failing and passing snapshots matched expected outcomes. |
| `verified_for_check` | Repeated fresh runs passed with subset applied; empty control restored original failure. |
| `inconclusive` | Missing inputs, unrelated failure signature, timeout, flaky result, cancellation, or exhausted budget. |

## Supported Platforms

- **Linux**: Primary target for verified restricted container replay (`docker-restricted`).
- **macOS / Windows**: Native CLI, TUI, Git capture, SQLite persistence, recall, review, recovery preview, export, and fake-runner unit tests. Verified container replay requires a Linux Docker engine; unisolated host fallback is strictly disabled.

## Security Boundaries & Deletion

See [SECURITY.md](SECURITY.md) for capture exclusions, secret redaction limits, container hardening flags, and reviewed session deletion (`aftermath forget <session-id>`).

## Optional Browser Playground

The original React + TypeScript prototype is preserved in [`playground/`](playground/) as an **optional simulation reference only**. It is not required to build, run, or test the native `aftermath` binary.

## Exit Codes

| Code | Meaning |
|---|---|
| `0` | Success / passing check / verified replay |
| `1` | Failing check |
| `2` | Invalid input |
| `3` | Incomplete evidence or unsupported replay |
| `4` | Runner or storage error |
| `130` | Cancellation after cleanup |

## License

Proposed Apache-2.0 (see `Cargo.toml`).
