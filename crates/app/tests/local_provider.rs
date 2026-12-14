#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::path::PathBuf;
use std::sync::Arc;

use app::UnifsAppBuilder;
use credstore::{CredStore, MemoryCredStore};
use protocol::{
    Command, CommandEnvelope, CommandHandle, CommandResult, CoreHandle, RequestEvent, SecretString,
};
use provider_api::{
    AuthHost, ConnectedAccount, CredentialUpdate, Error as ProviderError, ProviderFactory,
    ProviderFuture, QuotaState, StorageProvider,
};
use provider_local::{build_factory, MockFactory};
use support::Clock;
use testkit::{build_fixed_rng, build_manual_clock};
use types::{EncryptionMode, ProviderId, RequestId};
use uuid::Uuid;

/// A factory that behaves like the in-memory mock but advertises the Local
/// provider identity. Strict profiles pair this identity with a local database.
struct LocalIdentityFactory {
    inner: Arc<MockFactory>,
}

impl ProviderFactory for LocalIdentityFactory {
    fn identify(&self) -> ProviderId {
        ProviderId::Local
    }

    fn authorize<'a>(&'a self, host: &'a dyn AuthHost) -> ProviderFuture<'a, ConnectedAccount> {
        self.inner.authorize(host)
    }

    fn restore(&self, credentials: &[u8]) -> Result<Box<dyn StorageProvider>, ProviderError> {
        self.inner.restore(credentials)
    }

    fn restore_with_credential_update(
        &self,
        credentials: &[u8],
        update: Option<Arc<dyn CredentialUpdate>>,
    ) -> Result<Box<dyn StorageProvider>, ProviderError> {
        self.inner.restore_with_credential_update(credentials, update)
    }
}

fn mock_factory() -> Arc<MockFactory> {
    let clock = Arc::new(build_manual_clock(common::START_MS).expect("clock"));
    Arc::new(
        build_factory(
            clock as Arc<dyn Clock>,
            1,
            true,
            QuotaState::Finite { total_bytes: 10_000_000_000, used_bytes: 0 },
        )
        .expect("factory"),
    )
}

fn build_app(
    database: Option<PathBuf>,
    factory: Arc<dyn ProviderFactory>,
    credstore: Arc<dyn CredStore>,
) -> app::UnifsApp {
    UnifsAppBuilder::new()
        .with_config(common::test_config())
        .with_database_path(database)
        .with_local_database(true)
        .with_provider_factory(factory)
        .with_clock(Arc::new(build_manual_clock(common::START_MS).expect("clock")) as Arc<dyn Clock>)
        .with_rng(Box::new(build_fixed_rng(42)))
        .with_credstore(credstore)
        .with_files(Arc::new(common::MemoryFiles::new()))
        .with_browser(Arc::new(common::RecordingBrowser::new()))
        .with_bus_capacity(64, 64, 128)
        .build()
        .expect("app")
}

fn temp_database() -> PathBuf {
    std::env::temp_dir().join(format!("unifs-local-provider-{}.sqlite", Uuid::new_v4()))
}

async fn submit(handle: &CoreHandle, command: Command) -> Vec<RequestEvent> {
    let request_id = RequestId::from_uuid(Uuid::new_v4());
    let request: CommandHandle =
        handle.submit(CommandEnvelope::new(request_id, command)).expect("submit");
    let mut events = Vec::new();
    loop {
        let event = request.event_receiver().recv().await.expect("event");
        let terminal = event.is_terminal();
        events.push(event);
        if terminal {
            return events;
        }
    }
}

fn connect(provider: ProviderId, reconnect: Option<types::AccountId>) -> Command {
    Command::ConnectAccount { provider, reconnect_account_id: reconnect }
}

#[tokio::test]
async fn a_local_database_mode_connects_an_account_with_the_active_identity() {
    let credstore: Arc<dyn CredStore> = Arc::new(MemoryCredStore::new());
    let factory = Arc::new(LocalIdentityFactory { inner: mock_factory() });
    let app = build_app(None, factory, credstore);
    let handle = app.handle();

    let events = submit(&handle, connect(ProviderId::Local, None)).await;
    let account = match common::completed(&events) {
        CommandResult::AccountConnected { account } => account.clone(),
        other => panic!("unexpected result {other:?}"),
    };

    assert_eq!(account.provider, ProviderId::Local);
}

#[tokio::test]
async fn a_provider_that_does_not_match_the_active_factory_is_refused() {
    let credstore: Arc<dyn CredStore> = Arc::new(MemoryCredStore::new());
    let factory = Arc::new(LocalIdentityFactory { inner: mock_factory() });
    let app = build_app(None, factory, credstore);
    let handle = app.handle();

    let events = submit(&handle, connect(ProviderId::Gdrive, None)).await;

    assert_eq!(common::failed(&events).code.as_str(), "app.provider.unsupported");
}

#[tokio::test]
async fn reconnect_refuses_an_account_recorded_for_another_provider() {
    let path = temp_database();
    let credstore: Arc<dyn CredStore> = Arc::new(MemoryCredStore::new());
    let local = Arc::new(LocalIdentityFactory { inner: mock_factory() });
    let app = build_app(Some(path.clone()), local, Arc::clone(&credstore));
    let handle = app.handle();
    let events = submit(&handle, connect(ProviderId::Local, None)).await;
    let account_id = match common::completed(&events) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    drop(app);

    let relaunched = build_app(
        Some(path.clone()),
        Arc::new(LocalIdentityFactory { inner: mock_factory() }),
        credstore,
    );
    let relaunch_handle = relaunched.handle();
    let events = submit(&relaunch_handle, connect(ProviderId::Gdrive, Some(account_id))).await;

    assert_eq!(common::failed(&events).code.as_str(), "app.provider.unsupported");
    drop(relaunched);
    let _ = std::fs::remove_file(path);
}

#[tokio::test]
async fn creating_a_vault_records_the_active_provider() {
    let path = temp_database();
    let credstore: Arc<dyn CredStore> = Arc::new(MemoryCredStore::new());
    let factory = Arc::new(LocalIdentityFactory { inner: mock_factory() });
    let app = build_app(Some(path.clone()), factory, credstore);
    let handle = app.handle();

    let connected = submit(&handle, connect(ProviderId::Local, None)).await;
    assert!(matches!(common::completed(&connected), CommandResult::AccountConnected { .. }));
    let created = submit(
        &handle,
        Command::CreateVault {
            password: SecretString::new(common::PASSWORD),
            encryption_default: EncryptionMode::Plain,
        },
    )
    .await;
    assert!(matches!(common::completed(&created), CommandResult::VaultCreated { .. }));

    let database = db::Database::open_local(&path).expect("local database");
    let accounts = database.accounts().expect("accounts");
    assert!(!accounts.is_empty(), "vault creation must persist account records");
    for record in accounts {
        assert_eq!(record.provider, ProviderId::Local);
    }
    drop(app);
    let _ = std::fs::remove_file(path);
}

#[tokio::test]
async fn a_second_local_account_joins_an_unlocked_local_vault() {
    let path = temp_database();
    let credstore: Arc<dyn CredStore> = Arc::new(MemoryCredStore::new());
    let factory = Arc::new(LocalIdentityFactory { inner: mock_factory() });
    let app = build_app(Some(path.clone()), factory, credstore);
    let handle = app.handle();

    let first = submit(&handle, connect(ProviderId::Local, None)).await;
    assert!(matches!(common::completed(&first), CommandResult::AccountConnected { .. }));
    let created = submit(
        &handle,
        Command::CreateVault {
            password: SecretString::new(common::PASSWORD),
            encryption_default: EncryptionMode::Plain,
        },
    )
    .await;
    assert!(matches!(common::completed(&created), CommandResult::VaultCreated { .. }));

    let second = submit(&handle, connect(ProviderId::Local, None)).await;
    assert!(matches!(common::completed(&second), CommandResult::AccountConnected { .. }));

    let database = db::Database::open_local(&path).expect("local database");
    let accounts = database.accounts().expect("accounts");
    assert!(accounts.len() >= 2, "both local accounts must be persisted");
    assert!(accounts.iter().all(|record| record.provider == ProviderId::Local));
    drop(app);
    let _ = std::fs::remove_file(path);
}

#[tokio::test]
async fn a_missing_bootstrap_record_is_recreated_with_the_active_provider() {
    let path = temp_database();
    let credstore: Arc<dyn CredStore> = Arc::new(MemoryCredStore::new());
    let factory = Arc::new(LocalIdentityFactory { inner: mock_factory() });
    let app = build_app(Some(path.clone()), factory, credstore);
    let handle = app.handle();

    let connected = submit(&handle, connect(ProviderId::Local, None)).await;
    let account_id = match common::completed(&connected) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    let mut database = db::Database::open_local(&path).expect("local database");
    database.delete_bootstrap_account(account_id).expect("delete persisted account");
    drop(database);

    let created = submit(
        &handle,
        Command::CreateVault {
            password: SecretString::new(common::PASSWORD),
            encryption_default: EncryptionMode::Plain,
        },
    )
    .await;
    assert!(matches!(common::completed(&created), CommandResult::VaultCreated { .. }));

    let database = db::Database::open_local(&path).expect("local database");
    let accounts = database.accounts().expect("accounts");
    assert!(!accounts.is_empty(), "the rebind fallback must restore an account record");
    assert!(accounts.iter().all(|record| record.provider == ProviderId::Local));
    drop(app);
    let _ = std::fs::remove_file(path);
}
