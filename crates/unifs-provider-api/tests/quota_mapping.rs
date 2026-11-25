//! specs/unifs-provider-api.md §11 micro-feature 4: quota mapping.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use unifs_provider_api::{quota_vault_fields, QuotaState};

const FIXTURE: &str = include_str!("fixtures/quota_mapping.txt");

fn parse_optional(field: &str) -> Option<u64> {
    match field {
        "-" => None,
        value => Some(value.parse().unwrap()),
    }
}

fn state_from_row(parts: &[&str]) -> QuotaState {
    match parts.first().copied().unwrap() {
        "finite" => QuotaState::Finite {
            total_bytes: parts.get(1).unwrap().parse().unwrap(),
            used_bytes: parts.get(2).unwrap().parse().unwrap(),
        },
        "unlimited" => QuotaState::Unlimited { used_bytes: parts.get(2).unwrap().parse().unwrap() },
        "unknown" => QuotaState::Unknown { used_bytes: parse_optional(parts.get(2).unwrap()) },
        other => panic!("unknown quota fixture state: {other}"),
    }
}

#[test]
fn quota_states_map_to_exactly_the_account_record_fields() {
    // specs/unifs-provider-api.md §6.8 and fixtures/quota_mapping.txt.
    let mut rows = 0;
    for line in FIXTURE.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = line.split('|').collect();
        let state = state_from_row(&parts);
        let expected =
            (parse_optional(parts.get(3).unwrap()), parse_optional(parts.get(4).unwrap()));
        assert_eq!(
            quota_vault_fields(&state),
            expected,
            "fixture row: {line}, specs/unifs-provider-api.md §6.8"
        );
        rows += 1;
    }
    assert_eq!(rows, 6, "fixture must cover every section 5.2 state");
}

#[test]
fn non_finite_states_never_claim_a_finite_total() {
    let unlimited = QuotaState::Unlimited { used_bytes: 12 };
    let unknown = QuotaState::Unknown { used_bytes: Some(12) };
    let unknown_without_used = QuotaState::Unknown { used_bytes: None };

    assert_eq!(quota_vault_fields(&unlimited), (None, Some(12)));
    assert_eq!(quota_vault_fields(&unknown), (None, Some(12)));
    assert_eq!(quota_vault_fields(&unknown_without_used), (None, None));
}
