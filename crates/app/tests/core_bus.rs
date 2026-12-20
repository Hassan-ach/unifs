#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use credstore::CredStore;
mod common;

use protocol::{Query, QueryReply, QueryResult, SessionState, PROTOCOL_VERSION};

use credstore::CredentialSlot;
use crypto::{decode_keys_blob, KeyPurpose};
use protocol::{Command, CommandResult, SecretString, UnlockMethod};
use protocol::{GlobalEvent, SyncState};
use provider_api::{
    CancelFlag, LocationKind, MimeType, ObjectName, PageRequest, ProviderFactory, QuotaState,
};
use std::path::PathBuf;
use support::{build_config, ConfigValue};
use types::NodeId;
use types::{
    ChangeRecordHeader, DeviceId, KeyVersion, NodeKind, NodeRecord, NodeStatus, RequestId,
    Timestamp, VaultOp, VaultRevision,
};
use types::{EncryptionMode, ProviderId};
use uuid::Uuid;
use vault::ChangeRecordName;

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
fn root_id() -> NodeId {
    NodeId::from_uuid(Uuid::nil())
}
async fn ready_harness() -> common::Harness {
    let harness = common::build_harness();
    harness.submit_and_wait(connect_command()).await;
    harness.submit_and_wait(create_command()).await;
    harness
}
fn reconnect_command(account_id: types::AccountId) -> Command {
    Command::ConnectAccount { provider: ProviderId::Gdrive, reconnect_account_id: Some(account_id) }
}
async fn vault_change_record_count(harness: &common::Harness, vault_id: types::VaultId) -> usize {
    let credentials = master_credentials(harness, vault_id).await;
    let provider = harness.factory.restore(credentials.as_bytes()).expect("provider restore");
    let vault = provider.ensure_location(LocationKind::Vault).await.expect("vault location");
    let mut count = 0;
    let mut token = None;
    loop {
        let page = provider
            .list_page(
                &vault,
                &PageRequest { page_size: 1000, page_token: token.clone() },
                &CancelFlag::new(),
            )
            .await
            .expect("vault listing");
        count += page
            .items
            .iter()
            .filter(|object| {
                std::str::from_utf8(&object.name).is_ok_and(|name| name.starts_with("change-"))
            })
            .count();
        token = page.next_token;
        if token.is_none() {
            break;
        }
    }
    count
}
async fn master_credentials(
    harness: &common::Harness,
    vault_id: types::VaultId,
) -> credstore::SecretBytes {
    let accounts = match harness.query(Query::ListAccounts).await {
        QueryReply::Ok(QueryResult::Accounts(list)) => list.accounts,
        other => panic!("unexpected reply {other:?}"),
    };
    harness
        .credstore
        .load(&CredentialSlot::oauth_account(vault_id, accounts[0].account_id))
        .expect("credential store load")
        .expect("oauth credentials present")
}
async fn newest_envelope_versions(harness: &common::Harness, vault_id: types::VaultId) -> Vec<u32> {
    let credentials = master_credentials(harness, vault_id).await;
    let provider = harness.factory.restore(credentials.as_bytes()).expect("provider restore");
    let vault = provider.ensure_location(LocationKind::Vault).await.expect("vault location");
    let mut objects = Vec::new();
    let mut token = None;
    loop {
        let page = provider
            .list_page(
                &vault,
                &PageRequest { page_size: 1000, page_token: token.clone() },
                &CancelFlag::new(),
            )
            .await
            .expect("vault listing");
        objects.extend(page.items);
        token = page.next_token;
        if token.is_none() {
            break;
        }
    }
    let mut newest: Option<(u64, Vec<u8>)> = None;
    for object in objects {
        let Ok(text) = std::str::from_utf8(&object.name) else {
            continue;
        };
        let Ok(name) = vault::EnvelopeObjectName::parse(text) else {
            continue;
        };
        let revision = name.revision().0;
        if newest.as_ref().is_none_or(|(best, _)| revision > *best) {
            let id = types::ProviderObjectId::parse_bytes(&object.provider_object_id)
                .expect("envelope identifier");
            let mut body = provider.open_download(&id, None).await.expect("envelope download");
            let mut bytes = Vec::new();
            loop {
                let chunk = body
                    .read_chunk(8 * 1024 * 1024, &CancelFlag::new())
                    .await
                    .expect("envelope chunk");
                if chunk.is_empty() {
                    break;
                }
                bytes.extend_from_slice(&chunk);
            }
            newest = Some((revision, bytes));
        }
    }
    let (_, bytes) = newest.expect("envelope present");
    let config = common::test_config();
    let opened = crypto::open_envelope(
        common::PASSWORD.as_bytes(),
        &bytes,
        &crypto::Argon2Limits::from_config(&config),
    )
    .expect("envelope open");
    let mut versions: Vec<u32> =
        opened.into_keys().vault_keys().iter().map(|entry| entry.version().0).collect();
    versions.sort_unstable();
    versions
}
#[allow(clippy::too_many_arguments)]
fn inject_upload_journal(
    path: &std::path::Path,
    operation: storage::OperationId,
    request_id: RequestId,
    file_id: NodeId,
    part: &types::PartRecord,
    state: storage::UploadState,
    record: Option<&str>,
    now: Timestamp,
    complete_part: bool,
) -> types::AccountId {
    let mut database = db::Database::open(path).unwrap();
    let plan = storage::PlacementPlan {
        stored_size: part.byte_length,
        parts: vec![storage::PartPlan {
            part_index: part.part_index,
            byte_offset: part.byte_offset,
            byte_length: part.byte_length,
            account_id: part.account_id,
        }],
    };
    let mut journal = storage::UploadJournal::start(operation, file_id, &plan, now);
    journal.state = state;
    journal.vault_commit_record = record.map(str::to_owned);
    journal.parts[0].confirmed_offset = part.byte_length;
    if complete_part {
        journal.parts[0].provider_object_id = Some(part.provider_object_id.clone());
        journal.parts[0].cloud_object_name = Some(part.cloud_object_name);
        journal.parts[0].provider_hash = part.provider_hash.clone();
        journal.parts[0].app_hash = part.app_hash.clone();
        journal.parts[0].provider_modified_at = Some(part.provider_modified_at.clone());
        journal.parts[0].status = types::PartStatus::Verified;
    }
    let record = storage::JournalRecord::Upload(journal);
    let payload = app::encode_storage_journal(&record).unwrap();
    database.append_journal(request_id, db::JournalKind::Upload, &payload, now).unwrap();
    database.reserve(request_id, part.account_id, part.byte_length).unwrap();
    part.account_id
}
async fn three_account_setup(
    harness: &common::Harness,
    path: &std::path::Path,
) -> (types::VaultId, Vec<types::AccountId>) {
    let mut ids = Vec::new();
    for _ in 0..3 {
        let events = harness.submit_and_wait(connect_command()).await;
        match common::completed(&events) {
            CommandResult::AccountConnected { account } => ids.push(account.account_id),
            other => panic!("unexpected result {other:?}"),
        }
    }
    let created = harness.submit_and_wait(create_command()).await;
    let vault_id = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => *vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    let _ = path;
    (vault_id, ids)
}

#[path = "core_bus/account_migration.rs"]
mod account_migration;
#[path = "core_bus/account_roles.rs"]
mod account_roles;
#[path = "core_bus/builder_edges.rs"]
mod builder_edges;
#[path = "core_bus/core_queries.rs"]
mod core_queries;
#[path = "core_bus/file_transfers.rs"]
mod file_transfers;
#[path = "core_bus/journal_commit.rs"]
mod journal_commit;
#[path = "core_bus/restart_recovery.rs"]
mod restart_recovery;
#[path = "core_bus/vault_lifecycle.rs"]
mod vault_lifecycle;

struct NoVideoDecoder;

impl app::VideoFrameDecoder for NoVideoDecoder {
    fn decode_frame(&self, _bytes: &[u8]) -> Result<Option<app::DecodedVideoFrame>, app::AppError> {
        Ok(None)
    }
}
