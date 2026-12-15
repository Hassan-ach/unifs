#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![allow(dead_code)]

mod common;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use app::UnifsAppBuilder;
use credstore::{CredStore, CredentialSlot, MemoryCredStore, SecretBytes};
use protocol::{
    Command, CommandEnvelope, CommandHandle, CommandResult, CoreHandle, Query, QueryReply,
    QueryResult, RequestEvent, SecretString,
};
use provider_api::{
    AuthHost, ConnectedAccount, CredentialUpdate, Error as ProviderError, ProviderFactory,
    ProviderFuture, QuotaState, StorageProvider,
};
use provider_local::MockFactory;
use support::Clock;
use testkit::{build_fixed_rng, build_manual_clock};
use types::{AccountId, EncryptionMode, ProviderId, RequestId, VaultId};
use uuid::Uuid;

struct FailingRestoreFactory {
    inner: Arc<MockFactory>,
    fail_restore: AtomicBool,
}

impl FailingRestoreFactory {
    fn fail_next_restore(&self) {
        self.fail_restore.store(true, Ordering::SeqCst);
    }
}

impl ProviderFactory for FailingRestoreFactory {
    fn identify(&self) -> ProviderId {
        self.inner.identify()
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
        if self.fail_restore.swap(false, Ordering::SeqCst) {
            return Err(ProviderError::transient());
        }
        self.inner.restore_with_credential_update(credentials, update)
    }
}

struct Rig {
    app: app::UnifsApp,
    handle: CoreHandle,
    factory: Arc<FailingRestoreFactory>,
    credstore: Arc<MemoryCredStore>,
}

fn rig() -> Rig {
    let clock = Arc::new(build_manual_clock(common::START_MS).expect("clock"));
    let inner = Arc::new(
        provider_local::build_factory(
            Arc::clone(&clock) as Arc<dyn Clock>,
            1,
            true,
            QuotaState::Finite { total_bytes: 10_000_000_000, used_bytes: 0 },
        )
        .expect("factory"),
    );
    let factory = Arc::new(FailingRestoreFactory { inner, fail_restore: AtomicBool::new(false) });
    let memory_credstore = Arc::new(MemoryCredStore::new());
    let credstore: Arc<dyn CredStore> = memory_credstore.clone();
    let provider_factory: Arc<dyn ProviderFactory> = factory.clone();
    let files = Arc::new(common::MemoryFiles::new());
    let browser = Arc::new(common::RecordingBrowser::new());
    let app = UnifsAppBuilder::in_memory()
        .with_config(common::test_config())
        .with_provider_factory(provider_factory)
        .with_clock(Arc::clone(&clock) as Arc<dyn Clock>)
        .with_rng(Box::new(build_fixed_rng(42)))
        .with_credstore(Arc::clone(&credstore))
        .with_files(files)
        .with_browser(browser)
        .with_bus_capacity(128, 128, 512)
        .build()
        .expect("app");
    let handle = app.handle();
    Rig { app, handle, factory, credstore: memory_credstore }
}

async fn submit(handle: &CoreHandle, command: Command) -> Vec<RequestEvent> {
    let request_id = RequestId::from_uuid(Uuid::new_v4());
    let handle: CommandHandle =
        handle.submit(CommandEnvelope::new(request_id, command)).expect("submit");
    let mut events = Vec::new();
    loop {
        let event = handle.event_receiver().recv().await.expect("event");
        let terminal = event.is_terminal();
        events.push(event);
        if terminal {
            return events;
        }
    }
}

async fn query(handle: &CoreHandle, query: Query) -> QueryReply {
    let handle = handle.query(query).expect("query");
    handle.reply_receiver().recv().await.expect("query reply")
}

fn connect_command() -> Command {
    Command::ConnectAccount { provider: ProviderId::Gdrive, reconnect_account_id: None }
}

async fn connected_vault(rig: &Rig) -> (AccountId, VaultId, SecretBytes) {
    let first = submit(&rig.handle, connect_command()).await;
    let account_id = match common::completed(&first) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    let created = submit(
        &rig.handle,
        Command::CreateVault {
            password: SecretString::new(common::PASSWORD),
            encryption_default: EncryptionMode::Plain,
        },
    )
    .await;
    let vault_id = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => *vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    let credentials = rig
        .credstore
        .load(&CredentialSlot::oauth_account(vault_id, account_id))
        .expect("load")
        .expect("credential");
    (account_id, vault_id, credentials)
}

async fn disconnected_vault(rig: &Rig) -> (AccountId, VaultId, SecretBytes) {
    let (_, vault_id, master_credentials) = connected_vault(rig).await;
    let connected = submit(&rig.handle, connect_command()).await;
    let account_id = match common::completed(&connected) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    let disconnected = submit(&rig.handle, Command::DisconnectAccount { account_id }).await;
    assert!(matches!(common::completed(&disconnected), CommandResult::AccountDisconnected { .. }));
    (account_id, vault_id, master_credentials)
}

fn reconnect_command(account_id: AccountId) -> Command {
    Command::ConnectAccount { provider: ProviderId::Gdrive, reconnect_account_id: Some(account_id) }
}

#[tokio::test]
async fn a_restore_failure_after_connect_deletes_the_new_oauth_credential() {
    let rig = rig();
    rig.factory.fail_next_restore();
    let events = submit(&rig.handle, connect_command()).await;
    let error = common::failed(&events);
    assert_eq!(error.code.as_str(), "provider.transient");

    let keys = rig.credstore.logical_keys().expect("logical keys");
    assert!(keys.iter().all(|key| !key.contains("/oauth/")), "orphan OAuth keys: {keys:?}");
}

#[tokio::test]
async fn a_commit_failure_after_connect_new_deletes_the_new_oauth_credential() {
    let rig = rig();
    let (master, vault_id, master_credentials) = connected_vault(&rig).await;
    let before = rig.credstore.logical_keys().expect("logical keys");
    rig.factory
        .inner
        .arm_failure(master_credentials.as_bytes(), "begin_upload", "provider.transient", None)
        .expect("arm master commit failure");

    let events = submit(&rig.handle, connect_command()).await;
    let error = common::failed(&events);
    assert_eq!(error.code.as_str(), "provider.transient");

    let after = rig.credstore.logical_keys().expect("logical keys");
    assert_eq!(after, before, "a failed connect must not leave a new OAuth slot");
    let master_slot = CredentialSlot::oauth_account(vault_id, master);
    assert!(rig.credstore.load(&master_slot).expect("load").is_some());
}

#[tokio::test]
async fn a_commit_failure_after_reconnect_restores_the_previous_oauth_credential() {
    let rig = rig();
    let (account_id, vault_id, master_credentials) = disconnected_vault(&rig).await;
    let slot = CredentialSlot::oauth_account(vault_id, account_id);
    let previous = SecretBytes::new(vec![9; 16]);
    rig.credstore.store(&slot, &previous).expect("store previous credential");
    rig.factory
        .inner
        .arm_failure(master_credentials.as_bytes(), "begin_upload", "provider.transient", None)
        .expect("arm master commit failure");

    let events = submit(&rig.handle, reconnect_command(account_id)).await;
    let error = common::failed(&events);
    assert_eq!(error.code.as_str(), "provider.transient");

    let restored = rig.credstore.load(&slot).expect("load").expect("credential restored");
    assert_eq!(restored.as_bytes(), previous.as_bytes());
}

#[tokio::test]
async fn a_failed_reconnect_leaves_the_account_disconnected() {
    let rig = rig();
    let (account_id, _, master_credentials) = disconnected_vault(&rig).await;

    rig.factory
        .inner
        .arm_failure(master_credentials.as_bytes(), "begin_upload", "provider.transient", None)
        .expect("arm master commit failure");
    let events = submit(&rig.handle, reconnect_command(account_id)).await;
    assert_eq!(common::failed(&events).code.as_str(), "provider.transient");

    let accounts = match query(&rig.handle, Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => list.accounts,
        other => panic!("unexpected reply {other:?}"),
    };
    let account =
        accounts.iter().find(|account| account.account_id == account_id).expect("account");
    assert_eq!(account.status, types::AccountStatus::Disconnected);
}

#[tokio::test]
async fn a_restore_failure_after_reconnect_restores_the_previous_oauth_credential() {
    let rig = rig();
    let (account_id, vault_id, _) = disconnected_vault(&rig).await;
    let slot = CredentialSlot::oauth_account(vault_id, account_id);
    let previous = SecretBytes::new(vec![9; 16]);
    rig.credstore.store(&slot, &previous).expect("store previous credential");

    rig.factory.fail_next_restore();
    let events = submit(&rig.handle, reconnect_command(account_id)).await;
    let error = common::failed(&events);
    assert_eq!(error.code.as_str(), "provider.transient");

    let restored = rig.credstore.load(&slot).expect("load").expect("credential restored");
    assert_eq!(restored.as_bytes(), previous.as_bytes());
}

#[tokio::test]
async fn a_restore_failure_after_reconnect_without_a_previous_credential_deletes_the_new_one() {
    let rig = rig();
    let (account_id, vault_id, _) = disconnected_vault(&rig).await;
    let slot = CredentialSlot::oauth_account(vault_id, account_id);

    rig.factory.fail_next_restore();
    let events = submit(&rig.handle, reconnect_command(account_id)).await;
    let error = common::failed(&events);
    assert_eq!(error.code.as_str(), "provider.transient");

    assert!(rig.credstore.load(&slot).expect("load").is_none(), "new OAuth credential survived");
}
