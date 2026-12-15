use serde::{Deserialize, Serialize};
use types::{
    AccountId, AppHash, CloudObjectName, FileId, PartIndex, PartStatus, ProviderHash,
    ProviderObjectId, ProviderTimestamp, Timestamp,
};

#[derive(Serialize, Deserialize)]
pub(super) enum WireJournal {
    Upload(WireUpload),
    Download(WireDownload),
    Delete(WireDelete),
    Relocation(WireRelocation),
}

#[derive(Serialize, Deserialize)]
pub(super) struct WireUpload {
    pub(super) operation_id: Vec<u8>,
    pub(super) file_id: FileId,
    pub(super) state: u8,
    pub(super) stored_size: u64,
    #[serde(default)]
    pub(super) vault_commit_record: Option<String>,
    pub(super) parts: Vec<WireUploadPart>,
    pub(super) created_at: Timestamp,
    pub(super) updated_at: Timestamp,
}

#[derive(Serialize, Deserialize)]
pub(super) struct WireUploadPart {
    pub(super) plan: WirePartPlan,
    pub(super) cloud_object_name: Option<CloudObjectName>,
    pub(super) token: Option<Vec<u8>>,
    pub(super) confirmed_offset: u64,
    pub(super) provider_object_id: Option<ProviderObjectId>,
    pub(super) provider_hash: Option<ProviderHash>,
    pub(super) app_hash: Option<AppHash>,
    pub(super) provider_modified_at: Option<ProviderTimestamp>,
    pub(super) status: PartStatus,
}

#[derive(Serialize, Deserialize)]
pub(super) struct WirePartPlan {
    pub(super) part_index: PartIndex,
    pub(super) byte_offset: u64,
    pub(super) byte_length: u64,
    pub(super) account_id: AccountId,
}

#[derive(Serialize, Deserialize)]
pub(super) struct WireDownload {
    pub(super) operation_id: Vec<u8>,
    pub(super) file_id: FileId,
    pub(super) state: u8,
    pub(super) total_parts: u32,
    pub(super) checked_parts: u32,
    pub(super) flagged: Option<u8>,
    pub(super) created_at: Timestamp,
    pub(super) updated_at: Timestamp,
}

#[derive(Serialize, Deserialize)]
pub(super) struct WireDelete {
    pub(super) operation_id: Vec<u8>,
    pub(super) file_id: FileId,
    pub(super) state: u8,
    pub(super) parts: Vec<WireDeletePart>,
    pub(super) created_at: Timestamp,
    pub(super) updated_at: Timestamp,
}

#[derive(Serialize, Deserialize)]
pub(super) struct WireDeletePart {
    pub(super) account_id: AccountId,
    pub(super) provider_object_id: ProviderObjectId,
}

#[derive(Serialize, Deserialize)]
pub(super) struct WireRelocation {
    pub(super) operation_id: Vec<u8>,
    pub(super) kind: u8,
    pub(super) state: u8,
    pub(super) segments: Vec<WireSegment>,
    pub(super) created_at: Timestamp,
    pub(super) updated_at: Timestamp,
}

#[derive(Serialize, Deserialize)]
pub(super) struct WireSegment {
    pub(super) file_id: FileId,
    pub(super) source_part_index: PartIndex,
    pub(super) source_byte_offset: u64,
    pub(super) account_id: AccountId,
    pub(super) byte_offset: u64,
    pub(super) byte_length: u64,
}
