use std::sync::atomic::AtomicU8;

use credstore::{CredStoreOperation, MemoryCredStore};
use support::{build_config, Clock};
use testkit::{build_fixed_rng, build_manual_clock};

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
