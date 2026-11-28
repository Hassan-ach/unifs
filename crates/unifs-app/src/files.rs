use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use unifs_media::{probe_media, render_thumbnail, ThumbnailPolicy};
use unifs_protocol::{CommandResult, OperationKind, Progress, ProgressUnit, RequestEventSender};
use unifs_provider_api::{CancelFlag, MimeType, StorageProvider};
use unifs_storage::{
    delete_objects, Blake3HasherFactory, ContainerTransform, DeletePartLocation, DeletePorts,
    DeleteRequest, DownloadPorts, DownloadRequest, ObjectProfile, Providers, UploadPorts,
};
use unifs_support::RetryPolicy;
use unifs_types::{
    AccountId, EncryptionMode, KeyVersion, NodeId, NodeKind, NodeRecordPatch, NodeStatus,
    PartRecord, VaultOp,
};
use unifs_vfs::{MoveRequest, NewFile, NewFolder, RenameRequest, Tree};

use crate::commit::{commit_ops, now};
use crate::error::AppError;
use crate::ids::new_uuid;
use crate::progress::{BusFlags, BusProgress};
use crate::queries;
use crate::state::CoreState;
use crate::storage_adapters::{
    account_spaces, committed_part, CancelRetry, CapturedCommit, DbStoragePorts,
};

const DOWNLOAD_CHUNK_MAX: u64 = 16_777_216;
const OCTET_STREAM: &str = "application/octet-stream";

type AccountProvider = (AccountId, Arc<dyn StorageProvider>);

fn providers(state: &CoreState) -> Result<Vec<AccountProvider>, AppError> {
    let mut providers = Vec::new();
    for (account_id, runtime) in &state.accounts {
        if runtime.record.status != unifs_types::AccountStatus::Active {
            continue;
        }
        if let Some(provider) = &runtime.provider {
            providers.push((*account_id, Arc::clone(provider)));
        }
    }
    Ok(providers)
}

fn tree(state: &CoreState) -> Result<Tree, AppError> {
    let records = state.db.nodes()?.into_iter().map(|row| row.record).collect();
    Ok(Tree::build(records)?)
}

fn encryption_default(state: &CoreState) -> Result<EncryptionMode, AppError> {
    state
        .db
        .storage_config()?
        .map(|config| config.encryption_default)
        .or_else(|| {
            state.session.as_ref().map(|session| session.state.storage_config().encryption_default)
        })
        .ok_or(AppError::VaultLocked)
}

fn video_thumbnail(
    decoder: &dyn crate::ports::VideoFrameDecoder,
    bytes: &[u8],
    policy: &ThumbnailPolicy,
) -> Option<Vec<u8>> {
    let frame = decoder.decode_frame(bytes).ok().flatten()?;
    let frame = unifs_media::RgbFrame::new(frame.width, frame.height, &frame.pixels).ok()?;
    unifs_media::render_frame_thumbnail(frame, policy)
        .ok()
        .map(|thumbnail| thumbnail.bytes().to_vec())
}

fn mime_of(bytes: &[u8]) -> Result<MimeType, AppError> {
    let text = unifs_media::detect_mime(bytes).unwrap_or(OCTET_STREAM);
    MimeType::from_bytes(text.as_bytes())
        .or_else(|_| MimeType::from_bytes(OCTET_STREAM.as_bytes()))
        .map_err(AppError::Provider)
}

struct LocalSource {
    prefix: Vec<u8>,
    position: usize,
    handle: Box<dyn crate::ports::ReadHandle>,
    failure: Option<AppError>,
}

impl LocalSource {
    fn new(prefix: Vec<u8>, handle: Box<dyn crate::ports::ReadHandle>) -> Self {
        Self { prefix, position: 0, handle, failure: None }
    }

    fn take_failure(&mut self) -> Option<AppError> {
        self.failure.take()
    }
}

impl unifs_storage::PlaintextSource for LocalSource {
    fn read(&mut self, out: &mut [u8]) -> Result<usize, unifs_storage::Error> {
        if self.position < self.prefix.len() {
            let remaining =
                self.prefix.get(self.position..).ok_or(unifs_storage::Error::InvalidLayout)?;
            let length = remaining.len().min(out.len());
            let destination = out.get_mut(..length).ok_or(unifs_storage::Error::InvalidLayout)?;
            let source = remaining.get(..length).ok_or(unifs_storage::Error::InvalidLayout)?;
            destination.copy_from_slice(source);
            self.position += length;
            return Ok(length);
        }
        match self.handle.read(out) {
            Ok(read) => Ok(read),
            Err(error) => {
                self.failure = Some(error);
                Err(unifs_storage::Error::SourceFailed)
            }
        }
    }
}

struct LocalSink {
    handle: Box<dyn crate::ports::WriteHandle>,
    failure: Option<AppError>,
}

impl LocalSink {
    fn new(handle: Box<dyn crate::ports::WriteHandle>) -> Self {
        Self { handle, failure: None }
    }

    fn take_failure(&mut self) -> Option<AppError> {
        self.failure.take()
    }

    fn finish(self) -> Result<(), AppError> {
        self.handle.finish()
    }
}

impl unifs_storage::PlaintextSink for LocalSink {
    fn write(&mut self, bytes: &[u8]) -> Result<(), unifs_storage::Error> {
        match self.handle.write_all(bytes) {
            Ok(()) => Ok(()),
            Err(error) => {
                self.failure = Some(error);
                Err(unifs_storage::Error::SinkFailed)
            }
        }
    }
}

fn download_temp_path(destination: &std::path::Path) -> std::path::PathBuf {
    let name = destination.file_name().and_then(|name| name.to_str()).unwrap_or("download");
    destination.with_file_name(format!("{name}.unifs-part"))
}

pub(crate) async fn create_folder(
    state: &mut CoreState,
    parent_id: NodeId,
    name: String,
) -> Result<CommandResult, AppError> {
    state.session_state()?;
    let created_at = now(state)?;
    let node_id = NodeId::from_uuid(new_uuid(&mut state.rng)?);
    let mode = encryption_default(state)?;
    let current = tree(state)?;
    let created = current.create_folder(NewFolder {
        node_id,
        parent_id,
        name,
        created_at,
        modified_at: created_at,
        encryption_mode: mode,
        key_version: KeyVersion(1),
    })?;
    if !created.ops.is_empty() {
        commit_ops(state, created.ops).await?;
        crate::commit::after_commit(state).await;
    }
    let row = state.db.node(created.node_id)?.ok_or(AppError::NodeNotFound)?;
    Ok(CommandResult::FolderCreated { folder: queries::summary(state, &row)? })
}

pub(crate) async fn rename(
    state: &mut CoreState,
    node_id: NodeId,
    new_name: String,
) -> Result<CommandResult, AppError> {
    state.session_state()?;
    let current = tree(state)?;
    let renamed = current.rename(RenameRequest {
        node_id,
        new_name: new_name.clone(),
        modified_at: now(state)?,
    })?;
    if !renamed.ops.is_empty() {
        commit_ops(state, renamed.ops).await?;
        crate::commit::after_commit(state).await;
    }
    Ok(CommandResult::Renamed { node_id, name: renamed.new_name })
}

pub(crate) async fn move_node(
    state: &mut CoreState,
    node_id: NodeId,
    new_parent_id: NodeId,
) -> Result<CommandResult, AppError> {
    state.session_state()?;
    let current = tree(state)?;
    let moved =
        current.move_node(MoveRequest { node_id, new_parent_id, modified_at: now(state)? })?;
    if !moved.ops.is_empty() {
        commit_ops(state, moved.ops).await?;
        crate::commit::after_commit(state).await;
    }
    Ok(CommandResult::Moved { node_id, parent_id: new_parent_id })
}

pub(crate) async fn delete(
    state: &mut CoreState,
    node_id: NodeId,
) -> Result<CommandResult, AppError> {
    state.session_state()?;
    let current = tree(state)?;
    let subtree = current.delete_subtree(node_id)?;
    let mut mark = Vec::new();
    for id in &subtree.deleted {
        if let Some(row) = state.db.node(*id)? {
            if row.record.kind == NodeKind::File && row.record.status != NodeStatus::Deleting {
                mark.push(VaultOp::NodeUpdated {
                    node_id: *id,
                    patch: NodeRecordPatch {
                        status: Some(NodeStatus::Deleting),
                        ..NodeRecordPatch::default()
                    },
                });
            }
        }
    }
    if !mark.is_empty() {
        commit_ops(state, mark).await?;
        crate::commit::after_commit(state).await;
    }
    let provider_list = providers(state)?;
    let provider_refs: Vec<(AccountId, &dyn StorageProvider)> =
        provider_list.iter().map(|(id, provider)| (*id, provider.as_ref())).collect();
    let provider_port = Providers::new(provider_refs);
    let mut finished_journals = Vec::new();
    for id in &subtree.deleted {
        let Some(row) = state.db.node(*id)? else {
            continue;
        };
        if row.record.kind != NodeKind::File {
            continue;
        }
        let parts = state.db.parts(*id)?;
        if parts.is_empty() {
            continue;
        }
        let locations = parts
            .iter()
            .map(|part| DeletePartLocation {
                account_id: part.account_id,
                provider_object_id: part.provider_object_id.clone(),
            })
            .collect();
        let commit = CapturedCommit::default();
        let progress = unifs_storage::NoProgress;
        let retry = CancelRetry { cancel: CancelFlag::new() };
        let request = DeleteRequest {
            operation_id: crate::ids::operation_id(
                unifs_types::RequestId::from_uuid(id.as_uuid()),
                *id,
                3,
            ),
            file_id: *id,
            parts: locations,
            retry_policy: RetryPolicy::from(&state.config),
        };
        let delete_result = {
            let db_holder = Mutex::new(&mut state.db);
            let storage = DbStoragePorts::new(&db_holder, Arc::clone(&state.clock));
            let ports = DeletePorts {
                journal: &storage,
                clock: state.clock.as_ref(),
                rng: &mut state.rng,
                commit: &commit,
                progress: &progress,
                retry: &retry,
            };
            delete_objects(request, ports, &provider_port).await
        };
        let outcome = delete_result?;
        finished_journals.push(outcome.journal);
    }
    let remove: Vec<VaultOp> =
        subtree.deleted.iter().map(|id| VaultOp::NodeDeleted { node_id: *id }).collect();
    commit_ops(state, remove).await?;
    crate::commit::after_commit(state).await;
    for mut journal in finished_journals {
        let db_holder = Mutex::new(&mut state.db);
        let storage = DbStoragePorts::new(&db_holder, Arc::clone(&state.clock));
        let at = state.clock.now()?;
        unifs_storage::finish_delete(&mut journal, &storage, at)?;
    }
    Ok(CommandResult::Deleted { node_id })
}

pub(crate) async fn upload_files(
    state: &mut CoreState,
    request_id: unifs_types::RequestId,
    parent_id: NodeId,
    paths: Vec<std::path::PathBuf>,
    encryption_override: Option<EncryptionMode>,
    events: &RequestEventSender,
    cancel: &CancelFlag,
) -> Result<CommandResult, AppError> {
    state.session_state()?;
    let parent = state.db.node(parent_id)?.ok_or(AppError::NodeNotFound)?;
    if parent.record.kind != NodeKind::Folder {
        return Err(AppError::Vfs(unifs_vfs::Error::ParentNotFolder));
    }
    let default_mode = match encryption_override {
        Some(mode) => mode,
        None => encryption_default(state)?,
    };
    let keys = state.load_keys()?;
    let file_root =
        keys.file_keys().first().ok_or(AppError::Crypto(unifs_crypto::Error::KeyVersion))?;
    let video_decoder = state.video_decoder.clone();
    let file_key_version = file_root.version();
    let provider_list = providers(state)?;
    let provider_refs: Vec<(AccountId, &dyn StorageProvider)> =
        provider_list.iter().map(|(id, provider)| (*id, provider.as_ref())).collect();
    let provider_port = Providers::new(provider_refs);
    let hasher = Blake3HasherFactory;
    let crypto = ContainerTransform;
    let total = u32::try_from(paths.len()).unwrap_or(u32::MAX);
    let mut uploaded = Vec::new();
    for (index, path) in paths.iter().enumerate() {
        if cancel.is_cancelled() {
            return Err(AppError::OperationCancelled);
        }
        let progress = Progress {
            completed: u64::from(u32::try_from(index).unwrap_or(0)),
            total: Some(u64::from(total)),
            unit: ProgressUnit::Items,
        };
        state.operations.update_progress(request_id, progress);
        let _ = events.send(unifs_protocol::RequestEvent::Progress(progress));
        let name =
            path.file_name().and_then(|name| name.to_str()).ok_or(AppError::FileRead)?.to_owned();
        unifs_vfs::validate_node_name(&name)?;
        let mode = encryption_override.unwrap_or(default_mode);
        let size = state.files.size(path)?;
        let prefix_limit =
            usize::try_from(state.config.transport_piece_size()).unwrap_or(usize::MAX);
        let (prefix, handle) = {
            let mut handle = state.files.open_read(path)?;
            let mut buffer = vec![0u8; prefix_limit];
            let mut filled = 0usize;
            while filled < buffer.len() {
                let read = handle.read(buffer.get_mut(filled..).ok_or(AppError::FileRead)?)?;
                if read == 0 {
                    break;
                }
                filled += read;
            }
            buffer.truncate(filled);
            (buffer, handle)
        };
        let mime = mime_of(&prefix)?;
        let mut media = None;
        let mut thumbnail = None;
        if let Ok(probe) = probe_media(&prefix) {
            media = Some(probe.metadata().clone());
            if let Ok(policy) = ThumbnailPolicy::from_config(state.config.thumbnail_max_edge()) {
                match probe.kind() {
                    unifs_media::MediaKind::Image => {
                        if let Ok(rendered) = render_thumbnail(&prefix, &policy) {
                            thumbnail = Some(rendered.bytes().to_vec());
                        }
                    }
                    unifs_media::MediaKind::Video => {
                        if let Some(decoder) = video_decoder.as_ref() {
                            thumbnail = video_thumbnail(decoder.as_ref(), &prefix, &policy);
                        }
                    }
                }
            }
        }
        let node_id = NodeId::from_uuid(new_uuid(&mut state.rng)?);
        let created_at = now(state)?;
        let current = tree(state)?;
        let created = current.create_file(NewFile {
            node_id,
            parent_id,
            name,
            created_at,
            modified_at: created_at,
            mime_type: unifs_media::detect_mime(&prefix).unwrap_or(OCTET_STREAM).to_owned(),
            size_bytes: Some(size),
            stored_size_bytes: None,
            encryption_mode: mode,
            key_version: file_key_version,
            provider_hash: None,
            app_hash: None,
            status: NodeStatus::Pending,
            media_metadata: media.clone(),
        })?;
        commit_ops(state, created.ops).await?;
        crate::commit::after_commit(state).await;
        let derived = if mode == EncryptionMode::Encrypted {
            Some(unifs_crypto::derive_file_key(file_root.key(), &node_id, file_key_version)?)
        } else {
            None
        };
        let profile = ObjectProfile {
            file_id: node_id,
            key_version: file_key_version,
            encryption_mode: mode,
            segment_size: state.config.container_segment_size(),
            plaintext_size: size,
        };
        let commit = CapturedCommit::default();
        let bus_progress = BusProgress::new(
            request_id,
            OperationKind::UploadFiles,
            events.clone(),
            Arc::clone(&state.operations),
            state.global.clone(),
            Arc::clone(&state.clock),
            state.config.bus_progress_max_rate(),
        )?;
        let retry = CancelRetry { cancel: cancel.clone() };
        let spaces = account_spaces(state, &provider_list).await?;
        let operation = crate::ids::operation_id(request_id, node_id, 1);
        let request = unifs_storage::StreamingUploadRequest {
            operation_id: operation,
            file_id: node_id,
            profile,
            key: derived.as_ref(),
            mime: &mime,
            accounts: spaces,
            piece_size: state.config.transport_piece_size(),
            retry_policy: RetryPolicy::from(&state.config),
        };
        let mut source = LocalSource::new(prefix, handle);
        let upload_result = {
            let db_holder = Mutex::new(&mut state.db);
            let storage = DbStoragePorts::new(&db_holder, Arc::clone(&state.clock));
            let ports = UploadPorts {
                journal: &storage,
                reservations: &storage,
                clock: state.clock.as_ref(),
                rng: &mut state.rng,
                hasher: &hasher,
                crypto: &crypto,
                commit: &commit,
                progress: &bus_progress,
                retry: &retry,
            };
            unifs_storage::upload_stream(request, &mut source, ports, &provider_port).await
        };
        let outcome = match upload_result {
            Ok(outcome) => outcome,
            Err(error) => {
                let mapped = match error {
                    unifs_storage::Error::SourceFailed => {
                        source.take_failure().unwrap_or(AppError::FileRead)
                    }
                    other => AppError::Storage(other),
                };
                if let Err(cleanup) =
                    commit_ops(state, vec![VaultOp::NodeDeleted { node_id }]).await
                {
                    tracing::warn!(node_id = %node_id, code = %cleanup.code(), "rollback cleanup failed");
                }
                return Err(mapped);
            }
        };
        let parts: Vec<PartRecord> =
            outcome.parts.iter().map(|part| committed_part(node_id, part)).collect();
        let mut ops = Vec::new();
        if !parts.is_empty() {
            ops.push(VaultOp::PartsSet { file_id: node_id, parts: parts.clone() });
        }
        let mut patch = NodeRecordPatch {
            stored_size_bytes: Some(Some(outcome.stored_size)),
            app_hash: Some(Some(outcome.app_hash.clone())),
            status: Some(NodeStatus::Complete),
            modified_at: Some(now(state)?),
            ..NodeRecordPatch::default()
        };
        if let (1, Some(first)) = (parts.len(), parts.first()) {
            patch.provider_hash = Some(first.provider_hash.clone());
        }
        if let Some(media) = media {
            patch.media_metadata = Some(Some(media));
        }
        ops.push(VaultOp::NodeUpdated { node_id, patch });
        if let Some(thumbnail) = thumbnail {
            ops.push(VaultOp::ThumbnailSet { node_id, inline_thumbnail: Some(thumbnail) });
        }
        let commit = crate::commit::commit_ops_for_upload(state, ops, operation).await;
        if let Err(error) = commit {
            match crate::recovery::resolve_upload_commit(state, operation).await? {
                crate::recovery::UploadCommitOutcome::Committed => {}
                crate::recovery::UploadCommitOutcome::Absent => {
                    let referenced: Vec<_> = state
                        .db
                        .projection()?
                        .parts
                        .into_iter()
                        .map(|part| part.provider_object_id)
                        .collect();
                    for part in &outcome.parts {
                        if referenced.contains(&part.provider_object_id) {
                            continue;
                        }
                        match state.provider(part.account_id) {
                            Ok(provider) => {
                                if let Err(cleanup) =
                                    provider.delete_object(&part.provider_object_id).await
                                {
                                    tracing::warn!(
                                        code = cleanup.code(),
                                        account_id = %part.account_id,
                                        "orphan part cleanup failed after an absent commit"
                                    );
                                }
                            }
                            Err(_) => tracing::warn!(
                                account_id = %part.account_id,
                                "orphan part cleanup skipped because the account is unavailable"
                            ),
                        }
                    }
                    let mut journal = crate::recovery::load_upload_journal(state, operation)?
                        .unwrap_or_else(|| outcome.journal.clone());
                    {
                        let db_holder = Mutex::new(&mut state.db);
                        let storage = DbStoragePorts::new(&db_holder, Arc::clone(&state.clock));
                        let at = state.clock.now()?;
                        if let Err(cleanup) =
                            unifs_storage::abort_upload(&mut journal, &storage, &storage, at)
                        {
                            tracing::warn!(
                                code = cleanup.code(),
                                "upload journal abort failed after an absent commit"
                            );
                        }
                    }
                    return Err(error);
                }
            }
        }
        {
            let mut journal = crate::recovery::load_upload_journal(state, operation)?
                .unwrap_or_else(|| outcome.journal.clone());
            let db_holder = Mutex::new(&mut state.db);
            let storage = DbStoragePorts::new(&db_holder, Arc::clone(&state.clock));
            let at = state.clock.now()?;
            unifs_storage::finish_upload(&mut journal, &storage, &storage, at)?;
        }
        crate::commit::after_commit(state).await;
        let row = state.db.node(node_id)?.ok_or(AppError::NodeNotFound)?;
        uploaded.push(queries::summary(state, &row)?);
    }
    let done = Progress {
        completed: u64::from(total),
        total: Some(u64::from(total)),
        unit: ProgressUnit::Items,
    };
    state.operations.update_progress(request_id, done);
    Ok(CommandResult::UploadCompleted { files: uploaded })
}

pub(crate) async fn download_file(
    state: &mut CoreState,
    request_id: unifs_types::RequestId,
    file_id: NodeId,
    destination: std::path::PathBuf,
    events: &RequestEventSender,
    cancel: &CancelFlag,
) -> Result<CommandResult, AppError> {
    state.session_state()?;
    let row = state.db.node(file_id)?.ok_or(AppError::FileNotFound)?;
    if row.record.kind != NodeKind::File {
        return Err(AppError::NodeNotFile);
    }
    if matches!(row.record.status, NodeStatus::Pending | NodeStatus::Deleting) {
        return Err(AppError::FileNotFound);
    }
    let parts = state.db.parts(file_id)?;
    let keys = state.load_keys()?;
    let root = keys.file_keys().first().ok_or(AppError::Crypto(unifs_crypto::Error::KeyVersion))?;
    let derived = if row.record.encryption_mode == EncryptionMode::Encrypted {
        Some(unifs_crypto::derive_file_key(root.key(), &file_id, row.record.key_version)?)
    } else {
        None
    };
    let profile = ObjectProfile {
        file_id,
        key_version: row.record.key_version,
        encryption_mode: row.record.encryption_mode,
        segment_size: state.config.container_segment_size(),
        plaintext_size: row.record.size_bytes.unwrap_or(0),
    };
    let provider_list = providers(state)?;
    let provider_refs: Vec<(AccountId, &dyn StorageProvider)> =
        provider_list.iter().map(|(id, provider)| (*id, provider.as_ref())).collect();
    let provider_port = Providers::new(provider_refs);
    let hasher = Blake3HasherFactory;
    let crypto = ContainerTransform;
    let flags = Arc::new(Mutex::new(BTreeMap::new()));
    let flag_sink = BusFlags { flags: Arc::clone(&flags), global: state.global.clone() };
    let bus_progress = BusProgress::new(
        request_id,
        OperationKind::DownloadFile,
        events.clone(),
        Arc::clone(&state.operations),
        state.global.clone(),
        Arc::clone(&state.clock),
        state.config.bus_progress_max_rate(),
    )?;
    let retry = CancelRetry { cancel: cancel.clone() };
    let chunk_size = u64::from(state.config.transport_piece_size()).min(DOWNLOAD_CHUNK_MAX);
    let operation = crate::ids::operation_id(request_id, file_id, 2);
    let request = DownloadRequest {
        operation_id: operation,
        file_id,
        profile,
        key: derived.as_ref(),
        parts: &parts,
        range: None,
        chunk_size,
        retry_policy: RetryPolicy::from(&state.config),
    };
    let temp = download_temp_path(&destination);
    let mut sink = LocalSink::new(state.files.open_write(&temp)?);
    let download_result = {
        let db_holder = Mutex::new(&mut state.db);
        let storage = DbStoragePorts::new(&db_holder, Arc::clone(&state.clock));
        let ports = DownloadPorts {
            journal: &storage,
            clock: state.clock.as_ref(),
            rng: &mut state.rng,
            hasher: &hasher,
            crypto: &crypto,
            progress: &bus_progress,
            flags: &flag_sink,
            retry: &retry,
        };
        unifs_storage::download_to(request, &mut sink, ports, &provider_port).await
    };
    let summary = match download_result {
        Ok(summary) => summary,
        Err(error) => {
            let mapped = match error {
                unifs_storage::Error::SinkFailed => {
                    sink.take_failure().unwrap_or(AppError::FileWrite)
                }
                other => AppError::Storage(other),
            };
            drop(sink);
            let _ = state.files.remove(&temp);
            return Err(mapped);
        }
    };
    if let Ok(entries) = flags.lock() {
        for (node_id, reason) in entries.iter() {
            state.flag_reasons.insert(*node_id, *reason);
        }
    }
    if let Some(reason) = summary.flagged {
        let _ = reason;
        drop(sink);
        let _ = state.files.remove(&temp);
        let patch =
            NodeRecordPatch { status: Some(NodeStatus::Flagged), ..NodeRecordPatch::default() };
        commit_ops(state, vec![VaultOp::NodeUpdated { node_id: file_id, patch }]).await?;
        crate::commit::after_commit(state).await;
        return Err(AppError::FileFlagged);
    }
    if let Err(error) = sink.finish() {
        let _ = state.files.remove(&temp);
        return Err(error);
    }
    if let Err(error) = state.files.rename(&temp, &destination) {
        let _ = state.files.remove(&temp);
        return Err(error);
    }
    Ok(CommandResult::DownloadCompleted { file_id, bytes_written: summary.plaintext_len })
}

pub(crate) async fn set_encryption_default(
    state: &mut CoreState,
    mode: EncryptionMode,
) -> Result<CommandResult, AppError> {
    state.session_state()?;
    let patch = unifs_types::StorageConfigPatch {
        encryption_default: Some(mode),
        ..unifs_types::StorageConfigPatch::default()
    };
    commit_ops(state, vec![VaultOp::ConfigChanged { patch }]).await?;
    crate::commit::after_commit(state).await;
    Ok(CommandResult::EncryptionDefaultSet { mode })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeDecoder;

    impl crate::ports::VideoFrameDecoder for FakeDecoder {
        fn decode_frame(
            &self,
            _bytes: &[u8],
        ) -> Result<Option<crate::ports::DecodedVideoFrame>, AppError> {
            Ok(Some(crate::ports::DecodedVideoFrame {
                width: 2,
                height: 2,
                pixels: vec![0, 0, 0, 255, 255, 255, 127, 127, 127, 255, 0, 0],
            }))
        }
    }

    #[test]
    fn a_video_frame_decoder_produces_a_thumbnail() {
        let policy = ThumbnailPolicy::from_config(160).unwrap();
        let thumbnail = video_thumbnail(&FakeDecoder, b"video", &policy);
        assert!(thumbnail.is_some_and(|bytes| !bytes.is_empty()));
    }
}
