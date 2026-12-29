use std::io::{self, IsTerminal};

/// Lightweight TTY and `NO_COLOR`-aware formatter for human-readable CLI output.
/// Never used when `--json` is requested.
#[derive(Debug, Clone, Copy)]
pub struct TermStyle {
    color: bool,
}

impl TermStyle {
    pub fn stdout() -> Self {
        let no_color = std::env::var_os("NO_COLOR").is_some();
        Self {
            color: io::stdout().is_terminal() && !no_color,
        }
    }

    pub fn plain() -> Self {
        Self { color: false }
    }

    pub fn uses_color(self) -> bool {
        self.color
    }

    fn wrap(self, code: &str, text: &str) -> String {
        if self.color {
            format!("\x1b[{code}m{text}\x1b[0m")
        } else {
            text.to_string()
        }
    }

    pub fn bold(self, text: &str) -> String {
        self.wrap("1", text)
    }

    pub fn dim(self, text: &str) -> String {
        self.wrap("2", text)
    }

    pub fn cyan(self, text: &str) -> String {
        self.wrap("36", text)
    }

    pub fn green(self, text: &str) -> String {
        self.wrap("32", text)
    }

    pub fn red(self, text: &str) -> String {
        self.wrap("31", text)
    }

    pub fn yellow(self, text: &str) -> String {
        self.wrap("33", text)
    }

    pub fn badge_ok(self, label: &str) -> String {
        if self.color {
            format!("\x1b[1;30;42m {label} \x1b[0m")
        } else {
            format!("[{label}]")
        }
    }

    pub fn badge_fail(self, label: &str) -> String {
        if self.color {
            format!("\x1b[1;97;41m {label} \x1b[0m")
        } else {
            format!("[{label}]")
        }
    }

    pub fn badge_info(self, label: &str) -> String {
        if self.color {
            format!("\x1b[1;30;46m {label} \x1b[0m")
        } else {
            format!("[{label}]")
        }
    }

    pub fn badge_warn(self, label: &str) -> String {
        if self.color {
            format!("\x1b[1;30;43m {label} \x1b[0m")
        } else {
            format!("[{label}]")
        }
    }

    pub fn badge_muted(self, label: &str) -> String {
        if self.color {
            format!("\x1b[37;100m {label} \x1b[0m")
        } else {
            format!("[{label}]")
        }
    }

    pub fn header(self, title: &str, subtitle: &str) -> String {
        let dot = self.cyan("◉");
        let head = self.bold(title);
        if subtitle.is_empty() {
            format!("{dot} {head}")
        } else {
            format!("{dot} {head}  {}", self.dim(subtitle))
        }
    }

    pub fn rule(self, width: usize) -> String {
        self.dim(&"─".repeat(width))
    }

    pub fn kv(self, label: &str, value: &str) -> String {
        format!("  {} {}", self.dim(&format!("{label:<14}")), value)
    }

    pub fn next_step(self, cmd: &str, why: &str) -> String {
        format!(
            "\n  {} {}  {}",
            self.cyan("▸ Next:"),
            self.bold(cmd),
            self.dim(why)
        )
    }

    pub fn bar(self, used: usize, limit: usize, width: usize) -> String {
        if limit == 0 || width == 0 {
            return "░".repeat(width);
        }
        let filled = ((used as f64 / limit as f64).clamp(0.0, 1.0) * width as f64).round() as usize;
        let full = "█".repeat(filled);
        let empty = "░".repeat(width.saturating_sub(filled));
        format!("{}{}", self.cyan(&full), self.dim(&empty))
    }
}

pub fn human_evidence(ev: &str) -> &'static str {
    match ev {
        "verified_for_check" => "Verified for this check (removing it breaks the check again)",
        "reproduced" => "Failure reproduced in a clean container",
        "candidate" => "Candidate cause — not yet proved by replay",
        "observed" => "Observed only — no cause claimed yet",
        _ => "Inconclusive — not enough proof within bounds",
    }
}

pub fn short_id<'a>(id: &'a str, session_id: &str) -> &'a str {
    let prefix = format!("{session_id}-");
    id.strip_prefix(&prefix).unwrap_or(id)
}

pub fn compact_clock(iso: &str) -> String {
    if let Some(t_pos) = iso.find('T') {
        let rest = &iso[t_pos + 1..];
        return rest.chars().take(8).collect();
    }
    iso.chars().take(8).collect()
}

pub fn strip_session_prefix(summary: &str, session_id: &str) -> String {
    let needle = format!("{session_id}-");
    summary.replace(&needle, "")
}

pub fn human_phase(phase: &str) -> &'static str {
    match phase {
        "control_fail" => "Replay bug",
        "control_pass" => "Replay fix",
        "reduce" => "Shrink diff",
        "verify_subset" => "Check subset",
        "verify_empty" => "Remove fix",
        "minimality" => "Minimality",
        _ => "Trial",
    }
}

pub fn human_outcome(outcome: &str) -> &'static str {
    match outcome {
        "passed" => "PASS",
        "matched_failure" => "BUG HIT",
        "different_failure" => "OTHER ERR",
        "timeout" => "TIMEOUT",
        "harness_error" => "ERROR",
        "skipped_budget" => "SKIPPED",
        _ => "UNKNOWN",
    }
}

pub fn friendly_basis(basis: &str) -> &'static str {
    match basis {
        "error-path" => "ERROR PATH",
        "dependency" => "DEPENDENCY",
        "tested-route" => "TESTED",
        "proximity" => "PROXIMITY",
        _ => "CHANGED",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_style_emits_zero_ansi() {
        let ts = TermStyle::plain();
        let line = format!(
            "{} {} {}",
            ts.badge_ok("VERIFIED"),
            ts.kv("Culprit", "src/cache.rs"),
            ts.bar(11, 24, 12)
        );
        assert!(!line.contains('\x1b'));
        assert!(line.contains("[VERIFIED]"));
        assert!(line.contains("src/cache.rs"));
    }

    #[test]
    fn compact_helpers_trim_session_noise() {
        assert_eq!(
            short_id("s-20261228182352-aa13-c01", "s-20261228182352-aa13"),
            "c01"
        );
        assert_eq!(compact_clock("2026-12-28T18:23:52.123Z"), "18:23:52");
        assert_eq!(
            strip_session_prefix(
                "Run s-20261228182352-aa13-r01 itinerary",
                "s-20261228182352-aa13"
            ),
            "Run r01 itinerary"
        );
    }
}
