use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use credstore::{CredStore, MemoryCredStore};
use crypto::{encode_keys_blob, EnvelopeKeys, SecretKey, VersionedKey};
use provider_api::{
    AccountInfo, AuthHost, ByteRange, CancelFlag, Capabilities, ConnectedAccount, DownloadBody,
    Error as ProviderError, ListPage, LocationKind, MimeType, ObjectInfo, ObjectName, PageRequest,
    ProviderChecksumAlg, ProviderFactory, ProviderFuture, ProviderObjectId, StorageProvider,
    UploadSession, UploadToken,
};
use support::{build_config, Clock, ConfigValue};
use testkit::{build_fixed_rng, build_manual_clock};
use types::{
    AccountId, AccountRecord, AccountRole, AccountStatus, EncryptionMode, KeyVersion, NodeId,
    NodeKind, NodeRecord, NodeStatus, ProviderId, SnapshotPayload, StorageConfig, Timestamp,
    VaultId, VaultRevision,
};
use uuid::Uuid;
use vault::VaultState;

use super::*;
use crate::error::AppError;
use crate::ops::OperationRegistry;
use crate::ports::{AppRng, Browser, SystemFiles};
use crate::state::{AccountRuntime, CoreSettings, LocationIds, VaultSession};

struct NoBrowser;

impl Browser for NoBrowser {
    fn open(&self, _url: &str) -> Result<(), AppError> {
        Ok(())
    }
}

struct DummyFactory;

impl ProviderFactory for DummyFactory {
    fn identify(&self) -> ProviderId {
        ProviderId::Gdrive
    }

    fn authorize<'a>(&'a self, _host: &'a dyn AuthHost) -> ProviderFuture<'a, ConnectedAccount> {
        Box::pin(async { Err(ProviderError::internal()) })
    }

    fn restore(&self, _credentials: &[u8]) -> Result<Box<dyn StorageProvider>, ProviderError> {
        Err(ProviderError::internal())
    }
}

struct FailingOrSlowProvider {
    vault_location: ProviderObjectId,
    delay: Duration,
    fail: bool,
    calls: Arc<AtomicUsize>,
}

impl StorageProvider for FailingOrSlowProvider {
    fn capabilities(&self) -> Result<Capabilities, ProviderError> {
        Ok(Capabilities {
            piece_alignment: 1,
            checksum_algorithm: ProviderChecksumAlg::Md5,
            range_reads: false,
        })
    }

    fn account_info(&self) -> ProviderFuture<'_, AccountInfo> {
        Box::pin(async { Err(ProviderError::internal()) })
    }

    fn ensure_location(&self, _kind: LocationKind) -> ProviderFuture<'_, ProviderObjectId> {
        let id = self.vault_location.clone();
        Box::pin(async move { Ok(id) })
    }

    fn begin_upload<'a>(
        &'a self,
        _location_id: &'a ProviderObjectId,
        _name: &'a ObjectName,
        _total_size: u64,
        _mime: &'a MimeType,
    ) -> ProviderFuture<'a, Box<dyn UploadSession>> {
        Box::pin(async { Err(ProviderError::internal()) })
    }

    fn resume_upload(&self, _token: &UploadToken) -> ProviderFuture<'_, Box<dyn UploadSession>> {
        Box::pin(async { Err(ProviderError::internal()) })
    }

    fn open_download(
        &self,
        _object_id: &ProviderObjectId,
        _range: Option<ByteRange>,
    ) -> ProviderFuture<'_, Box<dyn DownloadBody>> {
        Box::pin(async { Err(ProviderError::internal()) })
    }

    fn list_page<'a>(
        &'a self,
        _location_id: &'a ProviderObjectId,
        _request: &'a PageRequest,
        _cancel: &'a CancelFlag,
    ) -> ProviderFuture<'a, ListPage> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let delay = self.delay;
        let fail = self.fail;
        Box::pin(async move {
            if !delay.is_zero() {
                tokio::time::sleep(delay).await;
            }
            if fail {
                Err(ProviderError::internal())
            } else {
                Ok(ListPage { items: Vec::new(), next_token: None })
            }
        })
    }

    fn find_by_name(
        &self,
        _location_id: &ProviderObjectId,
        _name: &ObjectName,
    ) -> ProviderFuture<'_, Vec<ObjectInfo>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn stat(&self, _object_id: &ProviderObjectId) -> ProviderFuture<'_, ObjectInfo> {
        Box::pin(async { Err(ProviderError::internal()) })
    }

    fn delete_object(&self, _object_id: &ProviderObjectId) -> ProviderFuture<'_, ()> {
        Box::pin(async { Ok(()) })
    }

    fn revoke(&self) -> ProviderFuture<'_, ()> {
        Box::pin(async { Ok(()) })
    }
}

fn build_state(
    root: &std::path::Path,
    provider: Arc<dyn StorageProvider>,
) -> (Arc<Mutex<CoreState>>, async_broadcast::Receiver<protocol::GlobalEvent>) {
    std::fs::create_dir_all(root).expect("root");
    let db = db::Database::open(root.join("db.sqlite")).expect("db");
    let config = build_config([
        ("sync.poll_interval", ConfigValue::U64(50)),
        ("transport.max_retries", ConfigValue::U32(1)),
        ("transport.piece_size", ConfigValue::U32(1)),
        ("placement.headroom", ConfigValue::U64(0)),
        ("argon2.memory_kib", ConfigValue::U32(19_456)),
        ("argon2.iterations", ConfigValue::U32(2)),
        ("argon2.parallelism", ConfigValue::U32(1)),
    ])
    .expect("config");
    let settings =
        CoreSettings { config, cache_dir: root.to_path_buf(), password_at_launch: false };
    let now = Timestamp { unix_ms: 1_700_000_000_000 };
    let clock = Arc::new(build_manual_clock(now.unix_ms).expect("clock")) as Arc<dyn Clock>;
    let credstore = Arc::new(MemoryCredStore::new()) as Arc<dyn CredStore>;
    let (global, receiver) = async_broadcast::broadcast(32);
    let mut state = CoreState::new(
        settings,
        db,
        Some(Arc::new(DummyFactory)),
        credstore,
        clock,
        AppRng::new(Box::new(build_fixed_rng(9))),
        Arc::new(SystemFiles),
        Arc::new(NoBrowser),
        None,
        global,
        Arc::new(OperationRegistry::new()),
        Arc::new(std::sync::atomic::AtomicU8::new(0)),
    )
    .expect("state");

    let vault_id = VaultId::from_uuid(Uuid::from_u128(10));
    let account_id = AccountId::from_uuid(Uuid::from_u128(20));
    let vault_key = SecretKey::from_bytes([7u8; 32]);
    let file_key = SecretKey::from_bytes([8u8; 32]);
    let keys = EnvelopeKeys::new(
        vec![VersionedKey::new(KeyVersion(1), vault_key)],
        vec![VersionedKey::new(KeyVersion(1), file_key)],
    )
    .expect("keys");
    let key_blob = encode_keys_blob(&keys).expect("keys blob");

    let vault_location = ProviderObjectId::parse_bytes(b"vault-loc").expect("vault loc");
    let mut locations = LocationIds::default();
    locations.set(LocationKind::Vault, vault_location.clone());
    locations.set(LocationKind::Recovery, vault_location);
    let account_record = AccountRecord {
        account_id,
        provider: ProviderId::Gdrive,
        display_identifier: "master@example.com".to_owned(),
        role: AccountRole::Master,
        status: AccountStatus::Active,
        total_capacity_bytes: None,
        used_capacity_bytes: None,
        provider_references: HashMap::new(),
    };
    state.accounts.insert(
        account_id,
        AccountRuntime { record: account_record.clone(), provider: Some(provider), locations },
    );
    let storage_config = StorageConfig::new_vault_default(EncryptionMode::Plain);
    let root_node = NodeRecord {
        node_id: NodeId::from_uuid(Uuid::nil()),
        parent_id: None,
        kind: NodeKind::Folder,
        name: "root".to_owned(),
        mime_type: None,
        created_at: now,
        modified_at: now,
        size_bytes: None,
        stored_size_bytes: None,
        encryption_mode: EncryptionMode::Plain,
        key_version: KeyVersion(1),
        provider_hash: None,
        app_hash: None,
        status: NodeStatus::Complete,
        media_metadata: None,
        inline_thumbnail: None,
    };
    let snapshot = SnapshotPayload {
        vault_id,
        format_version: storage_config.vault_format_version,
        revision: VaultRevision(0),
        vault_key_version: KeyVersion(1),
        created_at: now,
        accounts: vec![account_record],
        nodes: vec![root_node],
        parts: Vec::new(),
        storage_config,
        pending_ops: Vec::new(),
    };
    state.db.rebuild_with_sync_state(&snapshot, &[], state.device_id, now, None).expect("db");
    let vault_state = VaultState::from_snapshot(snapshot).expect("vault state");
    state.vault_id = Some(vault_id);
    state.key_blob = Some(key_blob);
    state.session =
        Some(VaultSession { state: vault_state, envelope_revision: types::EnvelopeRevision(1) });
    (Arc::new(Mutex::new(state)), receiver)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sync_tick_failure_emits_offline_state() {
    let root = std::env::temp_dir().join(format!("unifs-sync-offline-{}", Uuid::new_v4()));
    let calls = Arc::new(AtomicUsize::new(0));
    let provider = Arc::new(FailingOrSlowProvider {
        vault_location: ProviderObjectId::parse_bytes(b"vault-loc").expect("loc"),
        delay: Duration::ZERO,
        fail: true,
        calls,
    });
    let (state, mut receiver) = build_state(&root, provider);
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let task = tokio::spawn(run(state, Handle::current(), shutdown_rx));

    let offline = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if let Ok(protocol::GlobalEvent::SyncStateChanged(change)) = receiver.recv().await {
                if change.state == protocol::SyncState::Offline {
                    break change;
                }
            }
        }
    })
    .await
    .expect("expected SyncState::Offline event on poll failure");

    assert_eq!(offline.state, protocol::SyncState::Offline);
    let _ = shutdown_tx.send(true);
    let _ = task.await;
    std::fs::remove_dir_all(&root).ok();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sync_task_does_not_overlap_slow_polls() {
    let root = std::env::temp_dir().join(format!("unifs-sync-no-overlap-{}", Uuid::new_v4()));
    let calls = Arc::new(AtomicUsize::new(0));
    let provider = Arc::new(FailingOrSlowProvider {
        vault_location: ProviderObjectId::parse_bytes(b"vault-loc").expect("loc"),
        delay: Duration::from_millis(250),
        fail: false,
        calls: Arc::clone(&calls),
    });
    let (state, _receiver) = build_state(&root, provider);
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let task = tokio::spawn(run(state, Handle::current(), shutdown_rx));

    // Wait long enough for multiple 50ms intervals, but less than 2 sequential 250ms polls.
    tokio::time::sleep(Duration::from_millis(180)).await;
    let _ = shutdown_tx.send(true);
    let _ = task.await;
    // Give any detached/overlapping tasks a moment if they were spawned.
    tokio::time::sleep(Duration::from_millis(60)).await;

    // Each poll_once lists vault_location twice (change_records + snapshots).
    assert_eq!(calls.load(Ordering::SeqCst), 2, "polls must not overlap or queue behind slow poll");
    std::fs::remove_dir_all(&root).ok();
}
