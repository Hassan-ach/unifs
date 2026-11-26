#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

//! spec §4.2: with this crate's `test-util` feature off, the fixed RNG and the
//! failing RNG are absent while the manual clock stays available.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

/// Compiles a tiny consumer crate against this crate without `test-util`.
/// Returns `(succeeded, combined_output)`.
fn probe(name: &str, source: &str) -> (bool, String) {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let crate_path = manifest_dir.to_string_lossy().replace('\\', "\\\\");
    let unique = format!(
        "{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    );
    let probe_dir = std::env::temp_dir().join(format!("unifs-testkit-probe-{name}-{unique}"));
    if probe_dir.exists() {
        fs::remove_dir_all(&probe_dir).unwrap();
    }
    fs::create_dir_all(probe_dir.join("src")).unwrap();
    fs::write(
        probe_dir.join("Cargo.toml"),
        format!(
            "[package]\nname = \"unifs_testkit_probe\"\nversion = \"0.0.0\"\nedition = \"2021\"\n\
             [dependencies]\nunifs-testkit = {{ path = \"{crate_path}\" }}\n\
             [workspace]\n"
        ),
    )
    .unwrap();
    fs::write(probe_dir.join("src/main.rs"), source).unwrap();

    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let mut command = Command::new(cargo);
    command.current_dir(&probe_dir).env("CARGO_TARGET_DIR", probe_dir.join("target"));
    // A parent `cargo test --features ...` can leak feature flags into the test
    // process; clear them so the probe really builds with default features off.
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("CARGO_FEATURE_") {
            command.env_remove(key);
        }
    }
    let output = command
        .args(["check", "--offline"])
        .output()
        .unwrap_or_else(|e| panic!("failed to run cargo check: {e}"));
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    fs::remove_dir_all(&probe_dir).unwrap();
    (output.status.success(), combined)
}

#[test]
fn manual_clock_stays_available_without_test_util() {
    let (ok, output) =
        probe("manual-clock", "fn main() { let _ = unifs_testkit::build_manual_clock(0); }\n");
    assert!(ok, "manual clock probe failed without test-util: {output}");
}

#[test]
fn fixed_rng_unavailable_without_test_util() {
    let (ok, output) =
        probe("fixed-rng", "fn main() { let _ = unifs_testkit::build_fixed_rng(1); }\n");
    assert!(!ok, "fixed RNG compiled without test-util: {output}");
    assert!(
        output.contains("unresolved") || output.contains("build_fixed_rng"),
        "unexpected compile failure: {output}"
    );
}

#[test]
fn failing_rng_unavailable_without_test_util() {
    let (ok, output) =
        probe("failing-rng", "fn main() { let _ = unifs_testkit::build_failing_rng(); }\n");
    assert!(!ok, "failing RNG compiled without test-util: {output}");
    assert!(
        output.contains("unresolved") || output.contains("build_failing_rng"),
        "unexpected compile failure: {output}"
    );
}
