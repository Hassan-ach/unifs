use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex};

use tokio::sync::watch;
use unifs_db::Database;
use unifs_protocol::{
    CommandKind, OperationKind, OperationState, OperationSummary, Progress, ProgressUnit,
    RequestEvent,
};
use unifs_provider_api::CancelFlag;
use unifs_support::Clock;
use unifs_types::RequestId;

use crate::error::AppError;

const MAX_OPERATIONS: usize = 512;

pub(crate) struct NewOperation {
    pub cancel: CancelFlag,
}

pub(crate) enum Registration {
    New(NewOperation),
    Replay { terminal: Option<RequestEvent>, receiver: watch::Receiver<Option<RequestEvent>> },
}

struct Entry {
    kind: OperationKind,
    state: OperationState,
    progress: Progress,
    cancel: CancelFlag,
    terminal: Option<RequestEvent>,
    sender: watch::Sender<Option<RequestEvent>>,
    sequence: u64,
}

struct Inner {
    entries: BTreeMap<RequestId, Entry>,
    order: VecDeque<RequestId>,
    next_sequence: u64,
}

type Persistence = (Arc<Mutex<Database>>, Arc<dyn Clock>);

pub(crate) struct OperationRegistry {
    inner: Mutex<Inner>,
    persistence: Option<Persistence>,
}

impl OperationRegistry {
    #[cfg(test)]
    pub(crate) fn new() -> Self {
        Self::with_persistence(None, Arc::new(crate::ports::SystemClock))
    }

    pub(crate) fn with_persistence(
        persistence: Option<Arc<Mutex<Database>>>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            inner: Mutex::new(Inner {
                entries: BTreeMap::new(),
                order: VecDeque::new(),
                next_sequence: 0,
            }),
            persistence: persistence.map(|db| (db, clock)),
        }
    }

    pub(crate) fn register(&self, request_id: RequestId, kind: CommandKind) -> Registration {
        let mut inner = match self.inner.lock() {
            Ok(inner) => inner,
            Err(_) => {
                return Registration::Replay {
                    terminal: Some(RequestEvent::Failed(
                        AppError::InvalidErrorCode.to_dto(Some(request_id), None),
                    )),
                    receiver: watch::channel(None).1,
                }
            }
        };
        if let Some(entry) = inner.entries.get(&request_id) {
            return Registration::Replay {
                terminal: entry.terminal.clone(),
                receiver: entry.sender.subscribe(),
            };
        }
        if is_mutation(OperationKind::from(kind)) {
            if let Some((db, _)) = &self.persistence {
                if let Ok(db) = db.lock() {
                    if db.command_completed(request_id).unwrap_or(false) {
                        let event = RequestEvent::Failed(
                            AppError::OperationFinished.to_dto(Some(request_id), None),
                        );
                        let (sender, _) = watch::channel(Some(event.clone()));
                        return Registration::Replay {
                            terminal: Some(event),
                            receiver: sender.subscribe(),
                        };
                    }
                }
            }
        }
        let (sender, _receiver) = watch::channel(None);
        let cancel = CancelFlag::new();
        let sequence = inner.next_sequence;
        inner.next_sequence = inner.next_sequence.saturating_add(1);
        inner.entries.insert(
            request_id,
            Entry {
                kind: OperationKind::from(kind),
                state: OperationState::Pending,
                progress: Progress { completed: 0, total: None, unit: ProgressUnit::Steps },
                cancel: cancel.clone(),
                terminal: None,
                sender,
                sequence,
            },
        );
        inner.order.push_back(request_id);
        while inner.order.len() > MAX_OPERATIONS {
            let terminal_position = inner.order.iter().position(|candidate| {
                inner.entries.get(candidate).is_some_and(|entry| {
                    entry.terminal.is_some()
                        || matches!(
                            entry.state,
                            OperationState::Completed
                                | OperationState::Failed
                                | OperationState::Cancelled
                        )
                })
            });
            let Some(position) = terminal_position else {
                break;
            };
            if let Some(finished) = inner.order.remove(position) {
                inner.entries.remove(&finished);
            }
        }
        Registration::New(NewOperation { cancel })
    }

    pub(crate) fn mark_running(&self, request_id: RequestId) {
        if let Ok(mut inner) = self.inner.lock() {
            if let Some(entry) = inner.entries.get_mut(&request_id) {
                if entry.state != OperationState::Cancelled {
                    entry.state = OperationState::Running;
                }
            }
        }
    }

    pub(crate) fn update_progress(&self, request_id: RequestId, progress: Progress) {
        if let Ok(mut inner) = self.inner.lock() {
            if let Some(entry) = inner.entries.get_mut(&request_id) {
                entry.progress = progress;
                if entry.state == OperationState::Pending {
                    entry.state = OperationState::Running;
                }
            }
        }
    }

    pub(crate) fn finish(&self, request_id: RequestId, event: RequestEvent) -> RequestEvent {
        if let Ok(mut inner) = self.inner.lock() {
            if let Some(entry) = inner.entries.get_mut(&request_id) {
                let canonical = if entry.state == OperationState::Cancelled {
                    RequestEvent::Failed(
                        AppError::OperationCancelled.to_dto(Some(request_id), None),
                    )
                } else {
                    event
                };
                entry.state = match &canonical {
                    RequestEvent::Completed(_) => OperationState::Completed,
                    RequestEvent::Failed(error)
                        if error.kind == unifs_types::ErrorKind::UserActionRequired
                            && error.code.as_str() == "app.operation.cancelled" =>
                    {
                        OperationState::Cancelled
                    }
                    RequestEvent::Failed(_) => OperationState::Failed,
                    RequestEvent::Accepted | RequestEvent::Progress(_) => entry.state,
                };
                entry.terminal = Some(canonical.clone());
                entry.sender.send_replace(Some(canonical.clone()));
                if is_mutation(entry.kind) {
                    if let Some((db, clock)) = &self.persistence {
                        if let Ok(at) = clock.now() {
                            if let Ok(mut db) = db.lock() {
                                let _ = db.record_command_completion(request_id, at);
                            }
                        }
                    }
                }
                return canonical;
            }
        }
        event
    }

    pub(crate) fn cancel(&self, request_id: RequestId) -> Result<(), AppError> {
        let mut inner = self.inner.lock().map_err(|_| AppError::InvalidErrorCode)?;
        let entry = inner.entries.get_mut(&request_id).ok_or(AppError::OperationNotFound)?;
        if entry.terminal.is_some()
            || matches!(
                entry.state,
                OperationState::Completed | OperationState::Failed | OperationState::Cancelled
            )
        {
            return Err(AppError::OperationFinished);
        }
        entry.cancel.set();
        entry.state = OperationState::Cancelled;
        Ok(())
    }

    pub(crate) fn operations(&self) -> Vec<OperationSummary> {
        let Ok(inner) = self.inner.lock() else {
            return Vec::new();
        };
        let mut ordered: Vec<(&RequestId, &Entry)> = inner.entries.iter().collect();
        ordered.sort_by_key(|(_, entry)| entry.sequence);
        ordered
            .into_iter()
            .map(|(request_id, entry)| OperationSummary {
                request_id: *request_id,
                kind: entry.kind,
                state: entry.state,
                progress: entry.progress,
            })
            .collect()
    }

    pub(crate) fn running_mutations(&self) -> u32 {
        let Ok(inner) = self.inner.lock() else {
            return 0;
        };
        let count = inner
            .entries
            .values()
            .filter(|entry| {
                matches!(entry.state, OperationState::Pending | OperationState::Running)
                    && is_mutation(entry.kind)
            })
            .count();
        u32::try_from(count).unwrap_or(u32::MAX)
    }
}

pub(crate) fn is_mutation(kind: OperationKind) -> bool {
    !matches!(
        kind,
        OperationKind::UnlockVault
            | OperationKind::UnlockWithRecoveryKey
            | OperationKind::DownloadFile
            | OperationKind::CancelOperation
    )
}

pub(crate) async fn wait_terminal(
    mut receiver: watch::Receiver<Option<RequestEvent>>,
) -> Option<RequestEvent> {
    loop {
        if let Some(event) = receiver.borrow().clone() {
            return Some(event);
        }
        if receiver.changed().await.is_err() {
            return receiver.borrow().clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use unifs_protocol::CommandResult;

    fn id(value: u128) -> RequestId {
        RequestId::from_uuid(uuid::Uuid::from_u128(value))
    }

    #[test]
    fn registry_tracks_states_progress_and_terminal_replay() {
        let registry = OperationRegistry::new();
        let request_id = id(1);
        let Registration::New(new_operation) =
            registry.register(request_id, CommandKind::ConnectAccount)
        else {
            panic!("expected a new operation");
        };
        assert!(!new_operation.cancel.is_cancelled());
        registry.mark_running(request_id);
        registry.update_progress(
            request_id,
            Progress { completed: 3, total: Some(10), unit: ProgressUnit::Steps },
        );
        let result = CommandResult::OperationCancelled { target_request_id: request_id };
        registry.finish(request_id, RequestEvent::Completed(result));
        let list = registry.operations();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].state, OperationState::Completed);
        assert_eq!(list[0].progress.completed, 3);
        match registry.register(request_id, CommandKind::ConnectAccount) {
            Registration::Replay { terminal: Some(RequestEvent::Completed(_)), .. } => {}
            _ => panic!("expected a cached terminal event"),
        }
    }

    #[test]
    fn cancel_unknown_and_finished_operations_are_rejected() {
        let registry = OperationRegistry::new();
        assert_eq!(registry.cancel(id(2)).unwrap_err().code(), "app.operation.not_found");
        let request_id = id(3);
        let _ = registry.register(request_id, CommandKind::CreateVault);
        registry.finish(
            request_id,
            RequestEvent::Completed(CommandResult::VaultKeyRotated {
                key_version: unifs_types::KeyVersion(2),
                envelope_revision: unifs_types::EnvelopeRevision(3),
                recovery_keys: None,
            }),
        );
        assert_eq!(registry.cancel(request_id).unwrap_err().code(), "app.operation.finished");
    }

    #[test]
    fn cancelling_a_live_operation_forces_a_cancelled_terminal() {
        let registry = OperationRegistry::new();
        let request_id = id(4);
        let _ = registry.register(request_id, CommandKind::UploadFiles);
        registry.cancel(request_id).unwrap();
        registry.finish(
            request_id,
            RequestEvent::Completed(CommandResult::OperationCancelled { target_request_id: id(5) }),
        );
        let list = registry.operations();
        assert_eq!(list[0].state, OperationState::Cancelled);
        match registry.register(request_id, CommandKind::UploadFiles) {
            Registration::Replay { terminal: Some(RequestEvent::Failed(error)), .. } => {
                assert_eq!(error.code.as_str(), "app.operation.cancelled");
            }
            _ => panic!("expected a cancelled terminal event"),
        }
    }

    #[test]
    fn finish_returns_the_canonical_terminal_event() {
        let registry = OperationRegistry::new();
        let request_id = id(7);
        let Registration::New(_) = registry.register(request_id, CommandKind::UploadFiles) else {
            panic!("expected a new operation");
        };
        registry.cancel(request_id).unwrap();
        let completed = RequestEvent::Completed(CommandResult::VaultKeyRotated {
            key_version: unifs_types::KeyVersion(2),
            envelope_revision: unifs_types::EnvelopeRevision(3),
            recovery_keys: None,
        });
        let canonical = registry.finish(request_id, completed);
        match &canonical {
            RequestEvent::Failed(error) => {
                assert_eq!(error.code.as_str(), "app.operation.cancelled");
            }
            other => panic!("expected the cancelled terminal, got {other:?}"),
        }
    }

    #[test]
    fn running_mutations_counts_only_live_mutating_operations() {
        let registry = OperationRegistry::new();
        let upload = id(8);
        let _ = registry.register(upload, CommandKind::UploadFiles);
        assert_eq!(registry.running_mutations(), 1);
        registry.mark_running(upload);
        assert_eq!(registry.running_mutations(), 1);
        let download = id(9);
        let _ = registry.register(download, CommandKind::DownloadFile);
        registry.mark_running(download);
        assert_eq!(registry.running_mutations(), 1);
        let rename = id(10);
        let _ = registry.register(rename, CommandKind::Rename);
        assert_eq!(registry.running_mutations(), 2);
        registry.finish(
            upload,
            RequestEvent::Completed(CommandResult::VaultKeyRotated {
                key_version: unifs_types::KeyVersion(2),
                envelope_revision: unifs_types::EnvelopeRevision(3),
                recovery_keys: None,
            }),
        );
        assert_eq!(registry.running_mutations(), 1);
        registry.finish(
            rename,
            RequestEvent::Failed(AppError::InvalidErrorCode.to_dto(Some(rename), None)),
        );
        assert_eq!(registry.running_mutations(), 0);
    }

    #[test]
    fn eviction_keeps_running_operations() {
        let registry = OperationRegistry::new();
        for index in 1..=MAX_OPERATIONS {
            let request = id(u128::try_from(index).expect("request id"));
            let _ = registry.register(request, CommandKind::UploadFiles);
        }
        let extra = id(10_000);
        let _ = registry.register(extra, CommandKind::UploadFiles);
        let list = registry.operations();
        assert_eq!(list.len(), MAX_OPERATIONS + 1);
        assert!(
            list.iter().any(|operation| operation.request_id == id(1)),
            "a running operation must not be evicted"
        );
    }

    #[test]
    fn poison_safe_registration_still_yields_a_terminal_error() {
        let registry = OperationRegistry::new();
        let guard = registry.inner.lock().unwrap();
        std::mem::drop(guard);
        match registry.register(id(6), CommandKind::Delete) {
            Registration::New(_) => {}
            Registration::Replay { .. } => panic!("expected a new operation"),
        }
    }
}
