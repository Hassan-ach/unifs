//! Security and dependency gate for specs/unifs-oauth-kit.md §11
//! micro-feature 16 (§9, §10, §4.4).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fmt::Debug;
use std::fs;
use std::path::Path;
use std::process::Command;

use unifs_oauth_kit::{Error, ErrorDetail, ReadOutcome, SecretValue, WaitEvent, WaitMachine};

/// Sample material that must never appear in any rendering (§9).
const SAMPLE_CODE: &str = "4/0AQSTgQPsecret-code-value";
const SAMPLE_VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
const SAMPLE_STATE: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
const SAMPLE_URL: &str = "http://127.0.0.1:49152/oauth/callback";
const SAMPLE_PATH: &str = "/oauth/callback";

/// The secret wrapper renders as `[redacted]` under every Debug form (§9).
#[test]
fn secret_value_debug_is_redacted() {
    let secret = SecretValue::from_bytes(SAMPLE_VERIFIER.as_bytes().to_vec());
    assert_eq!(format!("{:?}", &secret as &dyn Debug), "[redacted]");
    assert_eq!(format!("{secret:?}"), "[redacted]");
    assert_eq!(format!("{secret:#?}"), "[redacted]");
}

/// The wait machine holds the expected state as a secret: no rendering of
/// the machine contains it (§9).
#[test]
fn wait_machine_renderings_carry_no_state() {
    let state = SecretValue::from_bytes(SAMPLE_STATE.as_bytes().to_vec());
    let machine = WaitMachine::new(SAMPLE_PATH, &state);
    for rendering in [format!("{machine:?}"), format!("{machine:#?}")] {
        assert!(!rendering.contains(SAMPLE_STATE), "rendering leaked the state: {rendering}");
    }
}

/// The request bytes and the events that carry them render no request data:
/// the request target holds the code and the state (§9).
#[test]
fn request_renderings_carry_no_code_or_state() {
    let request = format!(
        "GET {SAMPLE_PATH}?code={SAMPLE_CODE}&state={SAMPLE_STATE} HTTP/1.1\r\nHost: x\r\n\r\n"
    )
    .into_bytes();
    // A byte-vector Debug prints the decimal bytes of the whole request, so
    // the dump is the disclosure to test for (§9).
    let byte_dump = format!("{request:?}");
    let outcome = ReadOutcome::Complete(SecretValue::from_bytes(request.clone()));
    let event = WaitEvent::RequestBytesComplete(SecretValue::from_bytes(request));
    for rendering in [
        format!("{outcome:?}"),
        format!("{outcome:#?}"),
        format!("{event:?}"),
        format!("{event:#?}"),
    ] {
        assert!(!rendering.contains(&byte_dump), "rendering leaked the request: {rendering}");
    }
}

/// Rendered Debug and Display of every error contain no sample code,
/// verifier, state or URL (§9).
#[test]
fn error_renderings_carry_no_secret_material() {
    let samples: Vec<Error> = vec![
        Error::pkce_verifier_invalid(ErrorDetail::Length, 43),
        Error::pkce_verifier_invalid(ErrorDetail::Alphabet, 43),
        Error::redirect_path_invalid(43),
        Error::listener_bind_failed(),
        Error::listener_io_failed(),
        Error::listener_runtime_unavailable(),
        Error::wait_timeout(),
        Error::wait_cancelled(),
        Error::browser_failed(),
        Error::redirect_denied(),
        Error::state_mismatch(),
        Error::redirect_malformed(),
    ];
    for err in &samples {
        for rendering in [format!("{err:?}"), format!("{err}"), format!("{err:#?}")] {
            for leak in [SAMPLE_CODE, SAMPLE_VERIFIER, SAMPLE_STATE, SAMPLE_URL, SAMPLE_PATH] {
                assert!(!rendering.contains(leak), "rendering leaked {leak}: {rendering}");
            }
        }
    }
}

/// Logging crates that must never appear in the resolved graph (§9;
/// technical-spec.md §4.4).
const LOGGING_CRATES: &[&str] = &[
    "log",
    "tracing",
    "tracing-core",
    "tracing-attributes",
    "tracing-log",
    "tracing-subscriber",
    "slog",
    "env_logger",
];

/// The logging crates present in `cargo tree` output, one package per line.
fn logging_crates_in(tree: &str) -> Vec<&str> {
    tree.lines()
        .filter_map(|line| {
            let line = line.trim();
            let name = line.split_whitespace().next()?;
            LOGGING_CRATES.contains(&name).then_some(name)
        })
        .collect()
}

/// The gate is not vacuous: a resolved line for `log` or `tracing` is
/// rejected (§9).
#[test]
fn the_logging_gate_rejects_a_logging_crate() {
    assert_eq!(logging_crates_in("log v0.4.22\n"), vec!["log"]);
    assert_eq!(logging_crates_in("tracing-core v0.1.34\n"), vec!["tracing-core"]);
    assert!(logging_crates_in("tokio v1.54.1\nsha2 v0.10.9\n").is_empty());
}

/// The crate's resolved dependency graph has no logging crate, including
/// transitively (§9; technical-spec.md §4.4). The manifest check alone would
/// miss a transitive crate or a table-form dependency.
#[test]
fn no_logging_dependency_in_the_resolved_graph() {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned());
    let output = Command::new(cargo)
        .args([
            "tree",
            "-p",
            "unifs-oauth-kit",
            "--edges",
            "normal,build",
            "--prefix",
            "none",
            "--locked",
        ])
        .output()
        .expect("cargo tree must run");
    assert!(
        output.status.success(),
        "cargo tree failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let tree = String::from_utf8_lossy(&output.stdout);
    let logging = logging_crates_in(&tree);
    assert!(logging.is_empty(), "logging crates in the resolved graph: {logging:?}\n{tree}");
}

/// The dependency manifest matches §10 exactly: only the workspace crates
/// and the external crates of section 10, in the right sections.
#[test]
fn dependency_manifest_matches_section_10() {
    let manifest = fs::read_to_string("Cargo.toml").unwrap();
    let (deps, dev_deps) = split_sections(&manifest, &["[dependencies]", "[dev-dependencies]"]);
    let mut deps: Vec<&str> = deps.iter().map(|(k, _)| *k).collect();
    let mut dev_deps: Vec<&str> = dev_deps.iter().map(|(k, _)| *k).collect();
    deps.sort_unstable();
    dev_deps.sort_unstable();
    // §10: tokio (default adapter only), open, sha2, zeroize, thiserror,
    // base64, subtle, percent-encoding, and the two workspace crates.
    assert_eq!(
        deps,
        vec![
            "base64",
            "open",
            "percent-encoding",
            "sha2",
            "subtle",
            "thiserror",
            "tokio",
            "unifs-support",
            "unifs-types",
            "zeroize",
        ]
    );
    // §10: proptest and the test-util feature of unifs-support, dev only.
    assert_eq!(dev_deps, vec!["proptest", "unifs-support"]);
}

/// The `test-util` feature of unifs-support is enabled only in the
/// dev-dependency section, so non-dev builds never get it (§1.2, §10, B20).
#[test]
fn test_util_is_dev_only() {
    let manifest = fs::read_to_string("Cargo.toml").unwrap();
    let (deps, _dev) = split_sections(&manifest, &["[dependencies]", "[dev-dependencies]"]);
    for (name, body) in &deps {
        assert!(
            !(name.contains("unifs-support") && body.contains("test-util")),
            "test-util enabled outside dev builds"
        );
    }
    assert!(manifest.contains("features = [\"test-util\"]"), "test-util gate missing");
}

/// No `unsafe` code anywhere in the crate sources or tests (§1.2; workspace
/// lints forbid it, this text gate guards the whole tree). The needles are
/// built at compile time so this gate never matches its own source.
#[test]
fn no_unsafe_in_sources() {
    let spaced = concat!("unsa", "fe ");
    let braced = concat!("unsa", "fe{");
    for root in ["src", "tests"] {
        scan_rust_files(Path::new(root), &[spaced, braced]);
    }
}

/// Recursively scans one tree for the forbidden needles.
fn scan_rust_files(dir: &Path, needles: &[&str]) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            scan_rust_files(&path, needles);
            continue;
        }
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let text = fs::read_to_string(&path).unwrap();
        for needle in needles {
            assert!(!text.contains(needle), "forbidden construct in {}", path.display());
        }
    }
}

/// A dependency section parsed as ordered (name, full-entry) pairs.
type Section<'a> = Vec<(&'a str, String)>;

/// Splits the manifest into the two dependency sections as ordered
/// (name, full-entry) pairs.
fn split_sections<'a>(manifest: &'a str, headers: &[&str]) -> (Section<'a>, Section<'a>) {
    let mut current: Option<usize> = None;
    let mut deps: Section = Vec::new();
    let mut dev_deps: Section = Vec::new();
    for line in manifest.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            current = headers.iter().position(|h| *h == trimmed);
            continue;
        }
        if current.is_none() || trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some((name, _rest)) = trimmed.split_once('=') {
            let entry = line.to_owned();
            match current.unwrap() {
                0 => deps.push((name.trim(), entry)),
                1 => dev_deps.push((name.trim(), entry)),
                _ => unreachable!(),
            }
        }
    }
    (deps, dev_deps)
}
