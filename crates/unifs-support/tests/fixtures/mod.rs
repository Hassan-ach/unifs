//! Text fixtures (specs/unifs-support.md §12).

use std::fs;
use std::path::PathBuf;

use unifs_support::RetryAction;
use unifs_types::ErrorKind;

fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

pub fn parse_default_values() -> Vec<(String, u64)> {
    let text = fs::read_to_string(fixture_dir().join("default_values.txt")).unwrap();
    text.lines()
        .filter_map(|line| {
            let (key, val) = line.split_once(' ')?;
            Some((key.to_owned(), val.parse().ok()?))
        })
        .collect()
}

pub fn fixed_seed_seed() -> u64 {
    parse_fixed_seed().0
}

pub fn fixed_seed_bytes16() -> [u8; 16] {
    parse_fixed_seed().1
}

pub fn fixed_seed_u64_1() -> u64 {
    parse_fixed_seed().2
}

pub fn fixed_seed_u64_2() -> u64 {
    parse_fixed_seed().3
}

/// Expected jittered delays for attempts 0..=4 with the default policy (spec §11 MF14).
pub fn expected_jitters() -> Vec<u64> {
    let text = fs::read_to_string(fixture_dir().join("fixed_seed.txt")).unwrap();
    let mut values: Vec<(u32, u64)> = text
        .lines()
        .filter_map(|line| {
            let (key, val) = line.split_once(' ')?;
            let attempt = key.strip_prefix("jitter_")?.parse().ok()?;
            Some((attempt, val.parse().ok()?))
        })
        .collect();
    values.sort_by_key(|(attempt, _)| *attempt);
    values.into_iter().map(|(_, value)| value).collect()
}

fn parse_fixed_seed() -> (u64, [u8; 16], u64, u64) {
    let text = fs::read_to_string(fixture_dir().join("fixed_seed.txt")).unwrap();
    let mut seed = 0u64;
    let mut bytes16 = [0u8; 16];
    let mut u64_1 = 0u64;
    let mut u64_2 = 0u64;
    for line in text.lines() {
        let Some((key, val)) = line.split_once(' ') else {
            continue;
        };
        match key {
            "seed" => seed = val.parse().unwrap(),
            "bytes16" => hex_decode_to_slice(val, &mut bytes16).unwrap(),
            "u64_1" => u64_1 = val.parse().unwrap(),
            "u64_2" => u64_2 = val.parse().unwrap(),
            _ => {}
        }
    }
    (seed, bytes16, u64_1, u64_2)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryRow {
    pub kind: ErrorKind,
    pub attempt: u32,
    pub retry_after: Option<u64>,
    pub expected: RetryAction,
}

pub fn parse_retry_table() -> Vec<RetryRow> {
    parse_retry_text(include_str!("retry_table.txt"))
}

fn parse_retry_text(text: &str) -> Vec<RetryRow> {
    text.lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|line| {
            let parts: Vec<_> = line.split_whitespace().collect();
            let kind_token = parts.first().unwrap_or_else(|| panic!("missing kind in row: {line}"));
            let kind = match *kind_token {
                "Transient" => ErrorKind::Transient,
                "RateLimited" => ErrorKind::RateLimited,
                "AuthExpired" => ErrorKind::AuthExpired,
                "UserActionRequired" => ErrorKind::UserActionRequired,
                "QuotaExceeded" => ErrorKind::QuotaExceeded,
                "NotFound" => ErrorKind::NotFound,
                "Integrity" => ErrorKind::Integrity,
                "Conflict" => ErrorKind::Conflict,
                "Bug" => ErrorKind::Bug,
                other => panic!("unknown kind {other}"),
            };
            let attempt_token =
                parts.get(1).unwrap_or_else(|| panic!("missing attempt in row: {line}"));
            let attempt: u32 = attempt_token.parse().unwrap();
            let retry_after_token =
                parts.get(2).unwrap_or_else(|| panic!("missing retry_after in row: {line}"));
            let retry_after = match *retry_after_token {
                "-" => None,
                v => Some(v.parse().unwrap()),
            };
            let expected_token =
                parts.get(3).unwrap_or_else(|| panic!("missing expected action in row: {line}"));
            let expected = match *expected_token {
                "Retry" => RetryAction::Retry { delay_ms: 0 },
                "Wait" => RetryAction::Wait { delay_ms: retry_after.unwrap_or(0) },
                "Fail" => RetryAction::Fail,
                "UserActionRequired" => RetryAction::UserActionRequired,
                other => panic!("unknown action {other}"),
            };
            RetryRow { kind, attempt, retry_after, expected }
        })
        .collect()
}

fn hex_decode_to_slice(hex: &str, out: &mut [u8]) -> Result<(), ()> {
    if hex.len() != out.len() * 2 {
        return Err(());
    }
    for (slot, chunk) in out.iter_mut().zip(hex.as_bytes().chunks(2)) {
        let s = std::str::from_utf8(chunk).map_err(|_| ())?;
        *slot = u8::from_str_radix(s, 16).map_err(|_| ())?;
    }
    Ok(())
}
