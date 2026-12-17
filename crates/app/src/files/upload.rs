use std::sync::Arc;

use media::{probe_media, render_thumbnail, ThumbnailPolicy};
use protocol::{CommandResult, OperationKind, Progress, ProgressUnit, RequestEventSender};
use provider_api::{CancelFlag, MimeType, StorageProvider};
use storage::{Blake3HasherFactory, ContainerTransform, ObjectProfile, Providers, UploadPorts};
use support::RetryPolicy;
use types::{
    AccountId, EncryptionMode, NodeId, NodeKind, NodeRecordPatch, NodeStatus, PartRecord, VaultOp,
};
use vfs::NewFile;

use crate::commit::{commit_ops, now};
use crate::error::AppError;
use crate::ids::new_uuid;
use crate::progress::BusProgress;
use crate::queries;
use crate::state::{AppState, CoreState, TransferContext};
use crate::storage_adapters::{
    account_spaces, committed_part, CancelRetry, CapturedCommit, DbStoragePorts,
};

const OCTET_STREAM: &str = "application/octet-stream";

use super::local_io::LocalSource;
use super::{encryption_default, mime_of, providers, tree, video_thumbnail};

struct PreparedUpload {
    node_id: NodeId,
    operation: storage::OperationId,
    profile: ObjectProfile,
    derived: Option<crypto::SecretKey>,
    mime: MimeType,
    media: Option<types::MediaMetadata>,
    thumbnail: Option<Vec<u8>>,
    providers: Vec<(AccountId, Arc<dyn StorageProvider>)>,
    source: LocalSource,
    progress: BusProgress,
    retry: CancelRetry,
    commit: CapturedCommit,
    context: TransferContext,
}

struct UploadJob {
    request_id: types::RequestId,
    parent_id: NodeId,
    path: std::path::PathBuf,
    encryption_override: Option<EncryptionMode>,
    events: RequestEventSender,
    cancel: CancelFlag,
    context: TransferContext,
}

async fn prepare_upload(state: &mut CoreState, job: UploadJob) -> Result<PreparedUpload, AppError> {
    let UploadJob { request_id, parent_id, path, encryption_override, events, cancel, context } =
        job;
    state.session_state()?;
    let parent = state.db.node(parent_id)?.ok_or(AppError::NodeNotFound)?;
    if parent.record.kind != NodeKind::Folder {
        return Err(AppError::Vfs(vfs::Error::ParentNotFolder));
    }
    let default_mode = match encryption_override {
        Some(mode) => mode,
        None => encryption_default(state)?,
    };
    let keys = state.load_keys()?;
    let file_root = keys.file_keys().first().ok_or(AppError::Crypto(crypto::Error::KeyVersion))?;
    let file_key_version = file_root.version();
    let video_decoder = state.video_decoder.clone();
    let provider_list = providers(state)?;
    let name =
        path.file_name().and_then(|name| name.to_str()).ok_or(AppError::FileRead)?.to_owned();
    vfs::validate_node_name(&name)?;
    let mode = encryption_override.unwrap_or(default_mode);
    let size = state.files.size(&path)?;
    let prefix_limit = usize::try_from(state.config.transport_piece_size()).unwrap_or(usize::MAX);
    let (prefix, handle) = {
        let mut handle = state.files.open_read(&path)?;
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
                media::MediaKind::Image => {
                    if let Ok(rendered) = render_thumbnail(&prefix, &policy) {
                        thumbnail = Some(rendered.bytes().to_vec());
                    }
                }
                media::MediaKind::Video => {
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
        mime_type: media::detect_mime(&prefix).unwrap_or(OCTET_STREAM).to_owned(),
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
        Some(crypto::derive_file_key(file_root.key(), &node_id, file_key_version)?)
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
    let progress = BusProgress::new(
        request_id,
        OperationKind::UploadFiles,
        events.clone(),
        Arc::clone(&state.operations),
        state.global.clone(),
        Arc::clone(&state.clock),
        state.config.bus_progress_max_rate(),
    )?;
    let operation = crate::ids::operation_id(request_id, node_id, 1);
    Ok(PreparedUpload {
        node_id,
        operation,
        profile,
        derived,
        mime,
        media,
        thumbnail,
        providers: provider_list,
        source: LocalSource::new(prefix, handle),
        progress,
        retry: CancelRetry { cancel: cancel.clone() },
        commit: CapturedCommit::default(),
        context,
    })
}

async fn run_upload(
    prepared: &mut PreparedUpload,
    accounts: Vec<storage::AccountSpace>,
) -> Result<storage::UploadOutcome, storage::Error> {
    let provider_refs: Vec<(AccountId, &dyn StorageProvider)> =
        prepared.providers.iter().map(|(id, provider)| (*id, provider.as_ref())).collect();
    let provider_port = Providers::new(provider_refs);
    let hasher = Blake3HasherFactory;
    let crypto = ContainerTransform;
    let mut rng = prepared.context.rng.clone();
    let request = storage::StreamingUploadRequest {
        operation_id: prepared.operation,
        file_id: prepared.node_id,
        profile: prepared.profile.clone(),
        key: prepared.derived.as_ref(),
        mime: &prepared.mime,
        accounts,
        piece_size: prepared.context.shared.config.transport_piece_size(),
        retry_policy: RetryPolicy::from(&prepared.context.shared.config),
    };
    let storage = DbStoragePorts::new(
        prepared.context.db.clone(),
        Arc::clone(&prepared.context.shared.clock),
    );
    let ports = UploadPorts {
        journal: &storage,
        reservations: &storage,
        clock: prepared.context.shared.clock.as_ref(),
        rng: &mut rng,
        hasher: &hasher,
        crypto: &crypto,
        commit: &prepared.commit,
        progress: &prepared.progress,
        retry: &prepared.retry,
    };
    storage::upload_stream(request, &mut prepared.source, ports, &provider_port).await
}

async fn finish_upload(
    state: &mut CoreState,
    mut prepared: PreparedUpload,
    outcome: Result<storage::UploadOutcome, storage::Error>,
) -> Result<NodeId, AppError> {
    let node_id = prepared.node_id;
    let outcome = match outcome {
        Ok(outcome) => outcome,
        Err(error) => {
            let mapped = match error {
                storage::Error::SourceFailed => {
                    prepared.source.take_failure().unwrap_or(AppError::FileRead)
                }
                other => AppError::Storage(other),
            };
            if let Err(cleanup) = commit_ops(state, vec![VaultOp::NodeDeleted { node_id }]).await {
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
    if let Some(media) = prepared.media.take() {
        patch.media_metadata = Some(Some(media));
    }
    ops.push(VaultOp::NodeUpdated { node_id, patch });
    if let Some(thumbnail) = prepared.thumbnail.take() {
        ops.push(VaultOp::ThumbnailSet { node_id, inline_thumbnail: Some(thumbnail) });
    }
    let operation = prepared.operation;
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
                    let storage = DbStoragePorts::new(state.db.clone(), Arc::clone(&state.clock));
                    let at = state.clock.now()?;
                    if let Err(cleanup) =
                        storage::abort_upload(&mut journal, &storage, &storage, at)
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
        let storage = DbStoragePorts::new(state.db.clone(), Arc::clone(&state.clock));
        let at = state.clock.now()?;
        storage::finish_upload(&mut journal, &storage, &storage, at)?;
    }
    crate::commit::after_commit(state).await;
    Ok(node_id)
}

pub(crate) async fn upload_files(
    state: &Arc<AppState>,
    request_id: types::RequestId,
    parent_id: NodeId,
    paths: Vec<std::path::PathBuf>,
    encryption_override: Option<EncryptionMode>,
    events: &RequestEventSender,
    cancel: &CancelFlag,
) -> Result<CommandResult, AppError> {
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
        let prepared = {
            let mut guard = state.mutable.lock().await;
            guard.operations.update_progress(request_id, progress);
            let _ = events.send(protocol::RequestEvent::Progress(progress));
            let job = UploadJob {
                request_id,
                parent_id,
                path: path.clone(),
                encryption_override,
                events: events.clone(),
                cancel: cancel.clone(),
                context: state.transfer_context(),
            };
            prepare_upload(&mut guard, job).await?
        };
        let spaces = account_spaces(
            &prepared.context.db,
            &prepared.context.shared.config,
            &prepared.providers,
        )
        .await?;
        let mut prepared = prepared;
        let outcome = run_upload(&mut prepared, spaces).await;
        let mut guard = state.mutable.lock().await;
        let node_id = finish_upload(&mut guard, prepared, outcome).await?;
        let row = guard.db.node(node_id)?.ok_or(AppError::NodeNotFound)?;
        uploaded.push(queries::summary(&*guard, &row)?);
    }
    let done = Progress {
        completed: u64::from(total),
        total: Some(u64::from(total)),
        unit: ProgressUnit::Items,
    };
    state.mutable.lock().await.operations.update_progress(request_id, done);
    Ok(CommandResult::UploadCompleted { files: uploaded })
}
