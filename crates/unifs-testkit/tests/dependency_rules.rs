#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

//! spec §2.1, §11: the dependency script fails a normal edge from a workspace
//! package to `unifs-testkit`, accepts this crate's dev edge, still accepts
//! this repository's own tree, and fails closed when it cannot inspect a
//! package.

#[cfg(unix)]
use std::ffi::OsStr;
#[cfg(unix)]
use std::fs;
#[cfg(unix)]
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::process::Command;

/// Copies the real dependency script into a fresh fake workspace and writes
/// one crate per member. Returns the workspace directory (spec §11).
#[cfg(unix)]
fn make_workspace(members: &[(&str, &str)]) -> PathBuf {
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
    fs::write(workspace.join("scripts/check-dependency-rules.sh"), script_text).unwrap();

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
    workspace
}

/// Runs the script inside `workspace`. `path` replaces `PATH` when given, so a
/// test can put a fake `cargo` in front of the real one. Returns
/// `(succeeded, combined_output)` (spec §11).
#[cfg(unix)]
fn run_script_at(workspace: &Path, path: Option<&OsStr>) -> (bool, String) {
    let mut command = Command::new("bash");
    command
        .arg("scripts/check-dependency-rules.sh")
        .current_dir(workspace)
        .env("CARGO_NET_OFFLINE", "true");
    if let Some(path) = path {
        command.env("PATH", path);
    }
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
    (output.status.success(), combined)
}

/// Runs the script in a fresh workspace that is removed afterwards.
#[cfg(unix)]
fn run_script(members: &[(&str, &str)]) -> (bool, String) {
    let workspace = make_workspace(members);
    let result = run_script_at(&workspace, None);
    fs::remove_dir_all(&workspace).unwrap();
    result
}

#[cfg(unix)]
fn testkit_manifest() -> &'static str {
    "[package]\nname = \"unifs-testkit\"\nversion = \"0.0.0\"\nedition = \"2021\"\n[lib]\npath = \"lib.rs\"\n"
}

#[cfg(unix)]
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

#[cfg(unix)]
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

/// A manifest `cargo metadata` cannot read must fail the script instead of
/// leaving it with no packages to check (§3.2 rule 5).
#[cfg(unix)]
#[test]
fn a_manifest_cargo_cannot_read_fails_the_script() {
    let workspace = make_workspace(&[("unifs-testkit", testkit_manifest())]);
    fs::write(workspace.join("Cargo.toml"), "[workspace\nmembers = [\"unifs-testkit\"]\n").unwrap();
    let (ok, output) = run_script_at(&workspace, None);
    fs::remove_dir_all(&workspace).unwrap();
    assert!(!ok, "the script must not pass when cargo metadata fails: {output}");
    assert!(output.contains("cargo metadata failed"), "the failure names the cause: {output}");
}

/// A package the script cannot inspect must be a violation: otherwise a
/// broken or ambiguous `cargo tree` silently satisfies every rule (§3.2
/// rule 5).
#[cfg(unix)]
#[test]
fn an_uninspectable_package_fails_the_script() {
    use std::os::unix::fs::PermissionsExt;

    let workspace = make_workspace(&[("unifs-testkit", testkit_manifest())]);
    let shim_dir = workspace.join("shim");
    fs::create_dir_all(&shim_dir).unwrap();
    let shim = shim_dir.join("cargo");
    fs::write(
        &shim,
        format!(
            "#!/usr/bin/env bash\n\
             if [[ \"${{1:-}}\" == metadata ]]; then exec \"{}\" \"$@\"; fi\n\
             echo 'cargo tree is broken in this test' >&2\n\
             exit 1\n",
            env!("CARGO")
        ),
    )
    .unwrap();
    fs::set_permissions(&shim, fs::Permissions::from_mode(0o755)).unwrap();

    let mut entries = vec![shim_dir];
    entries.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()));
    let path = std::env::join_paths(entries).unwrap();
    let (ok, output) = run_script_at(&workspace, Some(&path));
    fs::remove_dir_all(&workspace).unwrap();
    assert!(!ok, "a rule that cannot be verified must fail the script: {output}");
    assert!(output.contains("cannot verify"), "the failure names the cause: {output}");
}

#[cfg(unix)]
#[test]
fn this_repositorys_own_tree_is_accepted() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let script = repo.join("scripts/check-dependency-rules.sh");
    // No `CARGO_NET_OFFLINE` here: this test runs `cargo metadata` on the real
    // repo, which resolves target-specific deps (e.g. `wasi` via `mio` under
    // `cfg(target_os = "wasi")`). The sparse registry index entry for a
    // target-specific dep may not be cached in CI, so offline mode would fail
    // with "failed to download … but --offline was specified". The fake
    // workspace tests below still use offline mode because their manifests have
    // no external deps.
    let output = Command::new("bash")
        .arg(script)
        .current_dir(repo)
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
    // Every workspace member is inspected: a `cargo tree` that fails for a
    // package leaves its rules unchecked and must not pass silently (§3.2).
    assert!(
        !combined.contains("cannot verify"),
        "every workspace member is inspected without a cargo tree failure: {combined}"
    );
}
