#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::str::FromStr;

use unifs_credstore::CredentialSlot;
use unifs_types::{AccountId, VaultId};

#[derive(Debug)]
enum FixtureSlot {
    VaultKeys(VaultId),
    OAuth { vault_id: VaultId, account_id: AccountId },
}

#[derive(Debug)]
struct KeyRow {
    slot: FixtureSlot,
    expected: String,
}

fn fixture_rows() -> Vec<KeyRow> {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/credential_keys.txt"
    ))
    .expect("credential key fixture is readable");
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let fields: Vec<&str> = line.split_whitespace().collect();
            match fields.as_slice() {
                ["vault_keys", vault, "-", expected] => KeyRow {
                    slot: FixtureSlot::VaultKeys(VaultId::from_str(vault).unwrap()),
                    expected: (*expected).to_string(),
                },
                ["oauth", vault, account, expected] => KeyRow {
                    slot: FixtureSlot::OAuth {
                        vault_id: VaultId::from_str(vault).unwrap(),
                        account_id: AccountId::from_str(account).unwrap(),
                    },
                    expected: (*expected).to_string(),
                },
                other => panic!("malformed credential key fixture row: {other:?}"),
            }
        })
        .collect()
}

fn build_slot(fixture: &FixtureSlot) -> CredentialSlot {
    match fixture {
        FixtureSlot::VaultKeys(vault_id) => CredentialSlot::vault_keys(*vault_id),
        FixtureSlot::OAuth { vault_id, account_id } => {
            CredentialSlot::oauth_account(*vault_id, *account_id)
        }
    }
}

#[test]
fn logical_keys_match_fixture_rows() {
    let rows = fixture_rows();
    assert_eq!(rows.len(), 4);
    for row in rows {
        let slot = build_slot(&row.slot);
        assert_eq!(slot.logical_key(), row.expected);
    }
}

#[test]
fn slot_reports_its_vault() {
    let rows = fixture_rows();
    for row in rows {
        let slot = build_slot(&row.slot);
        let expected_vault = match &row.slot {
            FixtureSlot::VaultKeys(vault_id) => *vault_id,
            FixtureSlot::OAuth { vault_id, .. } => *vault_id,
        };
        assert_eq!(slot.vault_id(), expected_vault);
    }
}

#[test]
fn only_oauth_slots_report_an_account() {
    let vault = VaultId::from_str("11111111-1111-4111-8111-111111111111").unwrap();
    let account = AccountId::from_str("22222222-2222-4222-8222-222222222222").unwrap();
    assert_eq!(CredentialSlot::vault_keys(vault).account_id(), None);
    assert_eq!(CredentialSlot::oauth_account(vault, account).account_id(), Some(account));
}

#[test]
fn distinct_vaults_and_accounts_do_not_collide() {
    let rows = fixture_rows();
    let keys: Vec<String> = rows.iter().map(|row| build_slot(&row.slot).logical_key()).collect();
    let unique: std::collections::BTreeSet<&String> = keys.iter().collect();
    assert_eq!(unique.len(), keys.len());
}
