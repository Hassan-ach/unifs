#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use unifs_storage::{
    AccountId, AppHash, CrashDecision, DeleteEffect, DeleteEvent, DeleteJournal,
    DeletePartLocation, DownloadEffect, DownloadEvent, DownloadJournal, FlagReason, OperationId,
    PartIndex, PartPlan, PlacementPlan, ProviderHash, ProviderObjectId, ProviderTimestamp,
    RelocationEffect, RelocationEvent, RelocationJournal, RelocationKind, Timestamp, UploadEffect,
    UploadEvent, UploadJournal, UploadState,
};
use unifs_types::{CloudObjectName, FileId, PartStatus, ProviderChecksumAlg};

fn now(millis: i64) -> Timestamp {
    Timestamp { unix_ms: millis }
}

fn operation_id() -> OperationId {
    OperationId::from_bytes([7u8; 16])
}

fn file_id() -> FileId {
    FileId::parse_str("10000000-0000-0000-0000-000000000001").expect("file id")
}

fn plan() -> PlacementPlan {
    PlacementPlan {
        stored_size: 10,
        parts: vec![
            PartPlan {
                part_index: PartIndex(0),
                byte_offset: 0,
                byte_length: 6,
                account_id: AccountId::parse_str("00000000-0000-0000-0000-000000000001")
                    .expect("account"),
            },
            PartPlan {
                part_index: PartIndex(1),
                byte_offset: 6,
                byte_length: 4,
                account_id: AccountId::parse_str("00000000-0000-0000-0000-000000000002")
                    .expect("account"),
            },
        ],
    }
}

fn token() -> unifs_storage::UploadToken {
    unifs_storage::UploadToken::from_bytes(b"token").expect("token")
}

fn object_name() -> CloudObjectName {
    CloudObjectName::from_bytes([3u8; 16])
}

fn provider_object_id() -> ProviderObjectId {
    ProviderObjectId::new("object-1".to_owned()).expect("object id")
}

fn provider_hash() -> ProviderHash {
    ProviderHash { algorithm: ProviderChecksumAlg::Md5, digest: vec![0u8; 16] }
}

fn app_hash() -> AppHash {
    AppHash { digest: vec![1u8; 32] }
}

fn provider_time() -> ProviderTimestamp {
    ProviderTimestamp::from_provider_string("2026-01-01T00:00:00.000Z".to_owned())
}

fn finish_part(journal: &mut UploadJournal, index: u32, millis: i64) -> UploadEffect {
    journal
        .apply(
            UploadEvent::PartFinished {
                part_index: index,
                provider_object_id: provider_object_id(),
                provider_hash: Some(provider_hash()),
                provider_modified_at: provider_time(),
                app_hash: app_hash(),
            },
            now(millis),
        )
        .expect("part finished")
}

#[test]
fn upload_walks_every_state_in_order() {
    let mut journal = UploadJournal::start(operation_id(), file_id(), &plan(), now(0));
    assert_eq!(journal.state, UploadState::Planned);
    assert_eq!(
        journal.apply(UploadEvent::Reserve, now(1)).expect("reserve"),
        UploadEffect::Reserve
    );
    assert_eq!(journal.state, UploadState::Reserved);
    assert_eq!(
        journal
            .apply(
                UploadEvent::BeginPart {
                    part_index: 0,
                    cloud_object_name: object_name(),
                    token: token(),
                },
                now(2),
            )
            .expect("begin"),
        UploadEffect::UploadPart { part_index: 0 }
    );
    assert_eq!(journal.state, UploadState::Uploading);
    journal
        .apply(UploadEvent::PieceSent { part_index: 0, confirmed_offset: 6 }, now(3))
        .expect("piece");
    assert_eq!(journal.parts[0].confirmed_offset, 6);
    assert_eq!(finish_part(&mut journal, 0, 4), UploadEffect::UploadPart { part_index: 1 });
    journal
        .apply(
            UploadEvent::BeginPart {
                part_index: 1,
                cloud_object_name: object_name(),
                token: token(),
            },
            now(5),
        )
        .expect("begin");
    journal
        .apply(UploadEvent::PieceSent { part_index: 1, confirmed_offset: 4 }, now(6))
        .expect("piece");
    assert_eq!(finish_part(&mut journal, 1, 7), UploadEffect::VerifyParts);
    assert_eq!(journal.state, UploadState::Uploading);
    assert_eq!(
        journal.apply(UploadEvent::PartsVerified, now(8)).expect("verified"),
        UploadEffect::CommitVault
    );
    assert_eq!(journal.state, UploadState::PartsVerified);
    journal
        .apply(
            UploadEvent::VaultCommitStarted {
                record: "change-00000000000000000001-00000000".to_owned(),
            },
            now(9),
        )
        .expect("started");
    assert_eq!(
        journal.apply(UploadEvent::VaultCommitted, now(9)).expect("committed"),
        UploadEffect::ReleaseReservations
    );
    assert_eq!(journal.apply(UploadEvent::Finish, now(10)).expect("finish"), UploadEffect::Finish);
    assert_eq!(journal.state, UploadState::Complete);
    assert_eq!(journal.after_crash(), CrashDecision::Nothing);
}

#[test]
fn upload_rejects_skipped_and_repeated_events() {
    let mut journal = UploadJournal::start(operation_id(), file_id(), &plan(), now(0));
    assert!(journal.apply(UploadEvent::VaultCommitted, now(1)).is_err());
    journal.apply(UploadEvent::Reserve, now(2)).expect("reserve");
    assert!(journal.apply(UploadEvent::Reserve, now(3)).is_err());
    assert!(journal.apply(UploadEvent::Finish, now(4)).is_err());
}

#[test]
fn a_vault_commit_in_flight_records_the_record_and_resumes() {
    let mut journal = UploadJournal::start(operation_id(), file_id(), &plan(), now(0));
    journal.apply(UploadEvent::Reserve, now(1)).expect("reserve");
    journal.state = UploadState::PartsVerified;
    let record = "change-00000000000000000001-00000000".to_owned();
    assert_eq!(
        journal
            .apply(UploadEvent::VaultCommitStarted { record: record.clone() }, now(3))
            .expect("started"),
        UploadEffect::CommitVault
    );
    assert_eq!(journal.state, UploadState::VaultCommitInFlight);
    assert_eq!(journal.vault_commit_record.as_deref(), Some(record.as_str()));
    assert_eq!(journal.resume(), UploadEffect::ResolveVaultCommit);
    assert_eq!(journal.after_crash(), CrashDecision::Resume);
    assert!(journal
        .apply(UploadEvent::VaultCommitStarted { record: "again".to_owned() }, now(4))
        .is_err());
    journal.apply(UploadEvent::VaultCommitted, now(5)).expect("committed");
    assert_eq!(journal.state, UploadState::VaultCommitted);
    assert_eq!(journal.after_crash(), CrashDecision::RollForward);
}

#[test]
fn upload_crash_decision_rolls_back_before_commit_and_forward_after() {
    let mut journal = UploadJournal::start(operation_id(), file_id(), &plan(), now(0));
    assert_eq!(journal.after_crash(), CrashDecision::RollBack);
    journal.apply(UploadEvent::Reserve, now(1)).expect("reserve");
    assert_eq!(journal.after_crash(), CrashDecision::RollBack);
    journal
        .apply(
            UploadEvent::BeginPart {
                part_index: 0,
                cloud_object_name: object_name(),
                token: token(),
            },
            now(2),
        )
        .expect("begin");
    assert_eq!(journal.after_crash(), CrashDecision::RollBack);
    journal
        .apply(UploadEvent::PieceSent { part_index: 0, confirmed_offset: 6 }, now(3))
        .expect("piece");
    finish_part(&mut journal, 0, 4);
    journal
        .apply(
            UploadEvent::BeginPart {
                part_index: 1,
                cloud_object_name: object_name(),
                token: token(),
            },
            now(5),
        )
        .expect("begin");
    journal
        .apply(UploadEvent::PieceSent { part_index: 1, confirmed_offset: 4 }, now(6))
        .expect("piece");
    finish_part(&mut journal, 1, 7);
    assert_eq!(journal.after_crash(), CrashDecision::RollBack);
    journal.apply(UploadEvent::PartsVerified, now(8)).expect("verified");
    assert_eq!(journal.after_crash(), CrashDecision::RollBack);
    journal
        .apply(
            UploadEvent::VaultCommitStarted {
                record: "change-00000000000000000001-00000000".to_owned(),
            },
            now(9),
        )
        .expect("started");
    journal.apply(UploadEvent::VaultCommitted, now(9)).expect("committed");
    assert_eq!(journal.after_crash(), CrashDecision::RollForward);
    journal.apply(UploadEvent::Finish, now(10)).expect("finish");
    assert_eq!(journal.after_crash(), CrashDecision::Nothing);
}

#[test]
fn upload_resume_effect_matches_each_persisted_state() {
    let mut journal = UploadJournal::start(operation_id(), file_id(), &plan(), now(0));
    assert_eq!(journal.resume(), UploadEffect::Reserve);
    journal.apply(UploadEvent::Reserve, now(1)).expect("reserve");
    assert_eq!(journal.resume(), UploadEffect::UploadPart { part_index: 0 });
    journal
        .apply(
            UploadEvent::BeginPart {
                part_index: 0,
                cloud_object_name: object_name(),
                token: token(),
            },
            now(2),
        )
        .expect("begin");
    journal
        .apply(UploadEvent::PieceSent { part_index: 0, confirmed_offset: 6 }, now(3))
        .expect("piece");
    assert_eq!(journal.resume(), UploadEffect::UploadPart { part_index: 0 });
    finish_part(&mut journal, 0, 4);
    assert_eq!(journal.resume(), UploadEffect::UploadPart { part_index: 1 });
    journal
        .apply(
            UploadEvent::BeginPart {
                part_index: 1,
                cloud_object_name: object_name(),
                token: token(),
            },
            now(5),
        )
        .expect("begin");
    journal
        .apply(UploadEvent::PieceSent { part_index: 1, confirmed_offset: 4 }, now(6))
        .expect("piece");
    finish_part(&mut journal, 1, 7);
    assert_eq!(journal.resume(), UploadEffect::VerifyParts);
    journal.apply(UploadEvent::PartsVerified, now(8)).expect("verified");
    assert_eq!(journal.resume(), UploadEffect::CommitVault);
    journal
        .apply(
            UploadEvent::VaultCommitStarted {
                record: "change-00000000000000000001-00000000".to_owned(),
            },
            now(9),
        )
        .expect("started");
    journal.apply(UploadEvent::VaultCommitted, now(9)).expect("committed");
    assert_eq!(journal.resume(), UploadEffect::ReleaseReservations);
    journal.apply(UploadEvent::Finish, now(10)).expect("finish");
    assert_eq!(journal.resume(), UploadEffect::None);
}

#[test]
fn upload_rollback_is_reachable_only_before_commit() {
    let mut journal = UploadJournal::start(operation_id(), file_id(), &plan(), now(0));
    assert_eq!(
        journal.apply(UploadEvent::Rollback, now(1)).expect("rollback"),
        UploadEffect::DeleteParts
    );
    assert_eq!(journal.state, UploadState::RolledBack);
    assert_eq!(journal.after_crash(), CrashDecision::Nothing);

    let empty = PlacementPlan { stored_size: 0, parts: Vec::new() };
    let mut advanced = UploadJournal::start(operation_id(), file_id(), &empty, now(0));
    advanced.apply(UploadEvent::Reserve, now(1)).expect("reserve");
    advanced.apply(UploadEvent::PartsVerified, now(2)).expect("verified");
    advanced
        .apply(
            UploadEvent::VaultCommitStarted {
                record: "change-00000000000000000001-00000000".to_owned(),
            },
            now(3),
        )
        .expect("started");
    advanced.apply(UploadEvent::VaultCommitted, now(3)).expect("committed");
    assert!(advanced.apply(UploadEvent::Rollback, now(4)).is_err());
}

#[test]
fn zero_part_upload_reserves_and_verifies_directly() {
    let empty = PlacementPlan { stored_size: 0, parts: Vec::new() };
    let mut journal = UploadJournal::start(operation_id(), file_id(), &empty, now(0));
    journal.apply(UploadEvent::Reserve, now(1)).expect("reserve");
    assert_eq!(journal.state, UploadState::Reserved);
    assert_eq!(
        journal.apply(UploadEvent::PartsVerified, now(2)).expect("verified"),
        UploadEffect::CommitVault
    );
}

#[test]
fn download_flags_and_stops_on_mismatch() {
    let mut journal = DownloadJournal::start(operation_id(), file_id(), 2, now(0));
    assert_eq!(journal.resume(), DownloadEffect::CheckMetadata);
    assert_eq!(
        journal.apply(DownloadEvent::PartsChecked, now(1)).expect("checked"),
        DownloadEffect::Stream
    );
    assert_eq!(journal.state, unifs_storage::DownloadState::PartsChecked);
    assert_eq!(
        journal.apply(DownloadEvent::StreamStarted, now(2)).expect("stream"),
        DownloadEffect::Verify
    );
    assert_eq!(
        journal
            .apply(DownloadEvent::Mismatch { reason: FlagReason::MetadataMismatch }, now(3))
            .expect("mismatch"),
        DownloadEffect::Flag { reason: FlagReason::MetadataMismatch }
    );
    assert_eq!(journal.after_crash(), CrashDecision::Nothing);
    assert_eq!(journal.flagged, Some(FlagReason::MetadataMismatch));
    assert!(journal.apply(DownloadEvent::Finish, now(4)).is_err());
}

#[test]
fn download_verified_path_finishes() {
    let mut journal = DownloadJournal::start(operation_id(), file_id(), 2, now(0));
    journal.apply(DownloadEvent::PartsChecked, now(1)).expect("checked");
    journal.apply(DownloadEvent::StreamStarted, now(2)).expect("stream");
    journal.apply(DownloadEvent::Verified, now(3)).expect("verified");
    assert_eq!(journal.state, unifs_storage::DownloadState::Verified);
    assert_eq!(journal.after_crash(), CrashDecision::Nothing);
    journal.apply(DownloadEvent::Finish, now(4)).expect("finish");
    assert_eq!(journal.state, unifs_storage::DownloadState::Done);
}

#[test]
fn delete_marks_before_deleting_and_never_rolls_back_after_marking() {
    let parts = vec![DeletePartLocation {
        account_id: AccountId::parse_str("00000000-0000-0000-0000-000000000001").expect("account"),
        provider_object_id: provider_object_id(),
    }];
    let mut journal = DeleteJournal::start(operation_id(), file_id(), parts, now(0));
    assert_eq!(journal.after_crash(), CrashDecision::Nothing);
    assert_eq!(
        journal.apply(DeleteEvent::Marked, now(1)).expect("marked"),
        DeleteEffect::DeleteParts
    );
    assert_eq!(journal.after_crash(), CrashDecision::RollForward);
    assert_eq!(journal.resume(), DeleteEffect::DeleteParts);
    journal.apply(DeleteEvent::PartsDeleted, now(2)).expect("parts");
    assert_eq!(journal.after_crash(), CrashDecision::RollForward);
    assert_eq!(journal.resume(), DeleteEffect::CommitRemoval);
    journal.apply(DeleteEvent::NodeRemoved, now(3)).expect("removed");
    assert_eq!(journal.resume(), DeleteEffect::Finish);
    journal.apply(DeleteEvent::Finish, now(4)).expect("finish");
    assert_eq!(journal.after_crash(), CrashDecision::Nothing);
}

#[test]
fn delete_aborts_only_before_marking() {
    let mut journal = DeleteJournal::start(operation_id(), file_id(), Vec::new(), now(0));
    assert_eq!(journal.apply(DeleteEvent::Abort, now(1)).expect("abort"), DeleteEffect::None);
    assert_eq!(journal.state, unifs_storage::DeleteState::Planned);
    journal.apply(DeleteEvent::Marked, now(2)).expect("marked");
    assert!(journal.apply(DeleteEvent::Abort, now(3)).is_err());
}

#[test]
fn relocation_rolls_back_before_commit_and_forward_after() {
    let mut journal =
        RelocationJournal::start(operation_id(), RelocationKind::Migration, Vec::new(), now(0));
    assert_eq!(journal.after_crash(), CrashDecision::RollBack);
    assert_eq!(
        journal.apply(RelocationEvent::Reserve, now(1)).expect("reserve"),
        RelocationEffect::CopyParts
    );
    assert_eq!(journal.after_crash(), CrashDecision::RollBack);
    journal.apply(RelocationEvent::Copied, now(2)).expect("copied");
    journal.apply(RelocationEvent::Verified, now(3)).expect("verified");
    assert_eq!(journal.after_crash(), CrashDecision::RollBack);
    journal.apply(RelocationEvent::Committed, now(4)).expect("committed");
    assert_eq!(journal.after_crash(), CrashDecision::RollForward);
    assert_eq!(journal.resume(), RelocationEffect::DeleteOldParts);
    journal.apply(RelocationEvent::OldPartsDeleted, now(5)).expect("old");
    assert_eq!(journal.after_crash(), CrashDecision::RollForward);
    journal.apply(RelocationEvent::Finish, now(6)).expect("finish");
    assert_eq!(journal.after_crash(), CrashDecision::Nothing);
}

#[test]
fn relocation_rollback_is_rejected_after_commit() {
    let mut journal =
        RelocationJournal::start(operation_id(), RelocationKind::Consolidation, Vec::new(), now(0));
    journal.apply(RelocationEvent::Reserve, now(1)).expect("reserve");
    assert_eq!(
        journal.apply(RelocationEvent::Rollback, now(2)).expect("rollback"),
        RelocationEffect::Rollback
    );
    assert_eq!(journal.after_crash(), CrashDecision::Nothing);

    let mut committed =
        RelocationJournal::start(operation_id(), RelocationKind::Migration, Vec::new(), now(0));
    committed.apply(RelocationEvent::Reserve, now(1)).expect("reserve");
    committed.apply(RelocationEvent::Copied, now(2)).expect("copied");
    committed.apply(RelocationEvent::Verified, now(3)).expect("verified");
    committed.apply(RelocationEvent::Committed, now(4)).expect("committed");
    assert!(committed.apply(RelocationEvent::Rollback, now(5)).is_err());
}

#[test]
fn journal_records_report_kind_and_operation() {
    let upload = UploadJournal::start(operation_id(), file_id(), &plan(), now(0));
    let record = unifs_storage::JournalRecord::Upload(upload);
    assert_eq!(record.operation_id(), &operation_id());
    assert_eq!(record.kind(), unifs_storage::OperationKind::Upload);
    assert_eq!(record.after_crash(), CrashDecision::RollBack);

    let download = DownloadJournal::start(operation_id(), file_id(), 1, now(0));
    assert_eq!(
        unifs_storage::JournalRecord::Download(download).after_crash(),
        CrashDecision::Resume
    );

    let delete = DeleteJournal::start(operation_id(), file_id(), Vec::new(), now(0));
    assert_eq!(
        unifs_storage::JournalRecord::Delete(delete).kind(),
        unifs_storage::OperationKind::Delete
    );

    let migration =
        RelocationJournal::start(operation_id(), RelocationKind::Migration, Vec::new(), now(0));
    assert_eq!(
        unifs_storage::JournalRecord::Relocation(migration).kind(),
        unifs_storage::OperationKind::Migration
    );

    let consolidation =
        RelocationJournal::start(operation_id(), RelocationKind::Consolidation, Vec::new(), now(0));
    assert_eq!(
        unifs_storage::JournalRecord::Relocation(consolidation).kind(),
        unifs_storage::OperationKind::Consolidation
    );
}

#[test]
fn part_status_is_verified_after_finish() {
    let mut journal = UploadJournal::start(operation_id(), file_id(), &plan(), now(0));
    journal.apply(UploadEvent::Reserve, now(1)).expect("reserve");
    journal
        .apply(
            UploadEvent::BeginPart {
                part_index: 0,
                cloud_object_name: object_name(),
                token: token(),
            },
            now(2),
        )
        .expect("begin");
    journal
        .apply(UploadEvent::PieceSent { part_index: 0, confirmed_offset: 6 }, now(3))
        .expect("piece");
    finish_part(&mut journal, 0, 4);
    assert_eq!(journal.parts[0].status, PartStatus::Verified);
}
