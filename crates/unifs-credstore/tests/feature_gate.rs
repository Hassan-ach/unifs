#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::path::PathBuf;
use std::process::Command;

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
    let probe_dir = std::env::temp_dir().join(format!("unifs-credstore-probe-{name}-{unique}"));
    if probe_dir.exists() {
        fs::remove_dir_all(&probe_dir).unwrap();
    }
    fs::create_dir_all(probe_dir.join("src")).unwrap();
    fs::write(
        probe_dir.join("Cargo.toml"),
        format!(
            "[package]\nname = \"unifs_credstore_probe\"\nversion = \"0.0.0\"\nedition = \"2021\"\n\
             [dependencies]\nunifs-credstore = {{ path = \"{crate_path}\", default-features = false }}\n\
             [workspace]\n"
        ),
    )
    .unwrap();
    fs::write(probe_dir.join("src/main.rs"), source).unwrap();

    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let mut command = Command::new(cargo);
    command.current_dir(&probe_dir).env("CARGO_TARGET_DIR", probe_dir.join("target"));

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
fn logical_keys_unavailable_without_test_util() {
    let (ok, output) = probe(
        "logical-keys",
        "fn main() { let _ = unifs_credstore::MemoryCredStore::new().logical_keys(); }\n",
    );
    assert!(!ok, "logical_keys compiled without test-util: {output}");
    assert!(
        output.contains("logical_keys") || output.contains("test-util"),
        "unexpected compile failure: {output}"
    );
}
