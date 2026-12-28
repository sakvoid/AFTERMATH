# AFTERMATH

**Reconstruct a debugging session, isolate a change and verify a fix against a specific failure.**

Product requirements · Terminal application · Draft 1.0 · Proposed Apache-2.0 license

> **Start here.** Put this document at the root of a new repository. Give a coding agent the instruction below, or follow the same sequence yourself. All commands, examples and acceptance criteria describe the intended build. Example output is fixture data.

> Build AFTERMATH in Rust from this specification. Inspect the repository first and preserve existing user work. Implement the first milestone end to end. Start with a temporary Git fixture and explicit checkpoints. Reproduce one failing check and one passing check before attempting automated isolation. Keep the user’s working tree untouched. Run formatting, lint and tests, then show the exact demo command and remaining milestones. Continue in milestone order. Keep unfinished product actions hidden or visibly unavailable. Never report a simulated result as a real operation.

## 1. The first useful result

A developer spends an hour changing files, switching Python environments and retrying a failing test. Eventually it passes. They need to know which edit mattered, what evidence supports that answer and how to explain it to a teammate.

**Product promise** — Given two recorded states and a repeatable check, show what changed, whether the original failure can be reproduced, and whether a smaller set of changes passes the same check. Keep uncertainty visible. AFTERMATH is local and opt-in. It must remain useful without an AI model, an account or an always-running shell hook.

| Release | Scope |
|---|---|
| First slice | Explicit session, bounded checkpoint pair, manually invoked checks, timeline, Event Horizon and Hourglass themes, repeatable fixture replay. |
| 0.1 | All ten themes, candidate ranking, bounded file-level isolation, reviewed verification, local recall, session review, sanitised export and a recovery patch preview. |
| Later | Optional file watcher, shell adapters, hunk-level isolation, controlled runtime matrices, approved patch application and richer cross-project search. |

Design for developers working manually or with an AI coding agent. Track changes within the selected root and time window. A change occurring during an agent session does not establish who authored it.

## 2. The visual brief • Event Horizon

Use a quiet star field and a mathematically drawn black hole as the primary illustration. A tilted lavender accretion disk crosses a perfectly dark centre. A faint arc of bent light rises above it. The timeline and evidence occupy the crisp, stationary right pane.

| Region at 136×42 | Content |
|---|---|
| Header | Small orbital mark, AFTERMATH, project alias and explicit IDLE, RECORDING or REPLAYING state. While recording always show a Stop action. |
| Left 46% | Ellipse centred near 48% of the art width, 48% of its height. Keep generous negative space around an opaque central silhouette. |
| Right pane | Start session, Investigate, Timeline, Recall, Review and Recovery. Show the last recorded check and its evidence label below the menu. |
| Timeline | Collapse artwork to a small orbit. Place timestamp, event, check status and short summary on the left. Put evidence, candidate diff and next test on the right. |
| Footer | Session ID, current checkpoint, replay budget and context keys. Suppress decorative animation behind logs or code. |

Palette roles — black `#08090F`, disk `#B4A1FF`, deep violet `#8264DA`, inner highlight `#E4D9FF`, verified gold `#E8C585`, failure `#FA788B`, text `#D8D9F2`, supporting text `#969DBB`.

### Orbit, lens and splash

1. Generate stable stars and 3–5 concentric particle bands on a 2×4 dot grid. Use a central radius `R` near 16% of the smaller dot dimension. Sample disk radii from `1.22R` to `2.75R`. Use a soft density peak near the inner edge. Clip to the panel.
2. For each point let `angle = phase + clock × speed × (R/r)^1.5`. Project `x=r cos(angle)`, `y=0.28r sin(angle)`. Rotate the projected pair by about −12°. The far edge bends upward near the centre. Use a dim mirror arc below. Paint stars, far disk, dark silhouette, near disk and a fine rim in that order. This is stylised lensing.
3. Keep distant stars nearly still. A recording session speeds up the disk slightly. Failure produces one muted rose ring. During isolation, dim discarded candidates only when a replay result arrives. Emit a gold ring and connect four stars only on a verified replay. Uncertain findings remain lavender.
4. Scrubbing left decreases the scene clock smoothly. Scrubbing right increases it. Clamp changes at session endpoints. Moving the cursor is read-only and must never revert files, re-execute a command or change history.
5. Splash lasts 2.4 seconds. Stars appear over the first 0.5 s, bend inward until 1.1 s and form a disk by 1.6 s. Rewind briefly until 2.0 s. Reveal the wordmark and dock the scene by 2.4 s. Each alternate scene uses its own opening gesture and the same final handoff.

### Ten built-in themes

| ID | Artwork, palette and reveal | Backward scrub / verification |
|---|---|---|
| `event-horizon` · default | Lavender black hole forms from starlight | Orbit reverses / golden ring. |
| `supernova` | A rose and amber star expels a soft expanding shell | Dust converges / bright core settles. |
| `andromeda` | Four indigo spiral arms turn into view | Arms unwind / core glows. |
| `eclipse` | A dark disc crosses a pearl sun | Shadow retreats / corona completes. |
| `singularity` | Silver orbital geometry draws on black | Lines retract / paths align. |
| `hourglass` | Honey-coloured sand begins to fall between glass bulbs | Sand climbs / final grain lands. |
| `saturn` | Bronze planet emerges behind icy rings | Rings reverse / orbit closes. |
| `clockwork` | Brass escapement and two meshing gears begin to tick | Gears reverse / pointers align. |
| `butterfly` | Blue fragments assemble into twin wings | Fragments return / wings open. |
| `nebula` | Teal and violet gas clouds bloom around stars | Clouds contract / constellation appears. |

## 3. Workflow, screens and commands

All examples assume the same registered Git root. `start` records a scope and first snapshot, then exits in CLI mode. The initial release captures only explicit checkpoints and wrapped check runs. It does not silently observe commands typed in unrelated shells.

```sh
aftermath init
aftermath start --label "itinerary regression"
aftermath run --check itinerary
aftermath checkpoint --label "adjusted cache lookup"
aftermath run --check itinerary
aftermath stop
aftermath timeline
aftermath investigate latest
aftermath isolate latest --budget 24
aftermath verify latest
aftermath review latest
aftermath recall "cache miss"
aftermath recover latest --preview
aftermath export latest --format markdown
```

| View | User action and output |
|---|---|
| Start | Show exact included paths, exclusions, storage cap, capture mode, project alias and the check to run. Obtain consent. A second session in the same root must be refused. |
| Timeline | Up/down selects events, left/right scrubs checkpoints, Enter opens the diff, `f` filters failures. Display local time plus a monotonic sequence number. Never rely on wall-clock ordering alone. |
| Investigate | Choose a matched fail/pass pair, see the error fingerprint, changed files, runtime facts, missing evidence and ranked candidates. Show the reason for each rank. |
| Isolate | Review selected checks, files, clean runner, expected cost and trial budget. Confirm before execution. Show completed trials and time left. Esc cancels safely. |
| Verify | Show both replay results, repeated checks and confounders. Link the verdict to the exact check and candidate set. |
| Recall | Search locally by sanitised error tokens, project, runtime and verified outcome. Show the earlier context and date. Never execute an old command from a search result. |
| Review | Show per-session file changes and comparable test outcomes. Distinguish newly failing, recovered, unchanged and untested. Label a change as observed during the session unless explicit provenance exists. |
| Recovery | Preview an inverse patch for selected captured text files. Export the reviewed patch in 0.1. No direct overwrite. |
| Export | Preview what a teammate will see. Include trial evidence, remaining unknowns and a small reproduction procedure. Omit source content by default. |

### First project configuration

```toml
version = 1
include = ["src/**", "tests/**", "Cargo.toml", "Cargo.lock"]
max_file_kib = 256
max_session_mib = 64
retention_days = 14
capture_output = "summary"

[checks.itinerary]
argv = ["/fixture/probe", "itinerary"]
cwd = "."
timeout_s = 15
runner_image = "aftermath-fixture:local"
expected_exit = 0
failure_marker = "CACHE_MISS"

[replay]
max_trials = 24
max_seconds = 180
repeats = 2
network = "none"
```

`init` writes a draft only with consent and refuses to overwrite an existing file. Store trust decisions outside the repo. Re-review the literal command, working directory, image ID, capture paths and runner policy when they change. A cloned configuration is data, never automatic permission to execute. The sample fixture provides the probe binary inside a local prebuilt image. Missing image means review-only mode until the user supplies it.

## 4. Evidence model and isolation algorithm

### Define the incident first

A checkpoint is a bounded set of approved text file contents and metadata, plus the check definition and runtime fingerprint. A run is a check against one immutable checkpoint. A failure is a non-passing check with a specific signature. Find the next successful run with the same check definition. Show the most recent earlier success separately if available. If no matching recovery exists, show the open incident and avoid claiming a fix.

| Evidence label | Required observations |
|---|---|
| Observed | Event recorded with a timestamp and scope. No causal claim. |
| Candidate | A change between comparable runs. Rank exact error-path matches, declared dependencies and changes touching the tested route ahead of mere proximity. |
| Reproduced | Clean replays of the failing input give the original failure signature and the reference passing input passes. |
| Verified for this check | Repeated fresh runs pass with the proposed subset applied to the failing snapshot. Removing that subset from the constructed passing state restores the original failure. Retain controls and limitations. |
| Inconclusive | Missing files, unsupported runtime change, inconsistent results, unrelated failure, timeout or insufficient trials. Explain what remains unknown. |

Rankings are explanations, never invented numerical confidence. For a working-directory mismatch show the recorded before and after paths as evidence. If the runner cannot reproduce that environment difference, retain a candidate label.

### Trial procedure

1. Freeze failing snapshot F and passing snapshot P. Resolve the image ID once. Check that the command, policy and available inputs are comparable. Define change units as whole-file additions, removals or replacements. Treat a rename as a linked unit. Group pieces that must move together.
2. Recreate both states in separate clean disposable runners. Repeat each twice. F must fail with the original exit/marker pair, and P must pass. Otherwise stop with a reason. Reserve enough trials for final controls before reducing.
3. Start with all units Δ. In stable path order, try removing chunks from the passing set. Apply remaining units onto F in a clean runner. Keep a reduction only when it still passes. If no chunk can be removed, make the chunks smaller. A timeout, new error signature or broken harness is unknown, not proof a change is required.
4. Repeat the proposed subset on F twice in fresh runners. Test the empty control again. When affordable test removal of each remaining unit to support a “one-change minimal” label. Only use that label when every such removal gives the original failure. This is a local result. Do not claim the globally smallest fix or a unique explanation.
5. Count every execution, including controls, against the total trial and wall-clock budget. Cache deterministic shrinking trials by image, check and input digest. Required repeat controls bypass the cache. Budget exhaustion before verification means inconclusive. Report the best tested set separately.
6. Never write trial files into the user’s working tree. For the first release use a fresh, restricted Linux container per trial, populated only from the approved snapshot. No host mounts, no network, no Docker socket inside, no host secrets, no extra privileges. Apply CPU, memory, process and time bounds. Use only trusted local images. Refuse fallback to unisolated host execution. Record and clean up only owned resources.

### Example incident report

```json
{
  "schema": 1,
  "incident": "i042",
  "check": "itinerary",
  "from": "c04",
  "to": "c08",
  "evidence": "verified_for_check",
  "failure": {"exit": 1, "marker": "CACHE_MISS"},
  "candidate_files": ["src/cache.rs"],
  "trials": {"used": 13, "limit": 24},
  "controls": {"failing": "2/2 matched", "passing": "2/2 passed", "subset": "2/2 passed", "empty": "2/2 matched"},
  "limits": ["Only the itinerary check was replayed."]
}
```

The export should say “The cache change passed the itinerary check in two fresh runs. The empty control failed twice with CACHE_MISS.” Avoid attributing a passing check to a universal fix.

## 5. Capture boundaries, storage and recovery

- Default to a preview of explicitly included, tracked UTF-8 text under the chosen root. Refuse traversal, symlinks, devices, hidden credential stores, .env files, keys, generated outputs, ignored files and binaries. Sensitive exclusions override includes. Skip suspected secret-bearing content and mark coverage incomplete. Sanitisation can miss secrets, so never promise perfect detection.
- Never record keystrokes, clipboard contents, general shell history, raw environment values or full stdout by default. Record approved variable names/presence, runtime version facts, normalised relative paths, exit codes, durations, short allowlisted markers and summary counts. A skipped essential file blocks any replay claim that depends on it.
- Store checkpoint blobs with content addressing in an app-private per-user directory outside the repo, with restrictive permissions. Document that local source copies are sensitive. Refuse content capture if protections cannot be set. Track a byte budget before each capture. On overflow stop capturing contents and clearly mark that checkpoint incomplete.
- Keep a visible Stop action. Expire local sessions after 14 days by default. Provide `aftermath forget <session-id>` with a reviewed list of affected records. Drop unreferenced blobs, indexes and temporary artifacts. Explain that exported files and system backups are outside the app’s control.
- For recovery compute the inverse change between selected approved checkpoints. Verify the live path still matches the post-change digest. If it differs show a three-way conflict and refuse automatic replacement. Preview patch text locally. Export only to a new destination after review. Later direct apply must take a fresh backup and require per-file confirmation.

| Module | Responsibility |
|---|---|
| `src/session.rs`, `src/capture.rs` | Root identity, scoped snapshots, content policy, ordered events and stop boundary. |
| `src/incident.rs`, `src/rank.rs` | Pair runs, normalise signatures, explain rankings and identify confounders. |
| `src/replay/`, `src/reduce.rs` | Fake and container runners, immutable trial construction, repeat checks, budget and cancellation. |
| `src/store.rs`, `src/blobs.rs` | SQLite metadata, content-addressed files, retention, missing blob detection and cleanup. |
| `src/review.rs`, `src/export.rs`, `src/recover.rs` | Comparison, redacted reports and conflict-aware patch preview. |
| `src/ui/`, `src/scenes/` | Screens, theme state, timeline clock, disk projection and alternative scenes. |

Persist `sessions(id, root_id, mode, state, started_at)`, `events(session_id, seq, time, kind, summary)`, `checkpoints(id, session_id, manifest_digest, completeness)`, `entries(checkpoint_id, path, blob_id, mode)`, `runs(id, checkpoint_id, check_digest, image_id, verdict, signature)`, `incidents(id, failed_run, recovered_run, evidence)` and `trials(id, incident_id, input_digest, outcome, duration_ms)`. Keep raw text out of search indexes. A crash marks a running trial interrupted, then reconciles owned resources before any retry.

**Exit contract** — 0 for successful queries or a passing check/verified replay, 1 for a failing check, 2 for invalid input, 3 for incomplete evidence or unsupported replay, 4 for runner or storage errors, 130 for cancellation after cleanup. With `--json`, return a single versioned value and keep progress off stdout.

## 6. Theme switching and terminal behaviour

The selected theme owns the illustration, palette, splash and transitions. The application owns data, focus and jobs. Every scene in this document is a selectable release requirement. Bundle all of them locally. A colour swap alone does not qualify as another scene.

### Interaction contract

| Gesture | Result |
|---|---|
| `t` | Open a searchable theme picker from any non-text screen, including progress views. In a text field use the command palette. Suspend confirmation input beneath the picker. |
| Up/down or `j` / `k` | Preview each scene live in the same viewport. Show its name, position, motion setting and a marker for the saved theme. Never restart a job. |
| Enter / Esc | Save and return, or cancel and restore the previous appearance. Restore selection, scroll and focus in both cases. Consume the key so it never triggers an action underneath. |
| `a` / `p` | Toggle full-screen ambient art / freeze decorative movement. Keep job status visible while running. Esc restores the last view. |
| Tab / Shift+Tab, `/`, Ctrl+P, `?` | Cycle panes, search, open the command palette, show contextual help. Enter opens the focused item. |
| `q` / Ctrl+C | Leave an idle screen or request cancellation of an active operation. Finish safe cleanup and report any unfinished work. |

A theme selection persists per application. Do not force users to change all three together. The theme picker also offers **Replay splash**, **Reduce motion**, **ASCII only**, **High contrast** and **Hide artwork**. Let users combine any theme with any of those preferences. Display a small checkmark plus the word “Saved” after a successful write.

```sh
aftermath theme list
aftermath theme preview hourglass
aftermath theme set hourglass
aftermath --theme event-horizon
aftermath ambient --theme hourglass
aftermath --no-splash --reduced-motion
```

`theme preview` runs a temporary scene and exits without writing. `theme set` validates the exact ID and saves it. A one-run override precedes saved preferences, then built-ins. If a saved ID is missing, use `event-horizon` for this run and show a warning without replacing the file. Reject unknown explicit IDs with an actionable error. Use a per-user config directory resolved through the OS. Keep appearance in `aftermath/appearance.toml` relative to that directory.

```toml
version = 1
theme = "event-horizon"
splash = "first-launch" # first-launch | always | never
motion = "full"         # full | reduced | off
glyphs = "auto"         # auto | braille | ascii
art = true
high_contrast = false
fps = 24
seed = 331
```

Commit via a temporary sibling file and atomic replacement. Preserve unrelated keys. Detect concurrent edits before replacing. On a read-only config directory, retain the session choice and label it “Session only”. Never save a preview on exit. Keep splash completion in local state, separate from the appearance file.

### Rendering contract

- Use Rust, Ratatui, Crossterm and Clap. Keep the renderer inside this repo. Use serde and TOML for configuration, SQLite for durable product state and a bounded channel for worker events. Pick compatible stable dependencies at implementation time and commit the application lockfile. This project must build without a sibling repo or a mandatory KINU dependency.
- Implement `Scene::draw(area, time, seed, signals, buffer)` as a deterministic operation with a read-only projection of product state. The renderer receives no secrets, log contents or filesystem handles. Fixed seed and timestamp produce a reproducible frame. Map a 2×4 sample grid per character to Braille dot bits, use the brightest sample for foreground and provide an ASCII density ramp. Measure character width. Keep the last column safe from auto-wrap.
- Paint background, art, content, status, then modal. Clip each layer to its rectangle. Use a monotonic clock, cap at 24 FPS, skip late frames and redraw on input immediately. Stop animation when unfocused where supported. Reduced motion uses one still plus discrete status changes. Motion off skips splash and timed effects entirely.
- Wide at 110×36 or larger gives the scene about 46% of the width. At 78×24 and up, compress art and shorten labels. Below either threshold the task fills the screen and the picker offers full-screen art preview. Below 56×20 show compact text and resize guidance. Resizing must preserve the selected item, open modal and running job.
- The first interactive launch plays the chosen splash. Any key skips and is consumed. Later launches open directly unless configured otherwise. Explicit task commands, pipes and JSON output never play a splash. For a bare command without a TTY, print help. Respect `NO_COLOR`, map palettes to 256/16 colours and pair all status colours with words. No mandatory custom fonts, media files, AI or network access for the interface.
- Use a terminal guard to restore cursor, alternate screen and input mode after normal exit, worker errors and panic. Never render raw control sequences from paths, commands or tool output. Escape terminal controls and strip embedded OSC/CSI before display.
- Keep action status textual even with hidden art. A frozen animation cannot freeze the job. Background workers own side effects. No render tick may scan, execute a command or write a file.

### Shared UI acceptance tests

1. Select every listed ID while a fake job advances. Check that the job ID remains constant and completion is shown even with the picker open. Cancel returns to the prior theme. Confirm survives restart. Changing one app leaves the others untouched.
2. Snapshot every scene at fixed times in 136×42, 80×24 and 56×20. Test focus, long paths, missing glyphs, `NO_COLOR`, reduced motion and resize while a dialog is open. Verify no artwork overwrites actionable text.
3. Replay the splash, skip it with Enter and prove no menu action fires. Test invalid config, failed save and concurrent changes. Capture stdout of each JSON command and parse it as a single JSON value with no ANSI bytes.
4. On a documented reference machine measure a 60-second idle run. Target under 5% of one CPU core at 120×36 and under 100 ms input-to-paint at p95. If over budget, lower decorative frame rate before dropping input. Record actual measurements in the release notes.

## 7. Build order and release tests

**M1 — Prove the timeline.** In an empty repository run `cargo init --bin --name aftermath`. Add a tiny Git fixture, a local image recipe with a deterministic probe, a fixture setup command and an explicit scope preview. The probe reads a cache-key constant in the fixture and reports CACHE_MISS for the wrong value. Record failure, change that key plus an irrelevant comment in a second file, then record success. Open `aftermath timeline`. Verify ordered events and clean replays of both inputs. Implement Event Horizon, Hourglass and the live picker.

**M2 — Prove isolation.** Implement the reducer against a fake runner first. Then run the same matrix with the local image. Confirm only the cache file remains for the simple fixture. Add a two-file dependency pair that must change together, an unrelated compilation failure, a flaky test, a timeout and a 3-trial budget. The last three must never return verified. A different failure signature must not establish necessity.

**M3 — Make the evidence usable.** Add review, local recall, report preview, recovery conflict handling, retention and all eight remaining themes. Insert a synthetic secret sentinel into an excluded file, error text and a private variable. Assert it is absent from blobs, logs, indexes, rendered output and exports. Verify Stop ends capture. Scrubbing back and forth must leave Git status and file digests unchanged.

**M4 — Release.** Run `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test`. Separate engine integration from portable UI tests. Publish a guided fixture walkthrough, a description of what gets stored, the evidence vocabulary and deletion instructions. Target Linux for verified container replay first. Other supported systems may offer the timeline, search and report viewer while showing unavailable replay capabilities.

### Later work

- Add `aftermath watch` only with explicit scopes, a persistent recording indicator and a hard stop. Record event gaps and overflow. Do not infer authorship from timing.
- Split safe text files into patch hunks after file-level isolation is reliable. Group or reject conflicting edits and rerun controls.
- Add opt-in comparisons between recorded runtimes only with approved, locally available environments. Show both the common check and the changed factor.
- Allow a local explanation model to summarise existing evidence. It cannot grant a verified label, run a command, bypass policy or send source elsewhere.

**Implementation references** — [Git status formats](https://git-scm.com/docs/git-status), [Docker network isolation](https://docs.docker.com/engine/network/drivers/none/), [Docker Engine security](https://docs.docker.com/engine/security/), [Ratatui rendering](https://www.ratatui.rs/concepts/rendering/).
