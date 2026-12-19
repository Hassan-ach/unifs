use crypto::{
    compress_vault_object, decompress_vault_object, decrypt_container, encrypt_container,
    ContainerContentType, ContainerHeader, SecretKey,
};
use support::Rng;
use types::{BindingId, ChangeRecordHeader, KeyVersion, SnapshotPayload, VaultId};

use crate::error::Error;
use crate::names::{ChangeRecordName, SnapshotObjectName};
use crate::payload::{
    decode_change_record_payload, decode_snapshot_payload, encode_change_record_payload,
    encode_snapshot_payload,
};
use crate::thumbnail_budget::{
    budget_change_record, budget_snapshot, INLINE_THUMBNAIL_BUDGET_BYTES,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EncodeOptions {
    segment_size: u32,
    zstd_level: i32,
    inline_thumbnail_budget: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecodeLimits {
    max_plaintext_bytes: usize,
}

impl EncodeOptions {
    #[must_use]
    pub fn new(segment_size: u32, zstd_level: i32) -> Self {
        Self { segment_size, zstd_level, inline_thumbnail_budget: INLINE_THUMBNAIL_BUDGET_BYTES }
    }

    #[must_use]
    pub fn with_inline_thumbnail_budget(self, bytes: usize) -> Self {
        Self { inline_thumbnail_budget: bytes, ..self }
    }

    #[must_use]
    pub fn segment_size(&self) -> u32 {
        self.segment_size
    }

    #[must_use]
    pub fn zstd_level(&self) -> i32 {
        self.zstd_level
    }

    #[must_use]
    pub fn inline_thumbnail_budget(&self) -> usize {
        self.inline_thumbnail_budget
    }
}

impl DecodeLimits {
    #[must_use]
    pub fn new(max_plaintext_bytes: usize) -> Self {
        Self { max_plaintext_bytes }
    }

    #[must_use]
    pub fn max_plaintext_bytes(&self) -> usize {
        self.max_plaintext_bytes
    }
}

pub fn encode_snapshot(
    name: &SnapshotObjectName,
    snapshot: &SnapshotPayload,
    key: &SecretKey,
    options: &EncodeOptions,
    rng: &mut impl Rng,
) -> Result<Vec<u8>, Error> {
    if name.revision() != snapshot.revision {
        return Err(Error::encode_revision());
    }
    let mut snapshot = snapshot.clone();
    let budget = options.inline_thumbnail_budget();
    budget_snapshot(&mut snapshot, budget).warn("snapshot", budget);
    let logical = encode_snapshot_payload(&snapshot)?;
    let compressed = compress_vault_object(&logical, options.zstd_level)?;
    let header = ContainerHeader::new(
        ContainerContentType::Snapshot,
        snapshot.vault_key_version,
        options.segment_size,
        binding_id(snapshot.vault_id),
        snapshot.revision.0,
        rng,
    )?;
    Ok(encrypt_container(key, &header, &compressed)?)
}

pub fn decode_snapshot(
    name: &SnapshotObjectName,
    key: &SecretKey,
    expected_vault_id: VaultId,
    bytes: &[u8],
    limits: &DecodeLimits,
) -> Result<SnapshotPayload, Error> {
    if limits.max_plaintext_bytes == 0 {
        return Err(Error::decode_limit());
    }
    let header = ContainerHeader::decode(bytes)?;
    if header.content_type() != ContainerContentType::Snapshot {
        return Err(Error::content_type());
    }
    header.verify_binding(
        ContainerContentType::Snapshot,
        binding_id(expected_vault_id),
        name.revision().0,
    )?;
    let compressed = decrypt_container(key, bytes)?;
    let logical = decompress_vault_object(&compressed, limits.max_plaintext_bytes)?;
    let snapshot = decode_snapshot_payload(&logical)?;
    if snapshot.vault_id != expected_vault_id {
        return Err(Error::vault_id());
    }
    if snapshot.revision != name.revision() {
        return Err(Error::revision());
    }
    if snapshot.vault_key_version != header.key_version() {
        return Err(Error::key_version());
    }
    Ok(snapshot)
}

pub(crate) fn binding_id(vault_id: VaultId) -> BindingId {
    BindingId::from_bytes(vault_id.wire_bytes())
}

pub fn encode_change_record(
    name: &ChangeRecordName,
    record: &ChangeRecordHeader,
    key: &SecretKey,
    key_version: KeyVersion,
    options: &EncodeOptions,
    rng: &mut impl Rng,
) -> Result<Vec<u8>, Error> {
    if name.revision() != record.revision {
        return Err(Error::encode_revision());
    }
    let mut record = record.clone();
    let budget = options.inline_thumbnail_budget();
    budget_change_record(&mut record, budget).warn("change record", budget);
    let logical = encode_change_record_payload(&record)?;
    let compressed = compress_vault_object(&logical, options.zstd_level)?;
    let header = ContainerHeader::new(
        ContainerContentType::ChangeRecord,
        key_version,
        options.segment_size,
        binding_id(record.vault_id),
        record.revision.0,
        rng,
    )?;
    Ok(encrypt_container(key, &header, &compressed)?)
}

pub fn decode_change_record(
    name: &ChangeRecordName,
    key: &SecretKey,
    key_version: KeyVersion,
    expected_vault_id: VaultId,
    bytes: &[u8],
    limits: &DecodeLimits,
) -> Result<ChangeRecordHeader, Error> {
    if limits.max_plaintext_bytes == 0 {
        return Err(Error::decode_limit());
    }
    let header = ContainerHeader::decode(bytes)?;
    if header.content_type() != ContainerContentType::ChangeRecord {
        return Err(Error::content_type());
    }
    header.verify_binding(
        ContainerContentType::ChangeRecord,
        binding_id(expected_vault_id),
        name.revision().0,
    )?;
    if header.key_version() != key_version {
        return Err(Error::key_version());
    }
    let compressed = decrypt_container(key, bytes)?;
    let logical = decompress_vault_object(&compressed, limits.max_plaintext_bytes)?;
    let record = decode_change_record_payload(&logical)?;
    if record.vault_id != expected_vault_id {
        return Err(Error::vault_id());
    }
    if record.revision != name.revision() {
        return Err(Error::revision());
    }
    Ok(record)
}
