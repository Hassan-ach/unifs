#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

//! spec §2.1, §11: the dependency script fails a normal edge from a workspace
//! package to `unifs-testkit`, accepts this crate's dev edge, and still accepts
//! this repository's own tree.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Copies the real dependency script into a fresh fake workspace and runs it
/// there. Returns `(succeeded, combined_output)` (spec §11).
fn run_script(members: &[(&str, &str)]) -> (bool, String) {
    let unique = format!(
        "{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    );
    let workspace = std::env::temp_dir().join(format!("unifs-dep-rules-{unique}"));
    fs::create_dir_all(workspace.join("scripts")).unwrap();

    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let script_source = manifest.join("../../scripts/check-dependency-rules.sh");
    let script_text = fs::read_to_string(&script_source).expect("the real script is readable");
    let script = workspace.join("scripts/check-dependency-rules.sh");
    fs::write(&script, script_text).unwrap();

    let mut names = Vec::new();
    for (name, manifest_text) in members {
        let crate_dir = workspace.join(name);
        fs::create_dir_all(&crate_dir).unwrap();
        fs::write(crate_dir.join("Cargo.toml"), manifest_text).unwrap();
        fs::create_dir_all(crate_dir.join("src")).unwrap();
        fs::write(crate_dir.join("src/lib.rs"), "").unwrap();
        names.push(*name);
    }
    let members_list =
        names.iter().map(|name| format!("\"{name}\"")).collect::<Vec<_>>().join(", ");
    fs::write(
        workspace.join("Cargo.toml"),
        format!("[workspace]\nmembers = [{members_list}]\nresolver = \"2\"\n"),
    )
    .unwrap();

    let mut command = Command::new("bash");
    command
        .arg("scripts/check-dependency-rules.sh")
        .current_dir(&workspace)
        .env("CARGO_NET_OFFLINE", "true");
    // A parent `cargo test --features ...` can leak feature flags into the
    // script's cargo calls; clear them (see support's feature gate test).
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("CARGO_FEATURE_") {
            command.env_remove(key);
        }
    }
    let output =
        command.output().unwrap_or_else(|error| panic!("failed to run the script: {error}"));
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    fs::remove_dir_all(&workspace).unwrap();
    (output.status.success(), combined)
}

fn testkit_manifest() -> &'static str {
    "[package]\nname = \"unifs-testkit\"\nversion = \"0.0.0\"\nedition = \"2021\"\n[lib]\npath = \"lib.rs\"\n"
}

#[test]
fn a_normal_edge_to_testkit_fails_the_script() {
    let consumer = concat!(
        "[package]\nname = \"unifs-consumer\"\nversion = \"0.0.0\"\nedition = \"2021\"\n",
        "[dependencies]\nunifs-testkit = { path = \"../unifs-testkit\" }\n"
    );
    let (ok, output) =
        run_script(&[("unifs-testkit", testkit_manifest()), ("unifs-consumer", consumer)]);
    assert!(!ok, "a normal edge to unifs-testkit must fail: {output}");
    assert!(output.contains("rule 4"), "the failure names the rule: {output}");
    assert!(output.contains("unifs-testkit"), "the failure names the crate: {output}");
}

#[test]
fn a_dev_edge_to_testkit_is_accepted() {
    let consumer = concat!(
        "[package]\nname = \"unifs-consumer\"\nversion = \"0.0.0\"\nedition = \"2021\"\n",
        "[dev-dependencies]\nunifs-testkit = { path = \"../unifs-testkit\" }\n"
    );
    let (ok, output) =
        run_script(&[("unifs-testkit", testkit_manifest()), ("unifs-consumer", consumer)]);
    assert!(ok, "a dev edge to unifs-testkit is accepted: {output}");
}

#[test]
fn this_repositorys_own_tree_is_accepted() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let script = repo.join("scripts/check-dependency-rules.sh");
    let output = Command::new("bash")
        .arg(script)
        .current_dir(repo)
        .env("CARGO_NET_OFFLINE", "true")
        .output()
        .unwrap_or_else(|error| panic!("failed to run the script: {error}"));
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.status.success(), "this repository passes: {combined}");
    // This crate's dev edge to unifs-provider-mock stays accepted (spec §11).
    assert!(combined.contains("OK"), "the script reports OK: {combined}");
}
