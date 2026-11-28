use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use async_broadcast::Sender;
use unifs_protocol::{
    FileFlagged, GlobalEvent, OperationKind, OperationProgress, Progress, ProgressCoalescer,
    ProgressUnit, RequestEvent, RequestEventSender,
};
use unifs_storage::{FlagSink, ProgressEvent, ProgressPhase, ProgressSink};
use unifs_support::Clock;
use unifs_types::NodeId;

use crate::ops::OperationRegistry;

pub(crate) struct BusProgress {
    pub request_id: unifs_types::RequestId,
    pub kind: OperationKind,
    pub events: RequestEventSender,
    pub operations: Arc<OperationRegistry>,
    pub global: Sender<GlobalEvent>,
    pub clock: Arc<dyn Clock>,
    pub coalescer: Mutex<ProgressCoalescer>,
}

impl BusProgress {
    pub(crate) fn new(
        request_id: unifs_types::RequestId,
        kind: OperationKind,
        events: RequestEventSender,
        operations: Arc<OperationRegistry>,
        global: Sender<GlobalEvent>,
        clock: Arc<dyn Clock>,
        max_rate: u32,
    ) -> Result<Self, crate::error::AppError> {
        Ok(Self {
            request_id,
            kind,
            events,
            operations,
            global,
            clock,
            coalescer: Mutex::new(ProgressCoalescer::new(max_rate)?),
        })
    }
}

fn protocol_phase(phase: ProgressPhase) -> ProgressUnit {
    match phase {
        ProgressPhase::Uploading
        | ProgressPhase::Downloading
        | ProgressPhase::Verifying
        | ProgressPhase::Deleting
        | ProgressPhase::Relocating => ProgressUnit::Bytes,
        ProgressPhase::Planned
        | ProgressPhase::Reserved
        | ProgressPhase::Committing
        | ProgressPhase::Done
        | ProgressPhase::Flagged => ProgressUnit::Steps,
    }
}

impl ProgressSink for BusProgress {
    fn emit(&self, event: &ProgressEvent) {
        let progress = Progress {
            completed: event.completed_bytes,
            total: Some(event.total_bytes),
            unit: protocol_phase(event.phase),
        };
        self.operations.update_progress(self.request_id, progress);
        let should_emit = match self.clock.now() {
            Ok(now) => self
                .coalescer
                .lock()
                .map(|mut coalescer| coalescer.observe(now, progress).is_some())
                .unwrap_or(true),
            Err(_) => true,
        };
        if !should_emit {
            return;
        }
        let _ = self.events.send(RequestEvent::Progress(progress));
        let _ = self.global.try_broadcast(GlobalEvent::OperationProgress(OperationProgress {
            request_id: self.request_id,
            kind: self.kind,
            progress,
        }));
    }
}

pub(crate) fn flag_reason(reason: unifs_storage::FlagReason) -> unifs_protocol::FlagReason {
    match reason {
        unifs_storage::FlagReason::MetadataMismatch => unifs_protocol::FlagReason::ProviderModified,
        unifs_storage::FlagReason::ProviderSizeMismatch => {
            unifs_protocol::FlagReason::ProviderSizeMismatch
        }
        unifs_storage::FlagReason::ChecksumMismatch => {
            unifs_protocol::FlagReason::ProviderChecksumMismatch
        }
        unifs_storage::FlagReason::AppHashMismatch => {
            unifs_protocol::FlagReason::ProviderChecksumMismatch
        }
        unifs_storage::FlagReason::DownloadShort => {
            unifs_protocol::FlagReason::ProviderSizeMismatch
        }
        unifs_storage::FlagReason::DecodeFailed => unifs_protocol::FlagReason::AuthenticationFailed,
    }
}

pub(crate) struct BusFlags {
    pub flags: Arc<Mutex<BTreeMap<NodeId, unifs_protocol::FlagReason>>>,
    pub global: Sender<GlobalEvent>,
}

impl FlagSink for BusFlags {
    fn flag(&self, file_id: &NodeId, reason: unifs_storage::FlagReason) {
        let reason = flag_reason(reason);
        if let Ok(mut flags) = self.flags.lock() {
            flags.insert(*file_id, reason);
        }
        let _ = self
            .global
            .try_broadcast(GlobalEvent::FileFlagged(FileFlagged { file_id: *file_id, reason }));
    }
}
