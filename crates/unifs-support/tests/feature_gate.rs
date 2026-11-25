//! Release must not expose `test-util` RNG and validated values must be immutable
//! (specs/unifs-support.md §6.4, §9, §11 MF15).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::path::PathBuf;
use std::process::Command;

/// Compiles a tiny consumer crate against this crate with `default-features = false`.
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
    let probe_dir = std::env::temp_dir().join(format!("unifs-support-probe-{name}-{unique}"));
    if probe_dir.exists() {
        fs::remove_dir_all(&probe_dir).unwrap();
    }
    fs::create_dir_all(probe_dir.join("src")).unwrap();
    fs::write(
        probe_dir.join("Cargo.toml"),
        format!(
            "[package]\nname = \"unifs_support_probe\"\nversion = \"0.0.0\"\nedition = \"2021\"\n\
             [dependencies]\nunifs-support = {{ path = \"{crate_path}\", default-features = false }}\n\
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
fn check_without_test_util_feature() {
    let (ok, output) =
        probe("release-check", "fn main() { let _ = unifs_support::AppConfig::defaults(); }\n");
    assert!(ok, "release-style check failed: {output}");
}

#[test]
fn fixed_seed_rng_unavailable_without_test_util() {
    let (ok, output) = probe(
        "fixed-seed-rng",
        "use unifs_support::test_util::FixedSeedRng;\nfn main() { let _ = FixedSeedRng::new(1); }\n",
    );
    assert!(!ok, "fixed-seed RNG compiled without test-util: {output}");
    assert!(
        output.contains("test_util") || output.contains("unresolved import"),
        "unexpected compile failure: {output}"
    );
}

#[test]
fn validated_values_have_no_public_fields() {
    let (ok, output) = probe(
        "private-fields",
        "use unifs_support::{AppConfig, Error, RetryPolicy};\n\
         fn main() {\n\
         \x20   let mut config = AppConfig::defaults();\n\
         \x20   config.argon2_memory_kib = 1;\n\
         \x20   let policy = RetryPolicy::from(&config);\n\
         \x20   let _ = policy.backoff_base;\n\
         \x20   let error = Error::parse();\n\
         \x20   let _ = error.code;\n\
         }\n",
    );
    assert!(!ok, "validated values expose mutable fields: {output}");
    assert!(output.contains("field"), "unexpected compile failure: {output}");
}
