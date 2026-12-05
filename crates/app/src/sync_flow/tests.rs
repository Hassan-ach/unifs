use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicU8;
use std::sync::Arc;

use credstore::{CredStore, MemoryCredStore};
use crypto::{encode_keys_blob, EnvelopeKeys, SecretKey, VersionedKey};
use provider_api::{
    AccountInfo, AuthHost, ByteRange, CancelFlag, Capabilities, ConnectedAccount, DownloadBody,
    Error as ProviderError, ListPage, LocationKind, MimeType, ObjectInfo, ObjectName, PageRequest,
    ProviderChecksumAlg, ProviderFactory, ProviderFuture, ProviderObjectId, ProviderTimestamp,
    StorageProvider, UploadSession, UploadToken,
};
use support::{build_config, Clock, ConfigValue};
use testkit::{build_fixed_rng, build_manual_clock};
use types::{
    AccountId, AccountRecord, AccountRole, AccountStatus, ChangeRecordHeader, EncryptionMode,
    KeyVersion, NodeId, NodeKind, NodeRecord, NodeStatus, ProviderId, SnapshotPayload,
    StorageConfig, Timestamp, VaultId, VaultOp, VaultRevision,
};
use uuid::Uuid;
use vault::{encode_change_record, ChangeRecordName, VaultState};

use super::*;
use crate::commit::encode_options;
use crate::ops::OperationRegistry;
use crate::ports::{AppRng, Browser, SystemFiles};
use crate::state::{AccountRuntime, CoreSettings, LocationIds, VaultSession};

struct NoBrowser;

impl Browser for NoBrowser {
    fn open(&self, _url: &str) -> Result<(), AppError> {
        Ok(())
    }
}

#[derive(Clone)]
struct DuplicateRecordProvider {
    vault_location: ProviderObjectId,
    items: Vec<ObjectInfo>,
    blobs: Vec<(ProviderObjectId, Vec<u8>)>,
}

struct BytesBody {
    bytes: Vec<u8>,
    offset: usize,
}

impl DownloadBody for BytesBody {
    fn read_chunk<'a>(
        &'a mut self,
        max_len: u64,
        _cancel: &'a CancelFlag,
    ) -> ProviderFuture<'a, Vec<u8>> {
        let len = usize::try_from(max_len).unwrap_or(usize::MAX);
        let out = if self.offset >= self.bytes.len() {
            Vec::new()
        } else {
            let end = self.offset.saturating_add(len).min(self.bytes.len());
            let slice = self.bytes[self.offset..end].to_vec();
            self.offset = end;
            slice
        };
        Box::pin(async move { Ok(out) })
    }
}

impl StorageProvider for DuplicateRecordProvider {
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

    fn ensure_location(&self, kind: LocationKind) -> ProviderFuture<'_, ProviderObjectId> {
        let id = self.vault_location.clone();
        Box::pin(async move {
            match kind {
                LocationKind::Vault => Ok(id),
                _ => Err(ProviderError::internal()),
            }
        })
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
        object_id: &ProviderObjectId,
        _range: Option<ByteRange>,
    ) -> ProviderFuture<'_, Box<dyn DownloadBody>> {
        let blob =
            self.blobs.iter().find(|(id, _)| id == object_id).map(|(_, bytes)| bytes.clone());
        Box::pin(async move {
            let bytes = blob.ok_or_else(ProviderError::internal)?;
            Ok(Box::new(BytesBody { bytes, offset: 0 }) as Box<dyn DownloadBody>)
        })
    }

    fn list_page<'a>(
        &'a self,
        location_id: &'a ProviderObjectId,
        _request: &'a PageRequest,
        _cancel: &'a CancelFlag,
    ) -> ProviderFuture<'a, ListPage> {
        let items =
            if location_id == &self.vault_location { self.items.clone() } else { Vec::new() };
        Box::pin(async move { Ok(ListPage { items, next_token: None }) })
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

fn folder_record(
    node_id: NodeId,
    parent_id: Option<NodeId>,
    name: &str,
    now: Timestamp,
) -> NodeRecord {
    NodeRecord {
        node_id,
        parent_id,
        kind: NodeKind::Folder,
        name: name.to_owned(),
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
    }
}

#[tokio::test]
async fn poll_once_applies_select_revision_winner_when_duplicate_names_exist() {
    let root = std::env::temp_dir().join(format!("unifs-sync-winner-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&root).expect("root");
    let db = db::Database::open(root.join("db.sqlite")).expect("db");
    let config = build_config([
        ("sync.poll_interval", ConfigValue::U64(20)),
        ("transport.max_retries", ConfigValue::U32(1)),
        ("transport.piece_size", ConfigValue::U32(1)),
        ("placement.headroom", ConfigValue::U64(0)),
        ("argon2.memory_kib", ConfigValue::U32(19_456)),
        ("argon2.iterations", ConfigValue::U32(2)),
        ("argon2.parallelism", ConfigValue::U32(1)),
    ])
    .expect("config");
    let settings =
        CoreSettings { config, cache_dir: PathBuf::from(&root), password_at_launch: false };
    let now = Timestamp { unix_ms: 1_700_000_000_000 };
    let clock = Arc::new(build_manual_clock(now.unix_ms).expect("clock")) as Arc<dyn Clock>;
    let credstore = Arc::new(MemoryCredStore::new()) as Arc<dyn CredStore>;
    let (global, _receiver) = async_broadcast::broadcast(16);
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
        Arc::new(AtomicU8::new(0)),
    )
    .expect("state");

    let vault_id = VaultId::from_uuid(Uuid::from_u128(10));
    let account_id = AccountId::from_uuid(Uuid::from_u128(20));
    let vault_key = SecretKey::from_bytes([7u8; 32]);
    let vault_key_copy = SecretKey::from_bytes([7u8; 32]);
    let file_key = SecretKey::from_bytes([8u8; 32]);
    let keys = EnvelopeKeys::new(
        vec![VersionedKey::new(KeyVersion(1), vault_key_copy)],
        vec![VersionedKey::new(KeyVersion(1), file_key)],
    )
    .expect("keys");
    let key_blob = encode_keys_blob(&keys).expect("keys blob");

    let record_name = ChangeRecordName::new(VaultRevision(1), &mut state.rng).expect("record name");
    let options = encode_options(&state);

    let root_id = NodeId::from_uuid(Uuid::nil());
    let winner_node = NodeId::from_uuid(Uuid::from_u128(100));
    let loser_node = NodeId::from_uuid(Uuid::from_u128(200));

    let winner_payload = ChangeRecordHeader {
        vault_id,
        revision: VaultRevision(1),
        base_revision: VaultRevision(0),
        device_id: state.device_id,
        created_at: now,
        operations: vec![VaultOp::NodeCreated {
            record: folder_record(winner_node, Some(root_id), "Winner", now),
        }],
    };
    let loser_payload = ChangeRecordHeader {
        vault_id,
        revision: VaultRevision(1),
        base_revision: VaultRevision(0),
        device_id: state.device_id,
        created_at: now,
        operations: vec![VaultOp::NodeCreated {
            record: folder_record(loser_node, Some(root_id), "Loser", now),
        }],
    };

    let winner_bytes = encode_change_record(
        &record_name,
        &winner_payload,
        &vault_key,
        KeyVersion(1),
        &options,
        &mut state.rng,
    )
    .expect("encode winner");
    let loser_bytes = encode_change_record(
        &record_name,
        &loser_payload,
        &vault_key,
        KeyVersion(1),
        &options,
        &mut state.rng,
    )
    .expect("encode loser");

    let loser_id = ProviderObjectId::parse_bytes(b"obj-loser").expect("loser id");
    let winner_id = ProviderObjectId::parse_bytes(b"obj-winner").expect("winner id");
    let vault_location = ProviderObjectId::parse_bytes(b"vault-loc").expect("vault loc");

    let blobs = vec![(loser_id, loser_bytes.clone()), (winner_id, winner_bytes.clone())];

    let loser_stamp = ProviderTimestamp::from_provider_string("2026-01-01T00:00:02Z".to_owned());
    let winner_stamp = ProviderTimestamp::from_provider_string("2026-01-01T00:00:01Z".to_owned());
    let name_bytes = record_name.to_string().into_bytes();

    // Place the later (losing) object FIRST in list_page() order so slice order disagrees with winner.
    let items = vec![
        ObjectInfo {
            provider_object_id: b"obj-loser".to_vec(),
            name: name_bytes.clone(),
            size: loser_bytes.len() as u64,
            created_at: loser_stamp.clone(),
            modified_at: loser_stamp,
            checksum: None,
        },
        ObjectInfo {
            provider_object_id: b"obj-winner".to_vec(),
            name: name_bytes,
            size: winner_bytes.len() as u64,
            created_at: winner_stamp.clone(),
            modified_at: winner_stamp,
            checksum: None,
        },
    ];

    let provider =
        Arc::new(DuplicateRecordProvider { vault_location: vault_location.clone(), items, blobs });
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
    let root_node = folder_record(root_id, None, "root", now);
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
    state
        .db
        .rebuild_with_sync_state(&snapshot, &[], state.device_id, now, None)
        .expect("rebuild db");
    let vault_state = VaultState::from_snapshot(snapshot).expect("vault state");
    state.vault_id = Some(vault_id);
    state.key_blob = Some(key_blob);
    state.session =
        Some(VaultSession { state: vault_state, envelope_revision: types::EnvelopeRevision(1) });

    poll_once(&mut state).await.expect("poll_once");

    let session = state.session.as_ref().expect("session");
    assert!(
        session.state.nodes().contains_key(&winner_node),
        "expected winning candidate to be applied"
    );
    assert!(
        !session.state.nodes().contains_key(&loser_node),
        "expected losing candidate to be ignored"
    );
    std::fs::remove_dir_all(&root).ok();
}
