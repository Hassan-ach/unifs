use super::*;
use protocol::CommandResult;

impl OperationRegistry {
    pub(crate) fn new() -> Self {
        Self::with_persistence(None, Arc::new(crate::ports::SystemClock))
    }
}

fn id(value: u128) -> RequestId {
    RequestId::from_uuid(uuid::Uuid::from_u128(value))
}

#[test]
fn registry_tracks_states_progress_and_terminal_replay() {
    let registry = OperationRegistry::new();
    let request_id = id(1);
    let Registration::New(new_operation) =
        registry.register(request_id, CommandKind::ConnectAccount).expect("registration")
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
    match registry.register(request_id, CommandKind::ConnectAccount).expect("replay") {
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
            key_version: types::KeyVersion(2),
            envelope_revision: types::EnvelopeRevision(3),
            recovery_keys: None,
        }),
    );
    assert_eq!(registry.cancel(request_id).unwrap_err().code(), "app.operation.finished");
}

#[test]
fn cancel_then_cancelled_failure_stays_cancelled() {
    let registry = OperationRegistry::new();
    let request_id = id(4);
    let _ = registry.register(request_id, CommandKind::UploadFiles);
    registry.cancel(request_id).unwrap();
    let cancelled =
        RequestEvent::Failed(AppError::OperationCancelled.to_dto(Some(request_id), None));
    let terminal = registry.finish(request_id, cancelled);
    match &terminal {
        RequestEvent::Failed(error) => {
            assert_eq!(error.code.as_str(), "app.operation.cancelled");
        }
        other => panic!("expected the cancelled terminal, got {other:?}"),
    }
    assert_eq!(registry.operations()[0].state, OperationState::Cancelled);
}

#[test]
fn cancel_then_other_failure_stays_failed() {
    let registry = OperationRegistry::new();
    let request_id = id(13);
    let _ = registry.register(request_id, CommandKind::UploadFiles);
    registry.cancel(request_id).unwrap();
    let failed = RequestEvent::Failed(AppError::InvalidErrorCode.to_dto(Some(request_id), None));
    let terminal = registry.finish(request_id, failed);
    match &terminal {
        RequestEvent::Failed(error) => {
            assert_eq!(error.code.as_str(), "app.error.code_invalid");
        }
        other => panic!("expected the original failure, got {other:?}"),
    }
    assert_eq!(registry.operations()[0].state, OperationState::Failed);
}

#[test]
fn cancel_then_completed_returns_the_completed_event() {
    let registry = OperationRegistry::new();
    let request_id = id(7);
    let Registration::New(_) =
        registry.register(request_id, CommandKind::UploadFiles).expect("registration")
    else {
        panic!("expected a new operation");
    };
    registry.cancel(request_id).unwrap();
    let completed = RequestEvent::Completed(CommandResult::VaultKeyRotated {
        key_version: types::KeyVersion(2),
        envelope_revision: types::EnvelopeRevision(3),
        recovery_keys: None,
    });
    let terminal = registry.finish(request_id, completed);
    assert!(matches!(terminal, RequestEvent::Completed(_)));
    assert_eq!(registry.operations()[0].state, OperationState::Completed);
    assert_eq!(registry.cancel(request_id).unwrap_err().code(), "app.operation.finished");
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
            key_version: types::KeyVersion(2),
            envelope_revision: types::EnvelopeRevision(3),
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
    match registry.register(id(6), CommandKind::Delete).expect("registration") {
        Registration::New(_) => {}
        Registration::Replay { .. } => panic!("expected a new operation"),
    }
}

fn poisoned_persistence() -> (OperationRegistry, RequestId) {
    let db = Arc::new(Mutex::new(Database::open_in_memory().expect("db")));
    let registry = OperationRegistry::with_persistence(
        Some(Arc::clone(&db)),
        Arc::new(crate::ports::SystemClock),
    );
    let poison = Arc::clone(&db);
    let _ = std::thread::spawn(move || {
        let _guard = poison.lock().expect("persistence lock");
        panic!("poison the persistence lock");
    })
    .join();
    (registry, id(11))
}

#[test]
fn a_completion_read_error_fails_instead_of_replaying() {
    let (registry, request_id) = poisoned_persistence();
    match registry.register(request_id, CommandKind::UploadFiles) {
        Ok(_) => panic!("a store read error must fail the command"),
        Err(error) => assert_eq!(error.code(), "app.database.unavailable"),
    }
}

#[test]
fn a_completion_write_error_replaces_the_terminal_event() {
    let db = Arc::new(Mutex::new(Database::open_in_memory().expect("db")));
    let registry = OperationRegistry::with_persistence(
        Some(Arc::clone(&db)),
        Arc::new(crate::ports::SystemClock),
    );
    let request_id = id(12);
    let _ = registry.register(request_id, CommandKind::UploadFiles).expect("registration");
    let poison = Arc::clone(&db);
    let _ = std::thread::spawn(move || {
        let _guard = poison.lock().expect("persistence lock");
        panic!("poison the persistence lock");
    })
    .join();
    let terminal = registry.finish(
        request_id,
        RequestEvent::Completed(CommandResult::VaultKeyRotated {
            key_version: types::KeyVersion(2),
            envelope_revision: types::EnvelopeRevision(3),
            recovery_keys: None,
        }),
    );
    match terminal {
        RequestEvent::Failed(error) => {
            assert_eq!(error.code.as_str(), "app.database.unavailable");
        }
        other => panic!("expected a surfaced persistence failure, got {other:?}"),
    }
    assert_eq!(registry.operations()[0].state, OperationState::Failed);
    match registry.register(request_id, CommandKind::UploadFiles).expect("replay") {
        Registration::Replay { terminal: Some(RequestEvent::Failed(error)), .. } => {
            assert_eq!(error.code.as_str(), "app.database.unavailable");
        }
        _ => panic!("expected the failed terminal to be cached"),
    }
}
