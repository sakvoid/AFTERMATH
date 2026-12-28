use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use crate::error::AppResult;
use crate::replay::{ReplayRunner, TrialExecution, TrialInput, TrialOutcome};

/// Deterministic probe behavior modes mirroring the reference TypeScript fixtures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FakeProbeMode {
    CacheKey,
    CoupledPair,
    UnrelatedCompile,
    Flaky,
    Timeout,
    ContentEvaluated,
}

/// Pure in-memory fake runner for portable unit tests and reducer validation.
/// NEVER misreported as real container replay.
pub struct FakeRunner {
    mode: FakeProbeMode,
    image_id: String,
    call_count: AtomicUsize,
}

impl FakeRunner {
    pub fn new(mode: FakeProbeMode) -> Self {
        Self {
            mode,
            image_id: "sha256:fake000000000000000000000000000000000000000000000000000000000001"
                .to_string(),
            call_count: AtomicUsize::new(0),
        }
    }

    pub fn calls(&self) -> usize {
        self.call_count.load(Ordering::SeqCst)
    }

    fn eval_content(input: &TrialInput) -> TrialExecution {
        let check = input.check_name.as_str();
        let file_text = |path: &str| -> String {
            input
                .files
                .get(path)
                .map(|(bytes, _)| String::from_utf8_lossy(bytes).into_owned())
                .unwrap_or_default()
        };

        if check == "token-handshake" {
            let tok = file_text("src/token.rs");
            let val = file_text("src/validator.rs");
            if tok.contains("\"v2\"") && val.contains("\"v2\"") {
                return TrialExecution {
                    outcome: TrialOutcome::Passed,
                    exit_code: Some(0),
                    marker: None,
                    duration_ms: 12,
                    container_id: None,
                    note: "Both token issuer and validator agree on v2 schema.".into(),
                    cancelled: false,
                };
            }
            return TrialExecution {
                outcome: TrialOutcome::MatchedFailure,
                exit_code: Some(1),
                marker: Some("TOKEN_MISMATCH".into()),
                duration_ms: 14,
                container_id: None,
                note: "Schema mismatch triggered TOKEN_MISMATCH.".into(),
                cancelled: false,
            };
        }

        // Default itinerary cache-key check
        let cache = file_text("src/cache.rs");
        if cache.contains("itin_v2") && cache.contains("dest") {
            TrialExecution {
                outcome: TrialOutcome::Passed,
                exit_code: Some(0),
                marker: None,
                duration_ms: 11,
                container_id: None,
                note: "Check exited 0 with updated destination-scoped cache key.".into(),
                cancelled: false,
            }
        } else {
            TrialExecution {
                outcome: TrialOutcome::MatchedFailure,
                exit_code: Some(1),
                marker: Some("CACHE_MISS".into()),
                duration_ms: 13,
                container_id: None,
                note: "Restored original CACHE_MISS failure signature.".into(),
                cancelled: false,
            }
        }
    }
}

impl ReplayRunner for FakeRunner {
    fn mode_name(&self) -> &'static str {
        "fake-runner"
    }

    fn resolve_image(&self, _image_ref: &str) -> AppResult<String> {
        Ok(self.image_id.clone())
    }

    fn run_trial(&self, input: &TrialInput, cancel: &AtomicBool) -> AppResult<TrialExecution> {
        if cancel.load(Ordering::SeqCst) {
            return Ok(TrialExecution {
                outcome: TrialOutcome::HarnessError,
                exit_code: None,
                marker: None,
                duration_ms: 0,
                container_id: None,
                note: "Cancelled before trial execution.".into(),
                cancelled: true,
            });
        }

        let call = self.call_count.fetch_add(1, Ordering::SeqCst);
        let has = |p: &str| input.applied_paths.iter().any(|x| x == p);

        let res = match self.mode {
            FakeProbeMode::ContentEvaluated => Self::eval_content(input),
            FakeProbeMode::CacheKey => {
                if has("src/cache.rs") {
                    TrialExecution {
                        outcome: TrialOutcome::Passed,
                        exit_code: Some(0),
                        marker: None,
                        duration_ms: 36 + (call as u64 % 5),
                        container_id: None,
                        note: "Check exited 0 with updated destination-scoped cache key.".into(),
                        cancelled: false,
                    }
                } else {
                    TrialExecution {
                        outcome: TrialOutcome::MatchedFailure,
                        exit_code: Some(1),
                        marker: Some("CACHE_MISS".into()),
                        duration_ms: 39 + (call as u64 % 4),
                        container_id: None,
                        note: "Restored original CACHE_MISS failure signature.".into(),
                        cancelled: false,
                    }
                }
            }
            FakeProbeMode::CoupledPair => {
                let ht = has("src/token.rs");
                let hv = has("src/validator.rs");
                if ht && hv {
                    TrialExecution {
                        outcome: TrialOutcome::Passed,
                        exit_code: Some(0),
                        marker: None,
                        duration_ms: 28 + (call as u64 % 4),
                        container_id: None,
                        note: "Both token issuer and validator agree on v2 schema.".into(),
                        cancelled: false,
                    }
                } else {
                    TrialExecution {
                        outcome: TrialOutcome::MatchedFailure,
                        exit_code: Some(1),
                        marker: Some("TOKEN_MISMATCH".into()),
                        duration_ms: 31 + (call as u64 % 3),
                        container_id: None,
                        note: if ht || hv {
                            "Partial schema migration failed handshake with TOKEN_MISMATCH.".into()
                        } else {
                            "Original TOKEN_MISMATCH reproduced on empty control.".into()
                        },
                        cancelled: false,
                    }
                }
            }
            FakeProbeMode::UnrelatedCompile => {
                let hc = has("src/cache.rs");
                let ht = has("src/types.rs");
                if hc && ht {
                    TrialExecution {
                        outcome: TrialOutcome::Passed,
                        exit_code: Some(0),
                        marker: None,
                        duration_ms: 40,
                        container_id: None,
                        note: "Full pair compiles and passes itinerary check.".into(),
                        cancelled: false,
                    }
                } else if !hc && !ht {
                    TrialExecution {
                        outcome: TrialOutcome::MatchedFailure,
                        exit_code: Some(1),
                        marker: Some("CACHE_MISS".into()),
                        duration_ms: 41,
                        container_id: None,
                        note: "Original CACHE_MISS reproduced.".into(),
                        cancelled: false,
                    }
                } else {
                    TrialExecution {
                        outcome: TrialOutcome::DifferentFailure,
                        exit_code: Some(101),
                        marker: Some("COMPILE_ERROR".into()),
                        duration_ms: 24,
                        container_id: None,
                        note: "Different signature (COMPILE_ERROR, exit 101). Treated as unknown, not necessity."
                            .into(),
                        cancelled: false,
                    }
                }
            }
            FakeProbeMode::Flaky => {
                if input.applied_paths.is_empty() && call % 2 == 1 {
                    TrialExecution {
                        outcome: TrialOutcome::Passed,
                        exit_code: Some(0),
                        marker: None,
                        duration_ms: 65,
                        container_id: None,
                        note: "Flaky probe unexpectedly passed on repeat failing control.".into(),
                        cancelled: false,
                    }
                } else if has("src/lease.rs") {
                    TrialExecution {
                        outcome: TrialOutcome::Passed,
                        exit_code: Some(0),
                        marker: None,
                        duration_ms: 70,
                        container_id: None,
                        note: "Passed this run.".into(),
                        cancelled: false,
                    }
                } else {
                    TrialExecution {
                        outcome: TrialOutcome::MatchedFailure,
                        exit_code: Some(1),
                        marker: Some("LEASE_RACE".into()),
                        duration_ms: 62,
                        container_id: None,
                        note: "Failed with LEASE_RACE.".into(),
                        cancelled: false,
                    }
                }
            }
            FakeProbeMode::Timeout => {
                if has("src/planner.rs") {
                    TrialExecution {
                        outcome: TrialOutcome::Passed,
                        exit_code: Some(0),
                        marker: None,
                        duration_ms: 118,
                        container_id: None,
                        note: "Completed within timeout_s.".into(),
                        cancelled: false,
                    }
                } else {
                    TrialExecution {
                        outcome: TrialOutcome::Timeout,
                        exit_code: Some(124),
                        marker: Some("PLAN_TIMEOUT".into()),
                        duration_ms: 15_000,
                        container_id: None,
                        note: "Runner hit 15s wall-clock bound; timeout is inconclusive.".into(),
                        cancelled: false,
                    }
                }
            }
        };

        Ok(res)
    }
}
