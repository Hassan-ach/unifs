#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use unifs_credstore::{CredStore, CredentialSlot, SecretBytes as StoreSecret};
use unifs_crypto::{
    decode_keys_blob, encode_keys_blob, seal_envelope, Argon2Limits, Argon2Policy, ContainerHeader,
    EnvelopeKeys, KeyPurpose, SecretKey, VersionedKey,
};
use unifs_protocol::{
    Command, CommandResult, GlobalEvent, Query, QueryReply, QueryResult, RequestEvent,
    SecretString, SyncState,
};
use unifs_provider_api::{
    CancelFlag, LocationKind, MimeType, ObjectInfo, ObjectName, PageRequest, ProviderFactory,
    ProviderObjectId, StorageProvider,
};
use unifs_support::Clock;
use unifs_types::{
    DeviceId, EncryptionMode, EnvelopeRevision, KeyVersion, NodeId, NodeKind, NodeRecord,
    NodeStatus, ProviderId, VaultId, VaultOp, VaultRevision,
};
use unifs_vault::{
    decode_change_record, decode_snapshot, encode_snapshot, DecodeLimits, EncodeOptions,
    EnvelopeObjectName, SnapshotObjectName, VaultState,
};
use uuid::Uuid;

const DECODE_LIMIT: usize = 128 * 1024 * 1024;

fn root_id() -> NodeId {
    NodeId::from_uuid(Uuid::nil())
}

fn connect_command() -> Command {
    Command::ConnectAccount { provider: ProviderId::Gdrive, reconnect_account_id: None }
}

fn create_command() -> Command {
    Command::CreateVault {
        password: SecretString::new(common::PASSWORD),
        encryption_default: EncryptionMode::Plain,
    }
}

fn unlock_command(password: &str) -> Command {
    Command::UnlockVault { password: SecretString::new(password) }
}

fn create_folder_command(name: &str) -> Command {
    Command::CreateFolder { parent_id: root_id(), name: name.to_owned() }
}

async fn ready_harness() -> (common::Harness, VaultId) {
    let harness = common::build_harness();
    harness.submit_and_wait(connect_command()).await;
    let created = harness.submit_and_wait(create_command()).await;
    let vault_id = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => *vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    let unlocked = harness.submit_and_wait(unlock_command(common::PASSWORD)).await;
    assert!(matches!(common::completed(&unlocked), CommandResult::VaultUnlocked { .. }));
    (harness, vault_id)
}

struct CloudHandle {
    provider: Box<dyn StorageProvider>,
    vault: ProviderObjectId,
}

async fn cloud_handle(harness: &common::Harness, vault_id: VaultId) -> CloudHandle {
    let accounts = match harness.query(Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => list.accounts,
        other => panic!("unexpected reply {other:?}"),
    };
    let credentials = harness
        .credstore
        .load(&CredentialSlot::oauth_account(vault_id, accounts[0].account_id))
        .expect("credstore load")
        .expect("oauth credentials present");
    let provider = harness.factory.restore(credentials.as_bytes()).expect("provider restore");
    let vault = provider.ensure_location(LocationKind::Vault).await.expect("vault location");
    CloudHandle { provider, vault }
}

async fn listed_objects(
    provider: &dyn StorageProvider,
    vault: &ProviderObjectId,
) -> Vec<ObjectInfo> {
    let mut items = Vec::new();
    let mut page_token = None;
    loop {
        let page = provider
            .list_page(
                vault,
                &PageRequest { page_size: 1000, page_token: page_token.clone() },
                &CancelFlag::new(),
            )
            .await
            .expect("vault listing");
        items.extend(page.items);
        match page.next_token {
            Some(token) => page_token = Some(token),
            None => break,
        }
    }
    items
}

fn change_records(objects: &[ObjectInfo]) -> Vec<&ObjectInfo> {
    objects
        .iter()
        .filter(|object| {
            std::str::from_utf8(&object.name).is_ok_and(|name| name.starts_with("change-"))
        })
        .collect()
}

async fn change_record_key_versions(
    provider: &dyn StorageProvider,
    vault: &ProviderObjectId,
) -> Vec<KeyVersion> {
    let objects = listed_objects(provider, vault).await;
    let mut versions = Vec::new();
    for object in change_records(&objects) {
        let id = ProviderObjectId::parse_bytes(&object.provider_object_id).expect("object id");
        let mut body = provider.open_download(&id, None).await.expect("record download");
        let mut bytes = Vec::new();
        loop {
            let chunk =
                body.read_chunk(8 * 1024 * 1024, &CancelFlag::new()).await.expect("record chunk");
            if chunk.is_empty() {
                break;
            }
            bytes.extend_from_slice(&chunk);
        }
        versions.push(ContainerHeader::decode(&bytes).expect("record header").key_version());
    }
    versions
}

fn load_vault_keys(harness: &common::Harness, vault_id: VaultId) -> EnvelopeKeys {
    let blob = harness
        .credstore
        .load(&CredentialSlot::vault_keys(vault_id))
        .expect("vault key blob load")
        .expect("vault key blob present");
    decode_keys_blob(blob.as_bytes()).expect("vault key blob decode")
}

fn replace_local_keyring(harness: &common::Harness, vault_id: VaultId, keys: &EnvelopeKeys) {
    let blob = encode_keys_blob(keys).expect("vault key blob encode");
    let secret = StoreSecret::new(blob.expose().to_vec());
    harness
        .credstore
        .store(&CredentialSlot::vault_keys(vault_id), &secret)
        .expect("vault key blob store");
}

fn carried_file_keys(keys: &EnvelopeKeys) -> Vec<VersionedKey> {
    keys.file_keys()
        .iter()
        .map(|entry| VersionedKey::new(entry.version(), entry.key().duplicate()))
        .collect()
}

fn encode_options_of(config: &unifs_support::AppConfig) -> EncodeOptions {
    EncodeOptions::new(config.container_segment_size(), config.compression_zstd_level())
}

async fn upload_named(
    provider: &dyn StorageProvider,
    vault: &ProviderObjectId,
    name: &str,
    bytes: &[u8],
) {
    let object_name = ObjectName::from_bytes(name.as_bytes()).expect("object name");
    let mime = MimeType::from_bytes(b"application/octet-stream").expect("mime");
    unifs_sync::upload_object(provider, vault, &object_name, bytes, &mime, &CancelFlag::new())
        .await
        .expect("object upload");
}

async fn read_object(provider: &dyn StorageProvider, id: &ProviderObjectId) -> Vec<u8> {
    let mut body = provider.open_download(id, None).await.expect("object download");
    let mut bytes = Vec::new();
    loop {
        let chunk =
            body.read_chunk(8 * 1024 * 1024, &CancelFlag::new()).await.expect("object chunk");
        if chunk.is_empty() {
            break;
        }
        bytes.extend_from_slice(&chunk);
    }
    bytes
}

async fn delete_object(provider: &dyn StorageProvider, object: &ObjectInfo) {
    let id = ProviderObjectId::parse_bytes(&object.provider_object_id).expect("object id");
    provider.delete_object(&id).await.expect("object delete");
}

async fn complete_foreign_rotation(harness: &common::Harness, vault_id: VaultId) -> EnvelopeKeys {
    let keys = load_vault_keys(harness, vault_id);
    let config = common::test_config();
    let mut rng = unifs_testkit::build_fixed_rng(77);
    let new_key = SecretKey::generate(&mut rng).expect("vault key generation");
    let newest =
        keys.vault_keys().iter().map(|entry| entry.version().0).max().expect("vault key list");
    let new_version = KeyVersion(newest + 1);
    let rotated = EnvelopeKeys::new(
        vec![VersionedKey::new(new_version, new_key.duplicate())],
        carried_file_keys(&keys),
    )
    .expect("rotated key list");

    let handle = cloud_handle(harness, vault_id).await;
    let objects = listed_objects(&*handle.provider, &handle.vault).await;
    let mut old_snapshot = None;
    let mut old_envelopes = Vec::new();
    let mut envelope_revision = 0;
    for object in &objects {
        let name = std::str::from_utf8(&object.name).expect("object name text");
        if name.starts_with("snapshot-") {
            old_snapshot = Some(object.clone());
        } else if name.starts_with("envelope-") {
            old_envelopes.push(object.clone());
            let parsed = EnvelopeObjectName::parse(name).expect("envelope name");
            envelope_revision = envelope_revision.max(parsed.revision().0);
        }
    }
    let old_snapshot = old_snapshot.expect("vault snapshot present");
    let snapshot_name =
        SnapshotObjectName::parse(std::str::from_utf8(&old_snapshot.name).expect("snapshot name"))
            .expect("snapshot name parse");
    let bytes = read_object(
        &*handle.provider,
        &ProviderObjectId::parse_bytes(&old_snapshot.provider_object_id).expect("snapshot id"),
    )
    .await;
    let header = ContainerHeader::decode(&bytes).expect("snapshot header");
    let current_key =
        keys.key_for_version(KeyPurpose::Vault, header.key_version()).expect("current vault key");
    let mut payload = decode_snapshot(
        &snapshot_name,
        current_key,
        vault_id,
        &bytes,
        &DecodeLimits::new(DECODE_LIMIT),
    )
    .expect("snapshot decode");
    payload.vault_key_version = new_version;
    let snapshot_bytes =
        encode_snapshot(&snapshot_name, &payload, &new_key, &encode_options_of(&config), &mut rng)
            .expect("snapshot encode");
    upload_named(&*handle.provider, &handle.vault, &snapshot_name.to_string(), &snapshot_bytes)
        .await;
    delete_object(&*handle.provider, &old_snapshot).await;
    for object in objects.iter().filter(|object| {
        std::str::from_utf8(&object.name).is_ok_and(|name| name.starts_with("change-"))
    }) {
        delete_object(&*handle.provider, object).await;
    }
    let revision = EnvelopeRevision(envelope_revision + 1);
    let envelope = seal_envelope(
        common::PASSWORD.as_bytes(),
        revision,
        &rotated,
        &Argon2Policy::from_config(&config),
        &Argon2Limits::from_config(&config),
        &mut rng,
    )
    .expect("envelope seal");
    upload_named(
        &*handle.provider,
        &handle.vault,
        &EnvelopeObjectName::new(revision).to_string(),
        &envelope,
    )
    .await;
    for object in &old_envelopes {
        delete_object(&*handle.provider, object).await;
    }
    rotated
}

async fn publish_foreign_password_change(harness: &common::Harness, vault_id: VaultId) {
    let keys = load_vault_keys(harness, vault_id);
    let config = common::test_config();
    let mut rng = unifs_testkit::build_fixed_rng(78);
    let handle = cloud_handle(harness, vault_id).await;
    let objects = listed_objects(&*handle.provider, &handle.vault).await;
    let mut old_envelopes = Vec::new();
    let mut envelope_revision = 0;
    for object in &objects {
        let name = std::str::from_utf8(&object.name).expect("object name text");
        if name.starts_with("envelope-") {
            old_envelopes.push(object.clone());
            let parsed = EnvelopeObjectName::parse(name).expect("envelope name");
            envelope_revision = envelope_revision.max(parsed.revision().0);
        }
    }
    let revision = EnvelopeRevision(envelope_revision + 1);
    let envelope = seal_envelope(
        common::NEW_PASSWORD.as_bytes(),
        revision,
        &keys,
        &Argon2Policy::from_config(&config),
        &Argon2Limits::from_config(&config),
        &mut rng,
    )
    .expect("envelope seal");
    upload_named(
        &*handle.provider,
        &handle.vault,
        &EnvelopeObjectName::new(revision).to_string(),
        &envelope,
    )
    .await;
    for object in &old_envelopes {
        delete_object(&*handle.provider, object).await;
    }
}

#[tokio::test]
async fn a_stale_session_refuses_to_commit_after_a_foreign_rotation() {
    let (harness, vault_id) = ready_harness().await;

    complete_foreign_rotation(&harness, vault_id).await;

    let refused = harness.submit_and_wait(create_folder_command("Pics")).await;
    assert_eq!(common::failed(&refused).code.as_str(), "app.sync.stale_key");

    let handle = cloud_handle(&harness, vault_id).await;
    let objects = listed_objects(&*handle.provider, &handle.vault).await;
    assert!(
        change_records(&objects).is_empty(),
        "a refused commit must not leave a record sealed under the superseded key"
    );

    let re_unlocked = harness.submit_and_wait(unlock_command(common::PASSWORD)).await;
    match common::completed(&re_unlocked) {
        CommandResult::VaultUnlocked { envelope_revision, .. } => {
            assert_eq!(*envelope_revision, EnvelopeRevision(2));
        }
        other => panic!("unexpected result {other:?}"),
    }
    let retried = harness.submit_and_wait(create_folder_command("Pics")).await;
    assert!(matches!(common::completed(&retried), CommandResult::FolderCreated { .. }));
    assert_eq!(
        change_record_key_versions(&*handle.provider, &handle.vault).await,
        vec![KeyVersion(2)]
    );
}

#[tokio::test]
async fn a_commit_proceeds_when_only_the_envelope_revision_moved() {
    let (harness, vault_id) = ready_harness().await;

    publish_foreign_password_change(&harness, vault_id).await;

    let events = harness.submit_and_wait(create_folder_command("Pics")).await;
    assert!(matches!(common::completed(&events), CommandResult::FolderCreated { .. }));
}

#[tokio::test]
async fn a_commit_fails_fast_when_the_keyring_no_longer_holds_the_session_key_version() {
    let (harness, vault_id) = ready_harness().await;

    let keys = load_vault_keys(&harness, vault_id);
    let mut rng = unifs_testkit::build_fixed_rng(79);
    let new_key = SecretKey::generate(&mut rng).expect("vault key generation");
    let newest =
        keys.vault_keys().iter().map(|entry| entry.version().0).max().expect("vault key list");
    let replaced = EnvelopeKeys::new(
        vec![VersionedKey::new(KeyVersion(newest + 1), new_key)],
        carried_file_keys(&keys),
    )
    .expect("rotated key list");
    replace_local_keyring(&harness, vault_id, &replaced);

    let refused = harness.submit_and_wait(create_folder_command("Pics")).await;
    assert_eq!(common::failed(&refused).code.as_str(), "app.sync.stale_key");

    let handle = cloud_handle(&harness, vault_id).await;
    let objects = listed_objects(&*handle.provider, &handle.vault).await;
    assert!(change_records(&objects).is_empty(), "a refused commit must not upload anything");
}

async fn replay_cloud_state(
    handle: &CloudHandle,
    vault_id: VaultId,
    keys: &EnvelopeKeys,
) -> VaultState {
    let objects = listed_objects(&*handle.provider, &handle.vault).await;
    let mut newest: Option<(VaultRevision, SnapshotObjectName, ObjectInfo)> = None;
    for object in &objects {
        let Ok(text) = std::str::from_utf8(&object.name) else {
            continue;
        };
        let Ok(name) = SnapshotObjectName::parse(text) else {
            continue;
        };
        if newest.as_ref().is_none_or(|(revision, _, _)| name.revision() > *revision) {
            newest = Some((name.revision(), name, object.clone()));
        }
    }
    let (_, snapshot_name, snapshot_object) = newest.expect("snapshot present");
    let snapshot_id = ProviderObjectId::parse_bytes(&snapshot_object.provider_object_id)
        .expect("snapshot identifier");
    let bytes = read_object(&*handle.provider, &snapshot_id).await;
    let header = ContainerHeader::decode(&bytes).expect("snapshot header");
    let key = keys.key_for_version(KeyPurpose::Vault, header.key_version()).expect("vault key");
    let payload =
        decode_snapshot(&snapshot_name, key, vault_id, &bytes, &DecodeLimits::new(DECODE_LIMIT))
            .expect("snapshot decode");
    let mut state = VaultState::from_snapshot(payload).expect("vault state");
    let mut records = Vec::new();
    for object in change_records(&objects) {
        let candidate = unifs_sync::change_record_candidate(object).expect("change candidate");
        let id = ProviderObjectId::parse_bytes(&object.provider_object_id).expect("record id");
        let bytes = read_object(&*handle.provider, &id).await;
        let header = ContainerHeader::decode(&bytes).expect("record header");
        let key =
            keys.key_for_version(KeyPurpose::Vault, header.key_version()).expect("record key");
        records.push(
            decode_change_record(
                &candidate.name,
                key,
                header.key_version(),
                vault_id,
                &bytes,
                &DecodeLimits::new(DECODE_LIMIT),
            )
            .expect("record decode"),
        );
    }
    records.sort_by_key(|record| record.revision.0);
    for record in records {
        state = state.apply_change_record(&record).expect("replay");
    }
    state
}

async fn publish_foreign_folder_commit(
    harness: &common::Harness,
    vault_id: VaultId,
    name: &str,
) -> VaultRevision {
    let keys = load_vault_keys(harness, vault_id);
    let config = common::test_config();
    let handle = cloud_handle(harness, vault_id).await;
    let state = replay_cloud_state(&handle, vault_id, &keys).await;
    let mut rng = unifs_testkit::build_fixed_rng(82);
    let at = harness.clock.now().expect("clock");
    let record = NodeRecord {
        node_id: NodeId::from_uuid(Uuid::new_v4()),
        parent_id: Some(root_id()),
        kind: NodeKind::Folder,
        name: name.to_owned(),
        created_at: at,
        modified_at: at,
        mime_type: None,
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
    let intent = unifs_sync::prepare_change_record(
        &state,
        DeviceId::from_uuid(Uuid::new_v4()),
        vec![VaultOp::NodeCreated { record }],
        &*harness.clock,
        &mut rng,
    )
    .expect("foreign commit intent");
    let newest =
        keys.vault_keys().iter().map(|entry| entry.version().0).max().expect("vault key list");
    let key = keys.key_for_version(KeyPurpose::Vault, KeyVersion(newest)).expect("vault key");
    let bytes = unifs_vault::encode_change_record(
        &intent.name,
        &intent.record,
        key,
        KeyVersion(newest),
        &encode_options_of(&config),
        &mut rng,
    )
    .expect("foreign record encode");
    upload_named(&*handle.provider, &handle.vault, &intent.name.to_string(), &bytes).await;
    intent.record.revision
}

#[tokio::test]
async fn rotation_keeps_a_foreign_commit_that_lands_after_the_rotation_started() {
    let harness = common::build_harness_quiet();
    harness.submit_and_wait(connect_command()).await;
    let created = harness.submit_and_wait(create_command()).await;
    let vault_id = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => *vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    harness.submit_and_wait(unlock_command(common::PASSWORD)).await;

    let local = harness.submit_and_wait(create_folder_command("Local")).await;
    assert!(matches!(common::completed(&local), CommandResult::FolderCreated { .. }));

    let accounts = match harness.query(Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => list.accounts,
        other => panic!("unexpected reply {other:?}"),
    };
    let credentials = harness
        .credstore
        .load(&CredentialSlot::oauth_account(vault_id, accounts[0].account_id))
        .expect("credstore load")
        .expect("oauth credentials present");

    harness
        .factory
        .arm_failure_after(credentials.as_bytes(), "begin_upload", "provider.transient", None, 1)
        .expect("arm the dual-envelope upload");
    let failed = harness
        .submit_and_wait(Command::RotateVaultKey { password: SecretString::new(common::PASSWORD) })
        .await;
    assert!(matches!(common::terminal(&failed), RequestEvent::Failed(_)));
    harness
        .factory
        .arm_failure(credentials.as_bytes(), "revoke", "provider.transient", None)
        .expect("disarm the staged failure");

    let foreign_revision = publish_foreign_folder_commit(&harness, vault_id, "Foreign").await;
    assert_eq!(foreign_revision, VaultRevision(3));

    let resumed = harness
        .app
        .resume_rotation(&SecretString::new(common::PASSWORD))
        .await
        .expect("rotation resume");
    assert!(matches!(resumed, CommandResult::VaultKeyRotated { .. }));

    let unlocked = harness.submit_and_wait(unlock_command(common::PASSWORD)).await;
    assert!(matches!(common::completed(&unlocked), CommandResult::VaultUnlocked { .. }));
    match harness.query(Query::ListFolder { parent_id: root_id() }).await {
        QueryReply::Ok(QueryResult::FolderListing(listing)) => {
            let names: Vec<&str> =
                listing.entries.iter().map(|entry| entry.name.as_str()).collect();
            assert!(names.contains(&"Local"), "the rotation lost its own change: {names:?}");
            assert!(
                names.contains(&"Foreign"),
                "the rotation deleted a concurrent commit: {names:?}"
            );
        }
        other => panic!("unexpected reply {other:?}"),
    }
}

async fn publish_foreign_folder_commits(
    harness: &common::Harness,
    vault_id: VaultId,
    count: usize,
) -> VaultRevision {
    let keys = load_vault_keys(harness, vault_id);
    let config = common::test_config();
    let handle = cloud_handle(harness, vault_id).await;
    let mut state = replay_cloud_state(&handle, vault_id, &keys).await;
    let mut rng = unifs_testkit::build_fixed_rng(83);
    let mut last = state.revision();
    for index in 0..count {
        let at = harness.clock.now().expect("clock");
        let record = NodeRecord {
            node_id: NodeId::from_uuid(Uuid::new_v4()),
            parent_id: Some(root_id()),
            kind: NodeKind::Folder,
            name: format!("Foreign {index}"),
            created_at: at,
            modified_at: at,
            mime_type: None,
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
        let intent = unifs_sync::prepare_change_record(
            &state,
            DeviceId::from_uuid(Uuid::new_v4()),
            vec![VaultOp::NodeCreated { record }],
            &*harness.clock,
            &mut rng,
        )
        .expect("foreign commit intent");
        let newest =
            keys.vault_keys().iter().map(|entry| entry.version().0).max().expect("vault key list");
        let key = keys.key_for_version(KeyPurpose::Vault, KeyVersion(newest)).expect("vault key");
        let bytes = unifs_vault::encode_change_record(
            &intent.name,
            &intent.record,
            key,
            KeyVersion(newest),
            &encode_options_of(&config),
            &mut rng,
        )
        .expect("foreign record encode");
        upload_named(&*handle.provider, &handle.vault, &intent.name.to_string(), &bytes).await;
        last = intent.record.revision;
        state = state.apply_change_record(&intent.record).expect("foreign replay");
    }
    last
}

#[tokio::test]
async fn a_commit_catches_up_with_more_than_three_foreign_revisions() {
    let harness = common::build_harness_quiet();
    harness.submit_and_wait(connect_command()).await;
    let created = harness.submit_and_wait(create_command()).await;
    let vault_id = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => *vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    harness.submit_and_wait(unlock_command(common::PASSWORD)).await;

    let last = publish_foreign_folder_commits(&harness, vault_id, 4).await;
    assert_eq!(last, VaultRevision(4));

    let events = harness.submit_and_wait(create_folder_command("Local")).await;
    match common::terminal(&events) {
        RequestEvent::Completed(CommandResult::FolderCreated { .. }) => {}
        other => panic!("the commit must catch up with the log, got {other:?}"),
    }
    match harness.query(Query::ListFolder { parent_id: root_id() }).await {
        QueryReply::Ok(QueryResult::FolderListing(listing)) => {
            let names: Vec<&str> =
                listing.entries.iter().map(|entry| entry.name.as_str()).collect();
            assert!(names.contains(&"Local"), "{names:?}");
            for index in 0..4 {
                let name = format!("Foreign {index}");
                assert!(names.contains(&name.as_str()), "missing {name}: {names:?}");
            }
        }
        other => panic!("unexpected reply {other:?}"),
    }
}

#[tokio::test]
async fn a_reencrypted_commit_replaces_the_stale_key_record() {
    let (harness, vault_id) = ready_harness().await;
    let original = load_vault_keys(&harness, vault_id);
    let rotated = complete_foreign_rotation(&harness, vault_id).await;
    let mut versions = Vec::new();
    for entry in original.vault_keys() {
        versions.push(VersionedKey::new(entry.version(), entry.key().duplicate()));
    }
    for entry in rotated.vault_keys() {
        versions.push(VersionedKey::new(entry.version(), entry.key().duplicate()));
    }
    let both =
        EnvelopeKeys::new(versions, carried_file_keys(&original)).expect("combined key list");
    replace_local_keyring(&harness, vault_id, &both);

    let events = harness.submit_and_wait(create_folder_command("Pics")).await;
    match common::terminal(&events) {
        RequestEvent::Completed(CommandResult::FolderCreated { .. }) => {}
        other => panic!("the re-encrypted commit must converge, got {other:?}"),
    }

    let handle = cloud_handle(&harness, vault_id).await;
    assert_eq!(
        change_record_key_versions(&*handle.provider, &handle.vault).await,
        vec![KeyVersion(2)]
    );
}

#[tokio::test]
async fn a_commit_after_a_local_rotation_seals_under_the_rotated_key() {
    let (harness, vault_id) = ready_harness().await;

    let rotated = harness
        .submit_and_wait(Command::RotateVaultKey { password: SecretString::new(common::PASSWORD) })
        .await;
    match common::completed(&rotated) {
        CommandResult::VaultKeyRotated { key_version, .. } => assert_eq!(key_version.0, 2),
        other => panic!("unexpected result {other:?}"),
    }

    let created = harness.submit_and_wait(create_folder_command("Pics")).await;
    assert!(matches!(common::completed(&created), CommandResult::FolderCreated { .. }));

    let handle = cloud_handle(&harness, vault_id).await;
    assert_eq!(
        change_record_key_versions(&*handle.provider, &handle.vault).await,
        vec![KeyVersion(2), KeyVersion(2)]
    );
}

#[tokio::test]
async fn a_rebuild_after_a_compaction_gap_reports_conflict() {
    let (harness, vault_id) = ready_harness().await;
    let one = harness.submit_and_wait(create_folder_command("One")).await;
    assert!(matches!(common::completed(&one), CommandResult::FolderCreated { .. }));
    let two = harness.submit_and_wait(create_folder_command("Two")).await;
    assert!(matches!(common::completed(&two), CommandResult::FolderCreated { .. }));

    let handle = cloud_handle(&harness, vault_id).await;
    let objects = listed_objects(&*handle.provider, &handle.vault).await;
    let first = change_records(&objects)
        .into_iter()
        .find(|object| {
            std::str::from_utf8(&object.name)
                .is_ok_and(|name| name.starts_with("change-00000000000000000001-"))
        })
        .expect("the first change record");
    delete_object(&*handle.provider, first).await;

    let mut events = harness.app.handle();
    let unlocked = harness.submit_and_wait(unlock_command(common::PASSWORD)).await;
    assert!(matches!(common::completed(&unlocked), CommandResult::VaultUnlocked { .. }));
    let mut conflict = false;
    while let Ok(Some(event)) = events.try_next_event() {
        if let GlobalEvent::SyncStateChanged(change) = event {
            if change.state == SyncState::Conflict {
                conflict = true;
            }
        }
    }
    assert!(conflict, "a replay gap must emit the conflict sync state");
}
