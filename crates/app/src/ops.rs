use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex};

use db::Database;
use protocol::{
    CommandKind, OperationKind, OperationState, OperationSummary, OperationSummaryDetailed,
    Progress, ProgressUnit, RequestEvent,
};
use provider_api::CancelFlag;
use support::Clock;
use tokio::sync::watch;
use types::RequestId;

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
    label: Option<String>,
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

    pub(crate) fn register(
        &self,
        request_id: RequestId,
        kind: CommandKind,
    ) -> Result<Registration, AppError> {
        let mut inner = self.inner.lock().map_err(|_| AppError::InvalidErrorCode)?;
        if let Some(entry) = inner.entries.get(&request_id) {
            return Ok(Registration::Replay {
                terminal: entry.terminal.clone(),
                receiver: entry.sender.subscribe(),
            });
        }
        if is_mutation(OperationKind::from(kind)) {
            if let Some((db, _)) = &self.persistence {
                let db = db.lock().map_err(|_| AppError::PersistenceUnavailable)?;
                let completed = db.command_completed(request_id).map_err(AppError::Database)?;
                if completed {
                    let event = RequestEvent::Failed(
                        AppError::OperationFinished.to_dto(Some(request_id), None),
                    );
                    let (sender, _) = watch::channel(Some(event.clone()));
                    return Ok(Registration::Replay {
                        terminal: Some(event),
                        receiver: sender.subscribe(),
                    });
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
                label: None,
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
        Ok(Registration::New(NewOperation { cancel }))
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
                        if error.kind == types::ErrorKind::UserActionRequired
                            && error.code.as_str() == "app.operation.cancelled" =>
                    {
                        OperationState::Cancelled
                    }
                    RequestEvent::Failed(_) => OperationState::Failed,
                    RequestEvent::Accepted | RequestEvent::Progress(_) => entry.state,
                };
                let canonical = if is_mutation(entry.kind) {
                    match self.record_completion(request_id) {
                        Ok(()) => canonical,
                        Err(error) => {
                            entry.state = OperationState::Failed;
                            RequestEvent::Failed(error.to_dto(Some(request_id), None))
                        }
                    }
                } else {
                    canonical
                };
                entry.terminal = Some(canonical.clone());
                entry.sender.send_replace(Some(canonical.clone()));
                return canonical;
            }
        }
        event
    }

    fn record_completion(&self, request_id: RequestId) -> Result<(), AppError> {
        let Some((db, clock)) = &self.persistence else {
            return Ok(());
        };
        let at = clock.now().map_err(AppError::Support)?;
        let mut db = db.lock().map_err(|_| AppError::PersistenceUnavailable)?;
        db.record_command_completion(request_id, at).map_err(AppError::Database)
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

    pub(crate) fn label(
        &self,
        request_id: RequestId,
        label: String,
    ) -> Result<(), AppError> {
        let mut inner = self.inner.lock().map_err(|_| AppError::InvalidErrorCode)?;
        let entry = inner.entries.get_mut(&request_id).ok_or(AppError::OperationNotFound)?;
        entry.label = Some(label);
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

    pub(crate) fn operations_detailed(&self) -> Vec<OperationSummaryDetailed> {
        let Ok(inner) = self.inner.lock() else {
            return Vec::new();
        };
        let mut ordered: Vec<(&RequestId, &Entry)> = inner.entries.iter().collect();
        ordered.sort_by_key(|(_, entry)| entry.sequence);
        ordered
            .into_iter()
            .map(|(request_id, entry)| OperationSummaryDetailed {
                request_id: *request_id,
                kind: entry.kind,
                state: entry.state,
                progress: entry.progress,
                label: entry.label.clone(),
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
mod tests;
