//! Real restricted Docker container integration tests.
//! Run explicitly with: `cargo test --features docker-tests -- --ignored`
//! Requires a running Linux Docker daemon and the locally built `aftermath-fixture:local` image.

#![cfg(feature = "docker-tests")]

use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;

use aftermath::config::CheckDefinition;
use aftermath::incident::{EvidenceLabel, FailureSignature};
use aftermath::reduce::{run_isolation, IsolationRequest};
use aftermath::replay::docker::DockerRunner;
use aftermath::replay::ReplayCapability;

fn make_docker_req(
    check_name: &str,
    marker: &str,
    fail: &[(&str, &str)],
    pass: &[(&str, &str)],
    max_trials: usize,
) -> IsolationRequest {
    let mut fail_files = BTreeMap::new();
    for (p, c) in fail {
        fail_files.insert((*p).to_string(), (c.as_bytes().to_vec(), "100644".into()));
    }
    let mut pass_files = BTreeMap::new();
    for (p, c) in pass {
        pass_files.insert((*p).to_string(), (c.as_bytes().to_vec(), "100644".into()));
    }
    IsolationRequest {
        incident_id: format!("docker-{check_name}"),
        check_name: check_name.into(),
        check: CheckDefinition {
            argv: vec!["/fixture/probe".into(), check_name.into()],
            cwd: ".".into(),
            timeout_s: 3,
            runner_image: "aftermath-fixture:local".into(),
            expected_exit: 0,
            failure_marker: marker.into(),
            env_allowlist: vec![],
        },
        check_digest: format!("docker-chk-{check_name}"),
        from_checkpoint_id: "c04".into(),
        to_checkpoint_id: "c08".into(),
        from_cwd: ".".into(),
        to_cwd: ".".into(),
        from_completeness: "complete".into(),
        omitted_paths: vec![],
        fail_files,
        pass_files,
        linked_units: vec![],
        failure: FailureSignature {
            exit: 1,
            marker: marker.into(),
            summary: marker.into(),
        },
        max_trials,
        max_seconds: 60,
        repeats: 2,
        extra_sentinels: vec![],
    }
}

#[test]
#[ignore = "Requires running Linux Docker daemon and aftermath-fixture:local image"]
fn docker_itinerary_simple_and_coupled_and_safety_matrix() {
    let runner = DockerRunner::new();
    match runner.probe_capability("aftermath-fixture:local") {
        ReplayCapability::Available { .. } => {}
        ReplayCapability::Unavailable { reason } => {
            panic!("Docker integration test requested but unavailable: {reason}");
        }
    }

    let cancel = AtomicBool::new(false);

    // 1. Simple itinerary scenario isolates src/cache.rs
    let simple = make_docker_req(
        "itinerary",
        "CACHE_MISS",
        &[
            ("src/cache.rs", "pub const CACHE_KEY_PREFIX: &str = \"itin_v1\";\nfn k(origin: &str, _dest: &str) {}"),
            ("src/routes.rs", "pub fn r() {}"),
        ],
        &[
            ("src/cache.rs", "pub const CACHE_KEY_PREFIX: &str = \"itin_v2\";\nfn k(origin: &str, dest: &str) {}"),
            ("src/routes.rs", "// comment\npub fn r() {}"),
        ],
        24,
    );
    let r1 = run_isolation(&simple, &runner, &cancel, |_| {}).unwrap();
    assert_eq!(
        r1.evidence,
        EvidenceLabel::VerifiedForCheck,
        "simple failed: reason={} trials={:?}",
        r1.reason,
        r1.trials
    );
    assert_eq!(r1.candidate_files, vec!["src/cache.rs"]);
    assert_eq!(r1.discarded_files, vec!["src/routes.rs"]);

    // 2. Coupled pair keeps both files
    let coupled = make_docker_req(
        "token-handshake",
        "TOKEN_MISMATCH",
        &[
            ("src/token.rs", "pub const SCHEMA: &str = \"v1\";"),
            ("src/validator.rs", "pub const EXPECTED: &str = \"v1\";"),
            ("src/metrics.rs", "pub fn m() {}"),
        ],
        &[
            ("src/token.rs", "pub const SCHEMA: &str = \"v2\";"),
            ("src/validator.rs", "pub const EXPECTED: &str = \"v2\";"),
            ("src/metrics.rs", "// comment\npub fn m() {}"),
        ],
        24,
    );
    let r2 = run_isolation(&coupled, &runner, &cancel, |_| {}).unwrap();
    assert_eq!(r2.evidence, EvidenceLabel::VerifiedForCheck);
    assert_eq!(r2.candidate_files, vec!["src/token.rs", "src/validator.rs"]);

    // 3. Unrelated compile error stays inconclusive
    let unrel = make_docker_req(
        "unrelated-compile",
        "CACHE_MISS",
        &[("src/cache.rs", "bad"), ("src/types.rs", "u32")],
        &[("src/cache.rs", "good"), ("src/types.rs", "u64")],
        24,
    );
    let r3 = run_isolation(&unrel, &runner, &cancel, |_| {}).unwrap();
    assert_eq!(r3.evidence, EvidenceLabel::Inconclusive);

    // 4. Budget exhaustion stays inconclusive
    let bud = make_docker_req(
        "itinerary",
        "CACHE_MISS",
        &[
            (
                "src/cache.rs",
                "pub const CACHE_KEY_PREFIX: &str = \"itin_v1\";\nfn k(_dest: &str) {}",
            ),
            ("src/routes.rs", "pub fn r() {}"),
        ],
        &[
            (
                "src/cache.rs",
                "pub const CACHE_KEY_PREFIX: &str = \"itin_v2\";\nfn k(dest: &str) {}",
            ),
            ("src/routes.rs", "// c\npub fn r() {}"),
        ],
        3,
    );
    let r4 = run_isolation(&bud, &runner, &cancel, |_| {}).unwrap();
    assert_eq!(r4.evidence, EvidenceLabel::Inconclusive);

    // 5. Real timeout container returns inconclusive and cleans up owned container
    let to_req = make_docker_req(
        "timeout",
        "TIMEOUT",
        &[("src/a.rs", "1")],
        &[("src/a.rs", "2")],
        4,
    );
    let r5 = run_isolation(&to_req, &runner, &cancel, |_| {}).unwrap();
    assert_eq!(r5.evidence, EvidenceLabel::Inconclusive);

    // Verify zero leftover aftermath-owned containers remain
    let ps = std::process::Command::new("docker")
        .args(["ps", "-aq", "--filter", "label=aftermath.owner=true"])
        .output()
        .unwrap();
    assert!(
        String::from_utf8_lossy(&ps.stdout).trim().is_empty(),
        "leftover owned containers detected: {}",
        String::from_utf8_lossy(&ps.stdout)
    );
}
