use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use toml_edit::{value, DocumentMut};

use crate::error::{AppError, AppResult};
use crate::policy::{
    blake3_hex, validate_relative_path, DEFAULT_INCLUDES, MAX_FILE_KIB_DEFAULT,
    MAX_SESSION_MIB_DEFAULT, RETENTION_DAYS_DEFAULT,
};

pub const VALID_THEME_IDS: &[&str] = &[
    "event-horizon",
    "supernova",
    "andromeda",
    "eclipse",
    "singularity",
    "hourglass",
    "saturn",
    "clockwork",
    "butterfly",
    "nebula",
];

#[derive(Debug, Clone)]
pub struct AppDirs {
    pub config_dir: PathBuf,
    pub data_dir: PathBuf,
    pub state_dir: PathBuf,
}

impl AppDirs {
    /// Resolve OS-native per-user config/data/state directories, allowing explicit test overrides.
    pub fn resolve() -> AppResult<Self> {
        let proj = ProjectDirs::from("org", "aftermath", "aftermath");

        let config_dir = match std::env::var_os("AFTERMATH_CONFIG_DIR") {
            Some(v) => PathBuf::from(v),
            None => proj
                .as_ref()
                .map(|p| p.config_dir().to_path_buf())
                .ok_or_else(|| AppError::storage("Could not resolve OS config directory"))?,
        };
        let data_dir = match std::env::var_os("AFTERMATH_DATA_DIR") {
            Some(v) => PathBuf::from(v),
            None => proj
                .as_ref()
                .map(|p| p.data_local_dir().to_path_buf())
                .ok_or_else(|| AppError::storage("Could not resolve OS data directory"))?,
        };
        let state_dir = match std::env::var_os("AFTERMATH_STATE_DIR") {
            Some(v) => PathBuf::from(v),
            None => proj
                .as_ref()
                .and_then(|p| p.state_dir().map(|s| s.to_path_buf()))
                .unwrap_or_else(|| data_dir.clone()),
        };

        Ok(Self {
            config_dir,
            data_dir,
            state_dir,
        })
    }

    pub fn from_root(root: &Path) -> Self {
        Self {
            config_dir: root.join("config"),
            data_dir: root.join("data"),
            state_dir: root.join("state"),
        }
    }

    pub fn appearance_path(&self) -> PathBuf {
        self.config_dir.join("appearance.toml")
    }

    pub fn state_path(&self) -> PathBuf {
        self.state_dir.join("state.toml")
    }

    pub fn db_path(&self) -> PathBuf {
        self.data_dir.join("aftermath.db")
    }

    pub fn blobs_dir(&self) -> PathBuf {
        self.data_dir.join("blobs")
    }

    pub fn trust_path(&self) -> PathBuf {
        self.data_dir.join("trust.toml")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum SplashMode {
    #[default]
    FirstLaunch,
    Always,
    Never,
}

impl SplashMode {
    pub fn as_str(self) -> &'static str {
        match self {
            SplashMode::FirstLaunch => "first-launch",
            SplashMode::Always => "always",
            SplashMode::Never => "never",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum MotionMode {
    #[default]
    Full,
    Reduced,
    Off,
}

impl MotionMode {
    pub fn as_str(self) -> &'static str {
        match self {
            MotionMode::Full => "full",
            MotionMode::Reduced => "reduced",
            MotionMode::Off => "off",
        }
    }

    pub fn cycle(self) -> Self {
        match self {
            MotionMode::Full => MotionMode::Reduced,
            MotionMode::Reduced => MotionMode::Off,
            MotionMode::Off => MotionMode::Full,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum GlyphMode {
    #[default]
    Auto,
    Braille,
    Ascii,
}

impl GlyphMode {
    pub fn as_str(self) -> &'static str {
        match self {
            GlyphMode::Auto => "auto",
            GlyphMode::Braille => "braille",
            GlyphMode::Ascii => "ascii",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppearanceConfig {
    pub version: u32,
    pub theme: String,
    pub splash: SplashMode,
    pub motion: MotionMode,
    pub glyphs: GlyphMode,
    pub art: bool,
    pub high_contrast: bool,
    pub fps: u32,
    pub seed: u64,
}

impl Default for AppearanceConfig {
    fn default() -> Self {
        Self {
            version: 1,
            theme: "event-horizon".to_string(),
            splash: SplashMode::FirstLaunch,
            motion: MotionMode::Full,
            glyphs: GlyphMode::Auto,
            art: true,
            high_contrast: false,
            fps: 24,
            seed: 331,
        }
    }
}

#[derive(Debug, Clone)]
pub struct LoadedAppearance {
    pub config: AppearanceConfig,
    pub raw_hash: Option<String>,
    pub warning: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveAppearanceOutcome {
    Saved { new_hash: String },
    SessionOnly { reason: String },
    Conflict { message: String },
}

pub fn validate_theme_id(id: &str) -> AppResult<String> {
    if VALID_THEME_IDS.contains(&id) {
        Ok(id.to_string())
    } else {
        Err(AppError::invalid(format!(
            "Unknown theme ID `{id}`. Valid themes: {}",
            VALID_THEME_IDS.join(", ")
        )))
    }
}

/// Load `appearance.toml` safely. Missing/unknown saved themes fall back to `event-horizon`
/// for this run with a warning and NEVER overwrite the file.
pub fn load_appearance(dirs: &AppDirs) -> LoadedAppearance {
    let path = dirs.appearance_path();
    let raw = match fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return LoadedAppearance {
                config: AppearanceConfig::default(),
                raw_hash: None,
                warning: None,
            };
        }
        Err(e) => {
            return LoadedAppearance {
                config: AppearanceConfig::default(),
                raw_hash: None,
                warning: Some(format!(
                    "Could not read {}: {e}; using defaults for this run.",
                    path.display()
                )),
            };
        }
    };

    let raw_hash = Some(blake3_hex(raw.as_bytes()));
    let doc: DocumentMut = match raw.parse() {
        Ok(d) => d,
        Err(e) => {
            return LoadedAppearance {
                config: AppearanceConfig::default(),
                raw_hash,
                warning: Some(format!(
                    "Invalid TOML in {}: {e}; using defaults without overwriting.",
                    path.display()
                )),
            };
        }
    };

    let mut cfg = AppearanceConfig::default();
    let mut warnings = Vec::new();

    if let Some(t) = doc.get("theme").and_then(|v| v.as_str()) {
        if VALID_THEME_IDS.contains(&t) {
            cfg.theme = t.to_string();
        } else {
            warnings.push(format!(
                "Saved theme `{t}` is missing; using event-horizon for this run without overwriting."
            ));
        }
    }
    if let Some(s) = doc.get("splash").and_then(|v| v.as_str()) {
        cfg.splash = match s {
            "first-launch" => SplashMode::FirstLaunch,
            "always" => SplashMode::Always,
            "never" => SplashMode::Never,
            _ => {
                warnings.push(format!("Unknown splash mode `{s}`; using first-launch."));
                SplashMode::FirstLaunch
            }
        };
    }
    if let Some(m) = doc.get("motion").and_then(|v| v.as_str()) {
        cfg.motion = match m {
            "full" => MotionMode::Full,
            "reduced" => MotionMode::Reduced,
            "off" => MotionMode::Off,
            _ => {
                warnings.push(format!("Unknown motion mode `{m}`; using full."));
                MotionMode::Full
            }
        };
    }
    if let Some(g) = doc.get("glyphs").and_then(|v| v.as_str()) {
        cfg.glyphs = match g {
            "auto" => GlyphMode::Auto,
            "braille" => GlyphMode::Braille,
            "ascii" => GlyphMode::Ascii,
            _ => {
                warnings.push(format!("Unknown glyph mode `{g}`; using auto."));
                GlyphMode::Auto
            }
        };
    }
    if let Some(a) = doc.get("art").and_then(|v| v.as_bool()) {
        cfg.art = a;
    }
    if let Some(hc) = doc.get("high_contrast").and_then(|v| v.as_bool()) {
        cfg.high_contrast = hc;
    }
    if let Some(fps) = doc.get("fps").and_then(|v| v.as_integer()) {
        cfg.fps = fps.clamp(4, 24) as u32;
    }
    if let Some(seed) = doc.get("seed").and_then(|v| v.as_integer()) {
        cfg.seed = seed.max(0) as u64;
    }

    LoadedAppearance {
        config: cfg,
        raw_hash,
        warning: if warnings.is_empty() {
            None
        } else {
            Some(warnings.join(" "))
        },
    }
}

pub fn render_appearance_toml(cfg: &AppearanceConfig) -> String {
    format!(
        "version = {}\ntheme = \"{}\"\nsplash = \"{}\"\nmotion = \"{}\"\nglyphs = \"{}\"\nart = {}\nhigh_contrast = {}\nfps = {}\nseed = {}\n",
        cfg.version,
        cfg.theme,
        cfg.splash.as_str(),
        cfg.motion.as_str(),
        cfg.glyphs.as_str(),
        cfg.art,
        cfg.high_contrast,
        cfg.fps.clamp(4, 24),
        cfg.seed
    )
}

/// Atomically persist `appearance.toml` via temporary sibling file, preserving unrelated keys
/// and refusing to clobber concurrent edits.
pub fn save_appearance(
    dirs: &AppDirs,
    cfg: &AppearanceConfig,
    expected_hash: Option<&str>,
) -> SaveAppearanceOutcome {
    if let Err(e) = validate_theme_id(&cfg.theme) {
        return SaveAppearanceOutcome::SessionOnly { reason: e.message };
    }

    let path = dirs.appearance_path();
    let existing_raw = match fs::read_to_string(&path) {
        Ok(s) => Some(s),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => {
            return SaveAppearanceOutcome::SessionOnly {
                reason: format!("Config unreadable: {e}"),
            }
        }
    };

    if let Some(expected) = expected_hash {
        let actual = existing_raw.as_deref().map(|s| blake3_hex(s.as_bytes()));
        if actual.as_deref() != Some(expected) {
            return SaveAppearanceOutcome::Conflict {
                message: "appearance.toml was modified concurrently; reload before saving."
                    .to_string(),
            };
        }
    }

    let mut doc: DocumentMut = existing_raw
        .as_deref()
        .and_then(|s| s.parse().ok())
        .unwrap_or_default();

    doc["version"] = value(cfg.version as i64);
    doc["theme"] = value(cfg.theme.as_str());
    doc["splash"] = value(cfg.splash.as_str());
    doc["motion"] = value(cfg.motion.as_str());
    doc["glyphs"] = value(cfg.glyphs.as_str());
    doc["art"] = value(cfg.art);
    doc["high_contrast"] = value(cfg.high_contrast);
    doc["fps"] = value(cfg.fps.clamp(4, 24) as i64);
    doc["seed"] = value(cfg.seed as i64);

    let out = doc.to_string();
    let new_hash = blake3_hex(out.as_bytes());

    if let Err(e) = atomic_write_file(&path, out.as_bytes()) {
        return SaveAppearanceOutcome::SessionOnly {
            reason: format!("Config directory unavailable ({e})"),
        };
    }

    SaveAppearanceOutcome::Saved { new_hash }
}

/// Separate local state file tracking whether the first-launch splash already ran.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LocalUiState {
    #[serde(default)]
    pub splash_completed: bool,
}

pub fn load_local_ui_state(dirs: &AppDirs) -> LocalUiState {
    let raw = match fs::read_to_string(dirs.state_path()) {
        Ok(s) => s,
        Err(_) => return LocalUiState::default(),
    };
    toml::from_str(&raw).unwrap_or_default()
}

pub fn mark_splash_completed(dirs: &AppDirs) -> AppResult<()> {
    let state = LocalUiState {
        splash_completed: true,
    };
    let text = toml::to_string_pretty(&state)
        .map_err(|e| AppError::storage(format!("Failed to encode local state: {e}")))?;
    atomic_write_file(&dirs.state_path(), text.as_bytes())
        .map_err(|e| AppError::storage(format!("Failed to write local state: {e}")))
}

/// Atomic temp-sibling write + rename.
pub fn atomic_write_file(target: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let parent = target.parent().ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "target has no parent dir")
    })?;
    fs::create_dir_all(parent)?;
    let tmp_name = format!(
        ".{}.tmp.{}",
        target
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("aftermath"),
        std::process::id()
    );
    let tmp_path = parent.join(tmp_name);
    {
        let mut f = File::create(&tmp_path)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    #[cfg(windows)]
    if target.exists() {
        // Rename fails on Windows if target exists; remove-then-rename after temp is synced.
        // Better: try rename first, fallback to remove+rename.
        if fs::rename(&tmp_path, target).is_err() {
            let _ = fs::remove_file(target);
            fs::rename(&tmp_path, target)?;
        }
        return Ok(());
    }
    fs::rename(&tmp_path, target)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckDefinition {
    pub argv: Vec<String>,
    #[serde(default = "default_cwd")]
    pub cwd: String,
    #[serde(default = "default_timeout_s")]
    pub timeout_s: u64,
    #[serde(default = "default_runner_image")]
    pub runner_image: String,
    #[serde(default)]
    pub expected_exit: i32,
    #[serde(default)]
    pub failure_marker: String,
    #[serde(default)]
    pub env_allowlist: Vec<String>,
}

fn default_cwd() -> String {
    ".".to_string()
}

fn default_timeout_s() -> u64 {
    15
}

fn default_runner_image() -> String {
    "aftermath-fixture:local".to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplayPolicy {
    #[serde(default = "default_max_trials")]
    pub max_trials: usize,
    #[serde(default = "default_max_seconds")]
    pub max_seconds: u64,
    #[serde(default = "default_repeats")]
    pub repeats: usize,
    #[serde(default = "default_network")]
    pub network: String,
}

impl Default for ReplayPolicy {
    fn default() -> Self {
        Self {
            max_trials: default_max_trials(),
            max_seconds: default_max_seconds(),
            repeats: default_repeats(),
            network: default_network(),
        }
    }
}

fn default_max_trials() -> usize {
    24
}
fn default_max_seconds() -> u64 {
    180
}
fn default_repeats() -> usize {
    2
}
fn default_network() -> String {
    "none".to_string()
}

fn default_version() -> u32 {
    1
}
fn default_include() -> Vec<String> {
    DEFAULT_INCLUDES.iter().map(|s| s.to_string()).collect()
}
fn default_max_file_kib() -> u64 {
    MAX_FILE_KIB_DEFAULT
}
fn default_max_session_mib() -> u64 {
    MAX_SESSION_MIB_DEFAULT
}
fn default_retention_days() -> u64 {
    RETENTION_DAYS_DEFAULT
}
fn default_capture_output() -> String {
    "summary".to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectConfig {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub project: Option<String>,
    #[serde(default = "default_include")]
    pub include: Vec<String>,
    #[serde(default)]
    pub exclude: Vec<String>,
    #[serde(default = "default_max_file_kib")]
    pub max_file_kib: u64,
    #[serde(default = "default_max_session_mib")]
    pub max_session_mib: u64,
    #[serde(default = "default_retention_days")]
    pub retention_days: u64,
    #[serde(default = "default_capture_output")]
    pub capture_output: String,
    #[serde(default)]
    pub checks: BTreeMap<String, CheckDefinition>,
    #[serde(default)]
    pub replay: ReplayPolicy,
    /// Optional declared coupled file groups (treated as indivisible units during isolation).
    #[serde(default)]
    pub linked_units: Vec<Vec<String>>,
}

impl ProjectConfig {
    pub fn validate(&self) -> AppResult<()> {
        if self.version != 1 {
            return Err(AppError::invalid(format!(
                "Unsupported aftermath.toml version {} (expected 1)",
                self.version
            )));
        }
        if self.max_file_kib == 0 || self.max_session_mib == 0 {
            return Err(AppError::invalid(
                "max_file_kib and max_session_mib must be > 0",
            ));
        }
        if self.replay.network != "none" {
            return Err(AppError::invalid(format!(
                "Replay network policy `{}` refused; only `none` is allowed in 0.1",
                self.replay.network
            )));
        }
        if self.replay.max_trials == 0 || self.replay.repeats == 0 {
            return Err(AppError::invalid(
                "replay.max_trials and replay.repeats must be >= 1",
            ));
        }
        for (name, check) in &self.checks {
            if check.argv.is_empty() {
                return Err(AppError::invalid(format!(
                    "Check `{name}` has empty argv"
                )));
            }
            if check.cwd != "." {
                validate_relative_path(&check.cwd)?;
            }
            if check.timeout_s == 0 {
                return Err(AppError::invalid(format!(
                    "Check `{name}` timeout_s must be > 0"
                )));
            }
        }
        for group in &self.linked_units {
            for p in group {
                validate_relative_path(p)?;
            }
        }
        Ok(())
    }

    /// Stable digest over untrusted config contents (command, cwd, image, capture paths, policy).
    /// Any modification forces re-consent before execution.
    pub fn canonical_digest(&self) -> AppResult<String> {
        let json = serde_json::to_vec(self)?;
        Ok(blake3_hex(&json))
    }

    pub fn check_digest(check_name: &str, def: &CheckDefinition) -> AppResult<String> {
        let json = serde_json::to_vec(&(check_name, def))?;
        Ok(blake3_hex(&json)[..16].to_string())
    }
}

pub fn load_project_config(root: &Path) -> AppResult<ProjectConfig> {
    let path = root.join("aftermath.toml");
    let raw = fs::read_to_string(&path).map_err(|e| {
        AppError::invalid(format!(
            "Could not read {}: {e}. Run `aftermath init` first.",
            path.display()
        ))
    })?;
    let cfg: ProjectConfig = toml::from_str(&raw)
        .map_err(|e| AppError::invalid(format!("Invalid {}: {e}", path.display())))?;
    cfg.validate()?;
    Ok(cfg)
}

pub fn draft_project_config_toml(project_alias: &str, check_name: &str, marker: &str) -> String {
    format!(
        r#"version = 1
project = "{project_alias}"
include = ["src/**", "tests/**", "Cargo.toml", "Cargo.lock"]
max_file_kib = {MAX_FILE_KIB_DEFAULT}
max_session_mib = {MAX_SESSION_MIB_DEFAULT}
retention_days = {RETENTION_DAYS_DEFAULT}
capture_output = "summary"

[checks.{check_name}]
argv = ["/fixture/probe", "{check_name}"]
cwd = "."
timeout_s = 15
runner_image = "aftermath-fixture:local"
expected_exit = 0
failure_marker = "{marker}"

[replay]
max_trials = 24
max_seconds = 180
repeats = 2
network = "none"
"#
    )
}

/// Write draft `aftermath.toml` only if it does not already exist. Never overwrites.
pub fn write_draft_project_config(
    root: &Path,
    project_alias: &str,
    check_name: &str,
    marker: &str,
) -> AppResult<PathBuf> {
    let path = root.join("aftermath.toml");
    if path.exists() {
        return Err(AppError::invalid(format!(
            "{} already exists; refusing to overwrite.",
            path.display()
        )));
    }
    let content = draft_project_config_toml(project_alias, check_name, marker);
    atomic_write_file(&path, content.as_bytes())?;
    Ok(path)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TrustEntry {
    pub root_id: String,
    pub config_digest: String,
    pub consented_at: String,
    pub image_ids: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TrustStore {
    #[serde(default)]
    pub entries: BTreeMap<String, TrustEntry>,
}

impl TrustStore {
    pub fn load(dirs: &AppDirs) -> AppResult<Self> {
        let path = dirs.trust_path();
        match fs::read_to_string(&path) {
            Ok(raw) => toml::from_str(&raw)
                .map_err(|e| AppError::storage(format!("Invalid trust store {}: {e}", path.display()))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(AppError::storage(format!(
                "Could not read trust store {}: {e}",
                path.display()
            ))),
        }
    }

    pub fn save(&self, dirs: &AppDirs) -> AppResult<()> {
        let raw = toml::to_string_pretty(self)
            .map_err(|e| AppError::storage(format!("Failed to encode trust store: {e}")))?;
        atomic_write_file(&dirs.trust_path(), raw.as_bytes())?;
        Ok(())
    }

    pub fn is_trusted(&self, root_id: &str, config_digest: &str) -> bool {
        self.entries
            .get(root_id)
            .is_some_and(|e| e.config_digest == config_digest)
    }

    pub fn record_trust(
        &mut self,
        root_id: String,
        config_digest: String,
        consented_at: String,
        image_ids: BTreeMap<String, String>,
    ) {
        self.entries.insert(
            root_id.clone(),
            TrustEntry {
                root_id,
                config_digest,
                consented_at,
                image_ids,
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn appearance_preserves_unknown_keys_and_detects_concurrency() {
        let tmp = tempdir().unwrap();
        let dirs = AppDirs::from_root(tmp.path());
        fs::create_dir_all(&dirs.config_dir).unwrap();
        let seed = "version = 1\ntheme = \"event-horizon\"\ncustom_note = \"keep-me\"\n";
        fs::write(dirs.appearance_path(), seed).unwrap();

        let loaded = load_appearance(&dirs);
        assert_eq!(loaded.config.theme, "event-horizon");
        let mut next = loaded.config.clone();
        next.theme = "hourglass".to_string();

        // Concurrent edit simulation
        fs::write(
            dirs.appearance_path(),
            "version = 1\ntheme = \"nebula\"\ncustom_note = \"keep-me\"\n",
        )
        .unwrap();
        let conflict = save_appearance(&dirs, &next, loaded.raw_hash.as_deref());
        assert!(matches!(conflict, SaveAppearanceOutcome::Conflict { .. }));

        // Fresh reload then save preserves custom_note
        let fresh = load_appearance(&dirs);
        assert_eq!(fresh.config.theme, "nebula");
        let mut next2 = fresh.config.clone();
        next2.theme = "hourglass".to_string();
        let saved = save_appearance(&dirs, &next2, fresh.raw_hash.as_deref());
        assert!(matches!(saved, SaveAppearanceOutcome::Saved { .. }));
        let written = fs::read_to_string(dirs.appearance_path()).unwrap();
        assert!(written.contains("theme = \"hourglass\""));
        assert!(written.contains("custom_note = \"keep-me\""));
    }

    #[test]
    fn missing_saved_theme_falls_back_without_overwriting() {
        let tmp = tempdir().unwrap();
        let dirs = AppDirs::from_root(tmp.path());
        fs::create_dir_all(&dirs.config_dir).unwrap();
        let raw = "version = 1\ntheme = \"nonexistent-theme\"\n";
        fs::write(dirs.appearance_path(), raw).unwrap();

        let loaded = load_appearance(&dirs);
        assert_eq!(loaded.config.theme, "event-horizon");
        assert!(loaded.warning.unwrap().contains("nonexistent-theme"));
        assert_eq!(fs::read_to_string(dirs.appearance_path()).unwrap(), raw);
    }

    #[test]
    fn init_refuses_overwrite_and_rejects_network_not_none() {
        let tmp = tempdir().unwrap();
        write_draft_project_config(tmp.path(), "demo", "itinerary", "CACHE_MISS").unwrap();
        assert!(write_draft_project_config(tmp.path(), "demo", "itinerary", "CACHE_MISS").is_err());

        fs::write(
            tmp.path().join("aftermath.toml"),
            "version = 1\n[replay]\nnetwork = \"bridge\"\n",
        )
        .unwrap();
        assert!(load_project_config(tmp.path()).is_err());
    }
}
