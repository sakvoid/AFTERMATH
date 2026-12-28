use std::fs;
use std::path::Path;
use std::process::Command;

use crate::config::write_draft_project_config;
use crate::error::{AppError, AppResult};

pub const ITINERARY_CACHE_FAIL: &str = r#"// itinerary cache lookup
pub const CACHE_KEY_PREFIX: &str = "itin_v1";

pub fn key_for_route(origin: &str, _dest: &str) -> String {
    format!("{}:{}", CACHE_KEY_PREFIX, origin) // bug: missing dest
}
"#;

pub const ITINERARY_CACHE_PASS: &str = r#"// itinerary cache lookup
pub const CACHE_KEY_PREFIX: &str = "itin_v2";

pub fn key_for_route(origin: &str, dest: &str) -> String {
    format!("{}:{}:{}", CACHE_KEY_PREFIX, origin, dest)
}
"#;

pub const ITINERARY_ROUTES_FAIL: &str = r#"pub fn build_route(_origin: &str, _dest: &str) -> Vec<&'static str> {
    vec!["HUB", "EXPRESS"]
}
"#;

pub const ITINERARY_ROUTES_PASS: &str = r#"// Clarified route helper comment during debugging
pub fn build_route(_origin: &str, _dest: &str) -> Vec<&'static str> {
    vec!["HUB", "EXPRESS"]
}
"#;

/// Create a real temporary Git fixture repository demonstrating the M1/M2 itinerary scenario.
pub fn init_itinerary_fixture(dir: &Path) -> AppResult<()> {
    fs::create_dir_all(dir.join("src"))?;
    fs::create_dir_all(dir.join("tests"))?;

    fs::write(dir.join("src/cache.rs"), ITINERARY_CACHE_FAIL)?;
    fs::write(dir.join("src/routes.rs"), ITINERARY_ROUTES_FAIL)?;
    fs::write(
        dir.join("tests/itinerary.rs"),
        "// itinerary test fixture\npub fn check_marker() -> &'static str { \"CACHE_MISS\" }\n",
    )?;
    fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"itinerary-fixture\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )?;
    fs::write(
        dir.join("Cargo.lock"),
        "# Fixture lockfile placeholder\nversion = 3\n",
    )?;
    fs::write(dir.join(".gitignore"), "target/\n.env\n")?;
    write_draft_project_config(dir, "itinerary-svc", "itinerary", "CACHE_MISS")?;

    run_git(dir, &["init"])?;
    run_git(dir, &["config", "user.email", "fixture@aftermath.local"])?;
    run_git(dir, &["config", "user.name", "AFTERMATH Fixture"])?;
    run_git(
        dir,
        &[
            "add",
            "src",
            "tests",
            "Cargo.toml",
            "Cargo.lock",
            ".gitignore",
            "aftermath.toml",
        ],
    )?;
    run_git(
        dir,
        &["commit", "-m", "fixture: initial failing itinerary state"],
    )?;
    Ok(())
}

/// Apply the passing itinerary edits (cache key fix + irrelevant route comment) without committing.
pub fn apply_itinerary_pass_edits(dir: &Path) -> AppResult<()> {
    fs::write(dir.join("src/cache.rs"), ITINERARY_CACHE_PASS)?;
    fs::write(dir.join("src/routes.rs"), ITINERARY_ROUTES_PASS)?;
    Ok(())
}

fn run_git(dir: &Path, args: &[&str]) -> AppResult<()> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .map_err(|e| AppError::runner(format!("Git CLI unavailable: {e}")))?;
    if !out.status.success() {
        return Err(AppError::runner(format!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr)
        )));
    }
    Ok(())
}
