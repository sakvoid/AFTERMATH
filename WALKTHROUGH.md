# Guided Fixture Walkthrough

## 1. Build AFTERMATH and the local fixture image

```sh
cargo build --release --locked
cargo install --path . --locked
docker build -t aftermath-fixture:local fixture/
```

## 2. Create a real temporary Git fixture repository

```sh
aftermath init --fixture /tmp/aftermath-itinerary
cd /tmp/aftermath-itinerary
```

This creates a real Git repository with:
- `src/cache.rs` (bug: `itin_v1` prefix and missing destination in `key_for_route`)
- `src/routes.rs` (harmless helper file)
- `tests/itinerary.rs`, `Cargo.toml`, `Cargo.lock`, `.gitignore`, and draft `aftermath.toml`

## 3. Start recording and capture the failing run

```sh
aftermath start --label "itinerary regression"
aftermath run --check itinerary
```

Expected: `FAIL`, exit `1`, marker `CACHE_MISS`.

## 4. Make the fix plus an unrelated comment edit

Update `src/cache.rs`:
```rust
pub const CACHE_KEY_PREFIX: &str = "itin_v2";

pub fn key_for_route(origin: &str, dest: &str) -> String {
    format!("{}:{}:{}", CACHE_KEY_PREFIX, origin, dest)
}
```

Add an unrelated comment line to `src/routes.rs`.

## 5. Checkpoint, pass, and stop capture

```sh
aftermath checkpoint --label "adjusted cache lookup"
aftermath run --check itinerary
aftermath stop
```

Expected: `PASS`, exit `0`.

## 6. Investigate, isolate, verify, review, and export

```sh
aftermath timeline
aftermath investigate latest
aftermath isolate latest --budget 24
aftermath verify latest
aftermath review latest
aftermath recall "CACHE_MISS"
aftermath recover latest --preview
aftermath export latest --format markdown
aftermath --json export latest --format json
```

Expected outcome for `isolate`:
- Evidence: `verified_for_check`
- Candidate files: `["src/cache.rs"]`
- Discarded: `["src/routes.rs"]`
- Controls: `failing: 2/2 matched`, `passing: 2/2 passed`, `subset: 2/2 passed`, `empty: 2/2 matched`
- Note: Your live working tree is never modified by timeline scrubbing, investigation, or replay.

## 7. Delete the demo session cleanly

```sh
aftermath forget <session-id>
aftermath forget <session-id> --yes
```
