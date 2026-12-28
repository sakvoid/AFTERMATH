use std::sync::OnceLock;

use globset::{Glob, GlobSet, GlobSetBuilder};
use regex::Regex;

use crate::error::{AppError, AppResult};

pub const MAX_FILE_KIB_DEFAULT: u64 = 256;
pub const MAX_SESSION_MIB_DEFAULT: u64 = 64;
pub const RETENTION_DAYS_DEFAULT: u64 = 14;

pub const DEFAULT_INCLUDES: &[&str] = &["src/**", "tests/**", "Cargo.toml", "Cargo.lock"];

const SENSITIVE_PATH_PATTERNS: &[&str] = &[
    r"(?i)(^|/)\.env($|\.)",
    r"(?i)(^|/)\.git(/|$)",
    r"(?i)(^|/)\.ssh(/|$)",
    r"(?i)(^|/)\.aws(/|$)",
    r"(?i)(^|/)\.gnupg(/|$)",
    r"(?i)(^|/)\.kube(/|$)",
    r"(?i)(^|/)\.docker(/|$)",
    r"(?i)(^|/)\.npmrc$",
    r"(?i)(^|/)\.pypirc$",
    r"(?i)(^|/)\.netrc$",
    r"(?i)\.(pem|key|p12|pfx|crt|cer|der|jks|keystore)$",
    r"(?i)(^|/)(id_rsa|id_ed25519|id_ecdsa|id_dsa|credentials\.json|secrets?\.(toml|yaml|yml|json))$",
    r"(?i)(^|/)secrets?(/|$)",
    r"(?i)(^|/)(target|node_modules|dist|build|__pycache__|\.venv|venv)/",
    r"(?i)\.(sqlite|sqlite3|db|db-wal|db-shm)$",
];

const WINDOWS_RESERVED_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

struct CompiledPatterns {
    osc: Regex,
    dcs: Regex,
    csi: Regex,
    sensitive_paths: Vec<Regex>,
    secret_values: Vec<(Regex, bool)>,
}

fn patterns() -> &'static CompiledPatterns {
    static PATTERNS: OnceLock<CompiledPatterns> = OnceLock::new();
    PATTERNS.get_or_init(|| CompiledPatterns {
        osc: Regex::new(r"\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)").expect("valid osc regex"),
        dcs: Regex::new(r"\x1b[P^_][\s\S]*?\x1b\\").expect("valid dcs regex"),
        csi: Regex::new(r"\x1b\[[0-?]*[ -/]*[@-~]").expect("valid csi regex"),
        sensitive_paths: SENSITIVE_PATH_PATTERNS
            .iter()
            .map(|p| Regex::new(p).expect("valid sensitive path regex"))
            .collect(),
        secret_values: vec![
            (
                Regex::new(r"AM_SECRET_SENTINEL_[A-Za-z0-9_]+").expect("valid sentinel regex"),
                false,
            ),
            (
                Regex::new(r"sk-[A-Za-z0-9_\-]{16,}").expect("valid sk regex"),
                false,
            ),
            (
                Regex::new(r"gh[pousr]_[A-Za-z0-9]{20,}").expect("valid gh regex"),
                false,
            ),
            (
                Regex::new(r"AKIA[0-9A-Z]{16}").expect("valid aws regex"),
                false,
            ),
            (
                Regex::new(r"AIza[0-9A-Za-z_\-]{30,}").expect("valid google api key regex"),
                false,
            ),
            (
                Regex::new(r"-----BEGIN [A-Z ]+ PRIVATE KEY-----[\s\S]*?-----END [A-Z ]+ PRIVATE KEY-----")
                    .expect("valid pem regex"),
                false,
            ),
            (
                Regex::new(r"(?i)(Bearer\s+)[A-Za-z0-9._\-]{16,}").expect("valid bearer regex"),
                true,
            ),
            (
                Regex::new(r#"(?i)((?:API_KEY|SECRET|TOKEN|PASSWORD|PRIVATE_KEY|ACCESS_KEY)\s*[=:]\s*["']?)[^\s"',;]+["']?"#)
                    .expect("valid kv secret regex"),
                true,
            ),
        ],
    })
}

pub fn blake3_hex(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

pub fn short_digest(bytes: &[u8]) -> String {
    blake3_hex(bytes)[..12].to_string()
}

/// Strip ANSI OSC/DCS/CSI escape sequences and unsafe C0/DEL control bytes before rendering or logging.
pub fn strip_terminal_controls(raw: &str) -> String {
    let p = patterns();
    let step1 = p.osc.replace_all(raw, "");
    let step2 = p.dcs.replace_all(&step1, "");
    let step3 = p.csi.replace_all(&step2, "");
    let mut out = String::with_capacity(step3.len());
    for ch in step3.chars() {
        let cp = ch as u32;
        if ch == '\n' || ch == '\t' || (cp >= 0x20 && cp != 0x7f && !(0x80..=0x9f).contains(&cp)) {
            out.push(ch);
        }
    }
    out
}

/// Strip terminal controls and collapse newlines for single-line display contexts (paths, labels, markers).
pub fn sanitise_single_line(raw: &str) -> String {
    strip_terminal_controls(raw)
        .chars()
        .map(|c| if c == '\n' || c == '\t' { ' ' } else { c })
        .collect::<String>()
        .trim()
        .to_string()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SanitiseResult {
    pub text: String,
    pub redacted_count: usize,
}

/// Strip terminal controls and redact suspected secret tokens and caller-supplied sentinels.
pub fn sanitise_text(raw: &str, extra_sentinels: &[String]) -> SanitiseResult {
    let mut text = strip_terminal_controls(raw);
    let mut redacted_count = 0usize;

    for sentinel in extra_sentinels {
        if sentinel.is_empty() {
            continue;
        }
        let matches = text.matches(sentinel.as_str()).count();
        if matches > 0 {
            redacted_count += matches;
            text = text.replace(sentinel.as_str(), "[REDACTED]");
        }
    }

    for (rx, keep_prefix) in &patterns().secret_values {
        let count_before = redacted_count;
        let replaced = rx.replace_all(&text, |caps: &regex::Captures<'_>| {
            redacted_count += 1;
            if *keep_prefix {
                if let Some(prefix) = caps.get(1) {
                    return format!("{}[REDACTED]", prefix.as_str());
                }
            }
            "[REDACTED]".to_string()
        });
        if redacted_count > count_before {
            text = replaced.into_owned();
        }
    }

    SanitiseResult {
        text,
        redacted_count,
    }
}

/// Normalise and strictly validate a repository-relative path.
/// Refuses absolute paths, traversal segments (`..`), NUL bytes, drive letters, and reserved device names.
pub fn validate_relative_path(path: &str) -> AppResult<String> {
    if path.is_empty() {
        return Err(AppError::invalid("Empty path refused"));
    }
    if path.contains('\0') {
        return Err(AppError::invalid("NUL byte in path refused"));
    }
    let normalised = path.replace('\\', "/");
    if normalised.starts_with('/') || normalised.ends_with('/') {
        return Err(AppError::invalid(format!(
            "Absolute or directory-trailing path refused: {}",
            sanitise_single_line(&normalised)
        )));
    }
    // Windows drive prefix e.g. C:...
    let bytes = normalised.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(AppError::invalid(format!(
            "Drive-prefixed path refused: {}",
            sanitise_single_line(&normalised)
        )));
    }

    let mut clean_segs = Vec::new();
    for seg in normalised.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." {
            return Err(AppError::invalid(format!(
                "Invalid or traversing path segment refused: {}",
                sanitise_single_line(&normalised)
            )));
        }
        let stem = seg.split('.').next().unwrap_or(seg).to_ascii_uppercase();
        if WINDOWS_RESERVED_NAMES.contains(&stem.as_str()) {
            return Err(AppError::invalid(format!(
                "Reserved device name refused: {}",
                sanitise_single_line(&normalised)
            )));
        }
        clean_segs.push(seg);
    }

    Ok(clean_segs.join("/"))
}

/// Returns true if a normalised path matches any sensitive or generated exclusion rule.
/// Sensitive exclusions always override includes.
pub fn is_sensitive_path(normalised: &str) -> bool {
    patterns()
        .sensitive_paths
        .iter()
        .any(|rx| rx.is_match(normalised))
}

/// Build a GlobSet from user-supplied glob patterns.
pub fn compile_globset(globs: &[String]) -> AppResult<GlobSet> {
    let mut builder = GlobSetBuilder::new();
    for g in globs {
        let compiled = Glob::new(g)
            .map_err(|e| AppError::invalid(format!("Invalid glob pattern `{g}`: {e}")))?;
        builder.add(compiled);
    }
    builder
        .build()
        .map_err(|e| AppError::invalid(format!("Failed to compile globset: {e}")))
}

/// Returns true if raw bytes contain NUL bytes or are not valid UTF-8 text.
pub fn is_binary_or_non_utf8(bytes: &[u8]) -> bool {
    bytes.contains(&0) || std::str::from_utf8(bytes).is_err()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicyEvaluation {
    pub allowed: bool,
    pub normalised_path: Option<String>,
    pub reason: Option<String>,
}

impl PolicyEvaluation {
    fn allow(path: String) -> Self {
        Self {
            allowed: true,
            normalised_path: Some(path),
            reason: None,
        }
    }

    fn deny(reason: impl Into<String>) -> Self {
        Self {
            allowed: false,
            normalised_path: None,
            reason: Some(reason.into()),
        }
    }
}

pub struct CapturePolicyInput<'a> {
    pub path: &'a str,
    pub bytes: &'a [u8],
    pub is_symlink: bool,
    pub is_special_file: bool,
    pub max_file_bytes: u64,
    pub remaining_session_bytes: u64,
    pub extra_sentinels: &'a [String],
    pub include_set: Option<&'a GlobSet>,
    pub exclude_set: Option<&'a GlobSet>,
}

/// Enforce AFTERMATH §5 capture boundaries on a candidate file.
pub fn evaluate_capture_policy(input: CapturePolicyInput<'_>) -> PolicyEvaluation {
    let normalised = match validate_relative_path(input.path) {
        Ok(p) => p,
        Err(e) => return PolicyEvaluation::deny(e.message),
    };

    if input.is_symlink {
        return PolicyEvaluation::deny("Symlink refused");
    }
    if input.is_special_file {
        return PolicyEvaluation::deny("Device or special file refused");
    }
    if is_sensitive_path(&normalised) {
        return PolicyEvaluation::deny("Sensitive or generated path excluded by policy");
    }
    if let Some(exc) = input.exclude_set {
        if exc.is_match(&normalised) {
            return PolicyEvaluation::deny("Path matches configured exclude pattern");
        }
    }
    if let Some(inc) = input.include_set {
        if !inc.is_match(&normalised) {
            return PolicyEvaluation::deny("Path outside approved include scope");
        }
    }
    if is_binary_or_non_utf8(input.bytes) {
        return PolicyEvaluation::deny("Binary or non-UTF-8 file refused");
    }

    let len = input.bytes.len() as u64;
    if len > input.max_file_bytes {
        return PolicyEvaluation::deny(format!(
            "File exceeds {} KiB cap",
            input.max_file_bytes / 1024
        ));
    }
    if len > input.remaining_session_bytes {
        return PolicyEvaluation::deny("Session storage budget exhausted");
    }

    let text = std::str::from_utf8(input.bytes).unwrap_or("");
    let scan = sanitise_text(text, input.extra_sentinels);
    if scan.redacted_count > 0 {
        return PolicyEvaluation::deny(
            "Suspected secret-bearing content skipped (coverage incomplete)",
        );
    }

    PolicyEvaluation::allow(normalised)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_traversal_symlinks_binaries_sensitive_paths() {
        let cases = [
            ("../etc/passwd", b"x".as_slice(), false, false),
            ("/abs/path.rs", b"x".as_slice(), false, false),
            ("C:\\win\\a.rs", b"x".as_slice(), false, false),
            (".env", b"FOO=bar".as_slice(), false, false),
            (".env.local", b"FOO=bar".as_slice(), false, false),
            ("certs/server.key", b"data".as_slice(), false, false),
            ("src/link.rs", b"x".as_slice(), true, false),
            ("src/dev.rs", b"x".as_slice(), false, true),
            ("src/bin.wasm", b"\x00\x01\x02".as_slice(), false, false),
            ("src/badutf8.rs", &[0xff, 0xfe], false, false),
            ("CON", b"x".as_slice(), false, false),
        ];
        for (path, bytes, sym, spec) in cases {
            let res = evaluate_capture_policy(CapturePolicyInput {
                path,
                bytes,
                is_symlink: sym,
                is_special_file: spec,
                max_file_bytes: 256 * 1024,
                remaining_session_bytes: 64 * 1024 * 1024,
                extra_sentinels: &[],
                include_set: None,
                exclude_set: None,
            });
            assert!(!res.allowed, "expected deny for {path}");
        }

        let ok = evaluate_capture_policy(CapturePolicyInput {
            path: "src/app.rs",
            bytes: b"fn main() {}",
            is_symlink: false,
            is_special_file: false,
            max_file_bytes: 256 * 1024,
            remaining_session_bytes: 64 * 1024 * 1024,
            extra_sentinels: &[],
            include_set: None,
            exclude_set: None,
        });
        assert!(ok.allowed);
    }

    #[test]
    fn sensitive_exclusion_overrides_include_glob() {
        let inc = compile_globset(&["**".to_string()]).unwrap();
        let res = evaluate_capture_policy(CapturePolicyInput {
            path: "secrets/api.toml",
            bytes: b"ok = true",
            is_symlink: false,
            is_special_file: false,
            max_file_bytes: 1024,
            remaining_session_bytes: 1024 * 1024,
            extra_sentinels: &[],
            include_set: Some(&inc),
            exclude_set: None,
        });
        assert!(!res.allowed);
    }

    #[test]
    fn strips_ansi_and_redacts_sentinels() {
        let raw = "\x1b[31mFAIL\x1b[0m \x1b]0;evil\x07 token=AM_SECRET_SENTINEL_9f3c2a";
        let clean = strip_terminal_controls(raw);
        assert!(!clean.contains('\x1b'));
        let redacted = sanitise_text(raw, &["AM_SECRET_SENTINEL_9f3c2a".to_string()]);
        assert!(!redacted.text.contains("AM_SECRET_SENTINEL_9f3c2a"));
        assert!(redacted.redacted_count >= 1);
        assert!(redacted.text.contains("[REDACTED]"));
    }

    #[test]
    fn skips_secret_bearing_file_content() {
        let res = evaluate_capture_policy(CapturePolicyInput {
            path: "src/cfg.rs",
            bytes: b"const K: &str = \"AM_SECRET_SENTINEL_9f3c2a\";",
            is_symlink: false,
            is_special_file: false,
            max_file_bytes: 256 * 1024,
            remaining_session_bytes: 1024 * 1024,
            extra_sentinels: &[],
            include_set: None,
            exclude_set: None,
        });
        assert!(!res.allowed);
        assert!(res.reason.unwrap().to_lowercase().contains("secret"));

        // Synthetic Google API key format (non-valid dummy value) must also be caught.
        let fake_gkey = format!(
            "const G: &str = \"{}{}\";",
            "AIza", "0123456789abcdefghijklmnopqrstuvwxyz"
        );
        let res2 = evaluate_capture_policy(CapturePolicyInput {
            path: "src/g.rs",
            bytes: fake_gkey.as_bytes(),
            is_symlink: false,
            is_special_file: false,
            max_file_bytes: 256 * 1024,
            remaining_session_bytes: 1024 * 1024,
            extra_sentinels: &[],
            include_set: None,
            exclude_set: None,
        });
        assert!(!res2.allowed);
    }
}
