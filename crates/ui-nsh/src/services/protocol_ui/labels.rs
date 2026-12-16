use protocol::{GlobalEvent, OperationKind, OperationState, SyncState};

pub fn operation_kind_label(kind: OperationKind) -> &'static str {
    match kind {
        OperationKind::ConnectAccount => "Connect account",
        OperationKind::DisconnectAccount => "Disconnect account",
        OperationKind::RemoveAccount => "Remove account",
        OperationKind::CreateVault => "Create vault",
        OperationKind::UnlockVault => "Unlock vault",
        OperationKind::UnlockWithRecoveryKey => "Recovery unlock",
        OperationKind::ChangePassword => "Change password",
        OperationKind::RegenerateRecoveryKeys => "Regenerate recovery keys",
        OperationKind::ConfirmRecoveryKeysSaved => "Confirm recovery keys",
        OperationKind::AcknowledgeRecoveryKeys => "Acknowledge recovery keys",
        OperationKind::RotateVaultKey => "Rotate vault key",
        OperationKind::UploadFiles => "Upload",
        OperationKind::DownloadFile => "Download",
        OperationKind::CreateFolder => "Create folder",
        OperationKind::Rename => "Rename",
        OperationKind::Move => "Move",
        OperationKind::Delete => "Delete",
        OperationKind::SetEncryptionDefault => "Encryption default",
        OperationKind::CancelOperation => "Cancel operation",
        OperationKind::LabelOperation => "Label operation",
    }
}

pub fn operation_state_label(state: OperationState) -> &'static str {
    match state {
        OperationState::Pending => "Pending",
        OperationState::Running => "Running",
        OperationState::Completed => "Completed",
        OperationState::Failed => "Failed",
        OperationState::Cancelled => "Cancelled",
    }
}

pub fn global_event_summary(event: &GlobalEvent) -> String {
    match event {
        GlobalEvent::SyncStateChanged(changed) => {
            format!("Sync: {}", sync_state_label(changed.state))
        }
        GlobalEvent::AccountStatusChanged(changed) => {
            format!("Account {:?}: {:?}", changed.status, changed.role)
        }
        GlobalEvent::FileFlagged(flagged) => format!("File flagged: {:?}", flagged.reason),
        GlobalEvent::RecoveryStatusChanged(changed) => {
            format!("Recovery {}/{}", changed.copies_present, changed.copies_total)
        }
        GlobalEvent::VaultLocked => "Vault locked".to_owned(),
        GlobalEvent::VaultUnlocked(_) => "Vault unlocked".to_owned(),
        GlobalEvent::OperationProgress(progress) => {
            format!("{} in progress", operation_kind_label(progress.kind))
        }
    }
}

pub fn sync_state_label(state: SyncState) -> &'static str {
    match state {
        SyncState::Idle => "Idle",
        SyncState::Polling => "Polling",
        SyncState::Committing => "Committing",
        SyncState::PausedForRotation => "Paused for rotation",
        SyncState::Offline => "Offline",
        SyncState::Conflict => "Conflict",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn operation_labels_cover_common_kinds() {
        assert_eq!(operation_kind_label(OperationKind::CreateFolder), "Create folder");
        assert_eq!(operation_state_label(OperationState::Failed), "Failed");
    }

    #[test]
    fn every_operation_kind_has_a_label() {
        for kind in [
            OperationKind::ConnectAccount,
            OperationKind::DisconnectAccount,
            OperationKind::RemoveAccount,
            OperationKind::CreateVault,
            OperationKind::UnlockVault,
            OperationKind::UnlockWithRecoveryKey,
            OperationKind::ChangePassword,
            OperationKind::RegenerateRecoveryKeys,
            OperationKind::ConfirmRecoveryKeysSaved,
            OperationKind::AcknowledgeRecoveryKeys,
            OperationKind::RotateVaultKey,
            OperationKind::UploadFiles,
            OperationKind::DownloadFile,
            OperationKind::CreateFolder,
            OperationKind::Rename,
            OperationKind::Move,
            OperationKind::Delete,
            OperationKind::SetEncryptionDefault,
            OperationKind::CancelOperation,
            OperationKind::LabelOperation,
        ] {
            assert!(!operation_kind_label(kind).is_empty());
        }
    }

    #[test]
    fn every_operation_state_has_a_label() {
        for state in [
            OperationState::Pending,
            OperationState::Running,
            OperationState::Completed,
            OperationState::Failed,
            OperationState::Cancelled,
        ] {
            assert!(!operation_state_label(state).is_empty());
        }
    }

    #[test]
    fn global_event_summary_is_human_readable() {
        let line = global_event_summary(&GlobalEvent::VaultLocked);
        assert_eq!(line, "Vault locked");
    }
}
