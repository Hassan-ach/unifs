use std::collections::BTreeMap;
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
use crate::state::CoreState;
use crate::storage_adapters::{CancelRetry, DbStoragePorts};

const DOWNLOAD_CHUNK_MAX: u64 = 16_777_216;

fn download_temp_path(destination: &std::path::Path) -> std::path::PathBuf {
    let name = destination.file_name().and_then(|name| name.to_str()).unwrap_or("download");
    destination.with_file_name(format!("{name}.unifs-part"))
}

use super::local_io::LocalSink;
use super::providers;

pub(crate) async fn download_file(
    state: &mut CoreState,
    request_id: types::RequestId,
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
        storage::download_to(request, &mut sink, ports, &provider_port).await
    };
    let summary = match download_result {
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
