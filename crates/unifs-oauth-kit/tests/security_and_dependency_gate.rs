#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fmt::Debug;
use std::fs;
use std::path::Path;
use std::process::Command;

use unifs_oauth_kit::{Error, ErrorDetail, ReadOutcome, SecretValue, WaitEvent, WaitMachine};

const SAMPLE_CODE: &str = "4/0AQSTgQPsecret-code-value";
const SAMPLE_VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
const SAMPLE_STATE: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
const SAMPLE_URL: &str = "http://127.0.0.1:49152/oauth/callback";
const SAMPLE_PATH: &str = "/oauth/callback";

#[test]
fn secret_value_debug_is_redacted() {
    let secret = SecretValue::from_bytes(SAMPLE_VERIFIER.as_bytes().to_vec());
    assert_eq!(format!("{:?}", &secret as &dyn Debug), "[redacted]");
    assert_eq!(format!("{secret:?}"), "[redacted]");
    assert_eq!(format!("{secret:#?}"), "[redacted]");
}

#[test]
fn wait_machine_renderings_carry_no_state() {
    let state = SecretValue::from_bytes(SAMPLE_STATE.as_bytes().to_vec());
    let machine = WaitMachine::new(SAMPLE_PATH, &state);
    for rendering in [format!("{machine:?}"), format!("{machine:#?}")] {
        assert!(!rendering.contains(SAMPLE_STATE), "rendering leaked the state: {rendering}");
    }
}

#[test]
fn request_renderings_carry_no_code_or_state() {
    let request = format!(
        "GET {SAMPLE_PATH}?code={SAMPLE_CODE}&state={SAMPLE_STATE} HTTP/1.1\r\nHost: x\r\n\r\n"
    )
    .into_bytes();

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

fn logging_crates_in(tree: &str) -> Vec<&str> {
    tree.lines()
        .filter_map(|line| {
            let line = line.trim();
            let name = line.split_whitespace().next()?;
            LOGGING_CRATES.contains(&name).then_some(name)
        })
        .collect()
}

#[test]
fn the_logging_gate_rejects_a_logging_crate() {
    assert_eq!(logging_crates_in("log v0.4.22\n"), vec!["log"]);
    assert_eq!(logging_crates_in("tracing-core v0.1.34\n"), vec!["tracing-core"]);
    assert!(logging_crates_in("tokio v1.54.1\nsha2 v0.10.9\n").is_empty());
}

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

#[test]
fn dependency_manifest_matches_expected_packages() {
    let manifest = fs::read_to_string("Cargo.toml").unwrap();
    let (deps, dev_deps) = split_sections(&manifest, &["[dependencies]", "[dev-dependencies]"]);
    let mut deps: Vec<&str> = deps.iter().map(|(k, _)| *k).collect();
    let mut dev_deps: Vec<&str> = dev_deps.iter().map(|(k, _)| *k).collect();
    deps.sort_unstable();
    dev_deps.sort_unstable();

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

    assert_eq!(dev_deps, vec!["proptest", "unifs-support"]);
}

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

#[test]
fn no_unsafe_in_sources() {
    let spaced = concat!("unsa", "fe ");
    let braced = concat!("unsa", "fe{");
    for root in ["src", "tests"] {
        scan_rust_files(Path::new(root), &[spaced, braced]);
    }
}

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

type Section<'a> = Vec<(&'a str, String)>;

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
