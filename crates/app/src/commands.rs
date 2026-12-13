use protocol::{Command, CommandResult, RequestEventSender};
use provider_api::CancelFlag;
use types::RequestId;

use crate::accounts;
use crate::error::AppError;
use crate::files;
use crate::state::CoreState;
use crate::vault_flow;

pub(crate) async fn execute(
    state: &mut CoreState,
    request_id: RequestId,
    command: &Command,
    events: &RequestEventSender,
    cancel: &CancelFlag,
) -> Result<CommandResult, AppError> {
    if cancel.is_cancelled() {
        return Err(AppError::OperationCancelled);
    }
    match command {
        Command::ConnectAccount { provider, reconnect_account_id } => {
            accounts::connect(state, *provider, *reconnect_account_id, cancel.clone()).await
        }
        Command::DisconnectAccount { account_id } => accounts::disconnect(state, *account_id).await,
        Command::RemoveAccount { account_id } => {
            accounts::remove(state, request_id, *account_id, cancel.clone()).await
        }
        Command::CreateVault { password, encryption_default } => {
            vault_flow::create(state, password.expose_secret().as_bytes(), *encryption_default)
                .await
        }
        Command::UnlockVault { password } => {
            vault_flow::unlock(state, password.expose_secret().as_bytes()).await
        }
        Command::UnlockWithRecoveryKey { recovery_key, new_password } => {
            vault_flow::unlock_with_recovery(
                state,
                request_id,
                recovery_key.expose_secret(),
                new_password.expose_secret().as_bytes(),
            )
            .await
        }
        Command::ChangePassword { current_password, new_password } => {
            vault_flow::change_password(
                state,
                request_id,
                current_password.expose_secret().as_bytes(),
                new_password.expose_secret().as_bytes(),
            )
            .await
        }
        Command::RegenerateRecoveryKeys { password } => {
            vault_flow::regenerate_recovery(state, request_id, password.expose_secret().as_bytes())
                .await
        }
        Command::ConfirmRecoveryKeysSaved => {
            vault_flow::confirm_recovery_keys(state, request_id).await
        }
        Command::AcknowledgeRecoveryKeys => {
            vault_flow::acknowledge_recovery_keys(state, request_id).await
        }
        Command::RotateVaultKey { password } => {
            vault_flow::rotate(state, request_id, password.expose_secret().as_bytes()).await
        }
        Command::UploadFiles { parent_id, paths, encryption } => {
            files::upload_files(
                state,
                request_id,
                *parent_id,
                paths.clone(),
                *encryption,
                events,
                cancel,
            )
            .await
        }
        Command::DownloadFile { file_id, destination } => {
            files::download_file(state, request_id, *file_id, destination.clone(), events, cancel)
                .await
        }
        Command::CreateFolder { parent_id, name } => {
            files::create_folder(state, *parent_id, name.clone()).await
        }
        Command::Rename { node_id, new_name } => {
            files::rename(state, *node_id, new_name.clone()).await
        }
        Command::Move { node_id, new_parent_id } => {
            files::move_node(state, *node_id, *new_parent_id).await
        }
        Command::Delete { node_id } => files::delete(state, request_id, *node_id).await,
        Command::SetEncryptionDefault { mode } => files::set_encryption_default(state, *mode).await,
        Command::CancelOperation { target_request_id } => {
            state.operations.cancel(*target_request_id)?;
            Ok(CommandResult::OperationCancelled { target_request_id: *target_request_id })
        }
        Command::LabelOperation { request_id, label } => {
            state.operations.label(*request_id, label.clone())?;
            Ok(CommandResult::OperationLabeled { request_id: *request_id })
        }
    }
}
