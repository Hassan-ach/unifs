use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use protocol::{CommandResult, OperationKind, RequestEventSender};
use provider_api::{CancelFlag, StorageProvider};
use storage::{
    Blake3HasherFactory, ContainerTransform, DownloadPorts, DownloadRequest, ObjectProfile,
    Providers,
};
use support::RetryPolicy;
use types::{AccountId, EncryptionMode, NodeId, NodeKind, NodeRecordPatch, NodeStatus, VaultOp};

use crate::commit::commit_ops;
use crate::error::AppError;
use crate::progress::{BusFlags, BusProgress};
use crate::state::{AppState, CoreState, TransferContext};
use crate::storage_adapters::{CancelRetry, DbStoragePorts};

const DOWNLOAD_CHUNK_MAX: u64 = 16_777_216;

fn download_temp_path(destination: &std::path::Path) -> std::path::PathBuf {
    let name = destination.file_name().and_then(|name| name.to_str()).unwrap_or("download");
    destination.with_file_name(format!("{name}.unifs-part"))
}

use super::local_io::LocalSink;
use super::providers;

struct PreparedDownload {
    file_id: NodeId,
    operation: storage::OperationId,
    profile: ObjectProfile,
    derived: Option<crypto::SecretKey>,
    parts: Vec<types::PartRecord>,
    providers: Vec<(AccountId, Arc<dyn StorageProvider>)>,
    chunk_size: u64,
    temp: PathBuf,
    destination: PathBuf,
    sink: LocalSink,
    flags: Arc<Mutex<BTreeMap<NodeId, protocol::FlagReason>>>,
    flag_sink: BusFlags,
    progress: BusProgress,
    retry: CancelRetry,
    context: TransferContext,
}

fn prepare_download(
    state: &CoreState,
    request_id: types::RequestId,
    file_id: NodeId,
    destination: PathBuf,
    events: &RequestEventSender,
    cancel: &CancelFlag,
    context: TransferContext,
) -> Result<PreparedDownload, AppError> {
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
    let root = keys.file_keys().first().ok_or(AppError::Crypto(crypto::Error::KeyVersion))?;
    let derived = if row.record.encryption_mode == EncryptionMode::Encrypted {
        Some(crypto::derive_file_key(root.key(), &file_id, row.record.key_version)?)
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
    let flags = Arc::new(Mutex::new(BTreeMap::new()));
    let flag_sink = BusFlags { flags: Arc::clone(&flags), global: state.global.clone() };
    let progress = BusProgress::new(
        request_id,
        OperationKind::DownloadFile,
        events.clone(),
        Arc::clone(&state.operations),
        state.global.clone(),
        Arc::clone(&state.clock),
        state.config.bus_progress_max_rate(),
    )?;
    let chunk_size = u64::from(state.config.transport_piece_size()).min(DOWNLOAD_CHUNK_MAX);
    let operation = crate::ids::operation_id(request_id, file_id, 2);
    let temp = download_temp_path(&destination);
    let sink = LocalSink::new(state.files.open_write(&temp)?);
    Ok(PreparedDownload {
        file_id,
        operation,
        profile,
        derived,
        parts,
        providers: provider_list,
        chunk_size,
        temp,
        destination,
        sink,
        flags,
        flag_sink,
        progress,
        retry: CancelRetry { cancel: cancel.clone() },
        context,
    })
}

async fn run_download(
    prepared: &mut PreparedDownload,
) -> Result<storage::DownloadSummary, storage::Error> {
    let provider_refs: Vec<(AccountId, &dyn StorageProvider)> =
        prepared.providers.iter().map(|(id, provider)| (*id, provider.as_ref())).collect();
    let provider_port = Providers::new(provider_refs);
    let hasher = Blake3HasherFactory;
    let crypto = ContainerTransform;
    let mut rng = prepared.context.rng.clone();
    let request = DownloadRequest {
        operation_id: prepared.operation,
        file_id: prepared.file_id,
        profile: prepared.profile.clone(),
        key: prepared.derived.as_ref(),
        parts: &prepared.parts,
        range: None,
        chunk_size: prepared.chunk_size,
        retry_policy: RetryPolicy::from(&prepared.context.shared.config),
    };
    let storage = DbStoragePorts::new(
        prepared.context.db.clone(),
        Arc::clone(&prepared.context.shared.clock),
    );
    let ports = DownloadPorts {
        journal: &storage,
        clock: prepared.context.shared.clock.as_ref(),
        rng: &mut rng,
        hasher: &hasher,
        crypto: &crypto,
        progress: &prepared.progress,
        flags: &prepared.flag_sink,
        retry: &prepared.retry,
    };
    storage::download_to(request, &mut prepared.sink, ports, &provider_port).await
}

async fn finish_download(
    state: &mut CoreState,
    prepared: PreparedDownload,
    result: Result<storage::DownloadSummary, storage::Error>,
) -> Result<CommandResult, AppError> {
    let PreparedDownload { file_id, temp, destination, flags, mut sink, .. } = prepared;
    let summary = match result {
        Ok(summary) => summary,
        Err(error) => {
            let mapped = match error {
                storage::Error::SinkFailed => sink.take_failure().unwrap_or(AppError::FileWrite),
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

pub(crate) async fn download_file(
    state: &Arc<AppState>,
    request_id: types::RequestId,
    file_id: NodeId,
    destination: std::path::PathBuf,
    events: &RequestEventSender,
    cancel: &CancelFlag,
) -> Result<CommandResult, AppError> {
    let mut prepared = {
        let guard = state.mutable.lock().await;
        prepare_download(
            &guard,
            request_id,
            file_id,
            destination,
            events,
            cancel,
            state.transfer_context(),
        )?
    };
    let result = run_download(&mut prepared).await;
    let mut guard = state.mutable.lock().await;
    finish_download(&mut guard, prepared, result).await
}
