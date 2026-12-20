use std::collections::HashMap;
use std::sync::atomic::AtomicU8;

use credstore::{CredStoreOperation, MemoryCredStore};
use support::{build_config, Clock};
use testkit::{build_fixed_rng, build_manual_clock};
use types::{AccountRole, AccountStatus, ProviderId};
use uuid::Uuid;

use crate::error::AppError;
use crate::ops::OperationRegistry;
use crate::ports::{AppRng, Browser, SystemFiles};

use super::*;

fn slot() -> CredentialSlot {
    CredentialSlot::vault_keys(
        VaultId::parse_str("33333333-3333-4333-8333-333333333333").expect("vault"),
    )
}

struct NoBrowser;

impl Browser for NoBrowser {
    fn open(&self, _url: &str) -> Result<(), AppError> {
        Ok(())
    }
}

fn bare_state() -> CoreState {
    let config = build_config::<&str>([]).expect("config");
    let clock: Arc<dyn Clock> = Arc::new(build_manual_clock(0).expect("clock"));
    let (global, _receiver) = async_broadcast::broadcast(16);
    CoreState::new(
        CoreSettings {
            config,
            cache_dir: std::path::PathBuf::new(),
            log_dir: std::path::PathBuf::new(),
            password_at_launch: false,
            config_warnings: Vec::new(),
        },
        db::Database::open_in_memory().expect("db"),
        None,
        Arc::new(MemoryCredStore::new()),
        clock,
        AppRng::new(Box::new(build_fixed_rng(9))),
        Arc::new(SystemFiles),
        Arc::new(NoBrowser),
        None,
        global,
        Arc::new(OperationRegistry::new()),
        Arc::new(AtomicU8::new(0)),
    )
    .expect("state")
}

fn non_master_account(account_id: AccountId) -> AccountRuntime {
    AccountRuntime {
        record: AccountRecord {
            account_id,
            provider: ProviderId::Gdrive,
            display_identifier: format!("{account_id}@example.test"),
            status: AccountStatus::Active,
            role: AccountRole::Secondary,
            total_capacity_bytes: None,
            used_capacity_bytes: None,
            provider_references: HashMap::new(),
        },
        provider: None,
        locations: LocationIds::default(),
    }
}

#[test]
fn a_vault_without_a_master_does_not_fall_back_to_an_arbitrary_account() {
    let mut state = bare_state();
    state.vault_id =
        Some(VaultId::parse_str("44444444-4444-4444-8444-444444444444").expect("vault"));
    let first = AccountId::from_uuid(Uuid::from_u128(11));
    let second = AccountId::from_uuid(Uuid::from_u128(12));
    state.accounts.insert(first, non_master_account(first));
    state.accounts.insert(second, non_master_account(second));

    let error = state.master_account_id().expect_err("no master account");

    assert!(matches!(error, AppError::MasterMissing));
}

#[test]
fn a_pre_vault_state_keeps_the_bootstrap_fallback() {
    let mut state = bare_state();
    let account = AccountId::from_uuid(Uuid::from_u128(21));
    state.accounts.insert(account, non_master_account(account));

    let master = state.master_account_id().expect("bootstrap fallback");

    assert_eq!(master, account);
}

#[tokio::test]
async fn a_transfer_context_keeps_its_database_usable_while_the_state_is_locked() {
    let state = tokio::sync::Mutex::new(bare_state());
    let context = {
        let guard = state.lock().await;
        guard.transfer_context()
    };
    let guard = state.lock().await;
    let entries = context.db.journal_entries(None).expect("the database piece stays usable");
    assert!(entries.is_empty());
    drop(guard);
}

#[test]
fn the_update_sink_persists_rotated_credentials() {
    let store = Arc::new(MemoryCredStore::new());
    let sink = credential_update_sink(Arc::clone(&store) as Arc<dyn CredStore>, slot());
    sink.update(b"rotated credentials").expect("persist");
    let loaded = store.load(&slot()).expect("load").expect("stored");
    assert_eq!(loaded.as_bytes(), b"rotated credentials");
}

#[test]
fn a_store_failure_is_surfaced() {
    let store = Arc::new(MemoryCredStore::new().with_fault(CredStoreOperation::Store));
    let sink = credential_update_sink(store as Arc<dyn CredStore>, slot());
    let error = sink.update(b"rotated credentials").expect_err("store failure");
    assert_eq!(error.code(), "provider.transient");
}
