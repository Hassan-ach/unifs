use std::sync::Arc;

use protocol::{Command, CommandResult, RequestEventSender};
use provider_api::CancelFlag;
use tokio::sync::Mutex;
use types::RequestId;

use crate::accounts;
use crate::error::AppError;
use crate::files;
use crate::state::CoreState;
use crate::vault_flow;

pub(crate) async fn execute(
    state: &Arc<Mutex<CoreState>>,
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
            let context = {
                let guard = state.lock().await;
                accounts::connect_guard(&guard, *provider, *reconnect_account_id)?
            };
            let auth = accounts::authorize(&context, cancel.clone()).await?;
            let mut guard = state.lock().await;
            accounts::connect_finish(
                &mut guard,
                *provider,
                *reconnect_account_id,
                auth,
                cancel.clone(),
            )
            .await
        }
        Command::DisconnectAccount { account_id } => {
            let mut guard = state.lock().await;
            accounts::disconnect(&mut guard, *account_id).await
        }
        Command::RemoveAccount { account_id } => {
            accounts::remove_account(state, request_id, *account_id, cancel.clone()).await
        }
        Command::CreateVault { password, encryption_default } => {
            require_new_password(password)?;
            let mut guard = state.lock().await;
            vault_flow::create(&mut guard, password.expose_secret().as_bytes(), *encryption_default)
                .await
        }
        Command::UnlockVault { password } => {
            let search = {
                let mut guard = state.lock().await;
                vault_flow::unlock_prepare(&mut guard).await?
            };
            let discovered =
                vault_flow::unlock_discover(search, password.expose_secret().as_bytes()).await;
            let start = match discovered {
                Ok(discovered) => {
                    let mut guard = state.lock().await;
                    vault_flow::unlock_start(&mut guard, discovered).await?
                }
                Err(error) => return Err(error),
            };
            let download = vault_flow::unlock_download(&start).await;
            let mut guard = state.lock().await;
            vault_flow::unlock_finish(&mut guard, start, download).await
        }
        Command::UnlockWithRecoveryKey { recovery_key, new_password } => {
            require_new_password(new_password)?;
            let search = {
                let mut guard = state.lock().await;
                vault_flow::unlock_with_recovery_prepare(&mut guard, recovery_key.expose_secret())
                    .await?
            };
            let published = vault_flow::unlock_with_recovery_publish(
                search,
                new_password.expose_secret().as_bytes(),
            )
            .await;
            let start = match published {
                Ok(published) => {
                    let mut guard = state.lock().await;
                    vault_flow::unlock_with_recovery_start(&mut guard, request_id, published)
                        .await?
                }
                Err(error) => return Err(error),
            };
            let download = vault_flow::unlock_with_recovery_download(&start).await;
            let mut guard = state.lock().await;
            vault_flow::unlock_with_recovery_finish(&mut guard, start, download).await
        }
        Command::ChangePassword { current_password, new_password } => {
            require_new_password(new_password)?;
            let start = {
                let mut guard = state.lock().await;
                vault_flow::change_password_start(
                    &mut guard,
                    request_id,
                    current_password.expose_secret().as_bytes(),
                    new_password.expose_secret().as_bytes(),
                )
                .await?
            };
            let published = vault_flow::change_password_publish(&start).await;
            let mut guard = state.lock().await;
            match published {
                Ok(published) => {
                    vault_flow::change_password_finish(&mut guard, start, published).await
                }
                Err(error) => Err(error),
            }
        }
        Command::RegenerateRecoveryKeys { password } => {
            let mut guard = state.lock().await;
            vault_flow::regenerate_recovery(
                &mut guard,
                request_id,
                password.expose_secret().as_bytes(),
            )
            .await
        }
        Command::ConfirmRecoveryKeysSaved => {
            let mut guard = state.lock().await;
            vault_flow::confirm_recovery_keys(&mut guard, request_id).await
        }
        Command::AcknowledgeRecoveryKeys => {
            let mut guard = state.lock().await;
            vault_flow::acknowledge_recovery_keys(&mut guard, request_id).await
        }
        Command::RotateVaultKey { password } => {
            let resume = {
                let mut guard = state.lock().await;
                vault_flow::rotation_resume(&mut guard, request_id)?
            };
            if let Some(resume) = &resume {
                let mut guard = state.lock().await;
                if vault_flow::rotation_resume_needs_unlock(&guard, resume) {
                    vault_flow::unlock(&mut guard, password.expose_secret().as_bytes()).await?;
                }
            }
            let search = {
                let mut guard = state.lock().await;
                vault_flow::rotate_search(&mut guard).await?
            };
            let discovered =
                vault_flow::rotate_discover(search, password.expose_secret().as_bytes()).await?;
            let start = {
                let mut guard = state.lock().await;
                let (journal_id, resume_state, resume_lookups) = match &resume {
                    Some(resume) => (
                        resume.request_id,
                        Some(resume.persisted.as_str()),
                        resume.lookups.as_slice(),
                    ),
                    None => (request_id, None, &[][..]),
                };
                vault_flow::rotate_prepare(
                    &mut guard,
                    journal_id,
                    discovered,
                    resume_state,
                    resume_lookups,
                )
                .await?
            };
            let run =
                match vault_flow::rotate_run(&start, password.expose_secret().as_bytes()).await {
                    Ok(run) => run,
                    Err(error) => {
                        let mut guard = state.lock().await;
                        vault_flow::rotate_abort(&mut guard);
                        return Err(error);
                    }
                };
            let mut guard = state.lock().await;
            vault_flow::rotate_finish(&mut guard, start, run).await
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
            let mut guard = state.lock().await;
            files::create_folder(&mut guard, *parent_id, name.clone()).await
        }
        Command::Rename { node_id, new_name } => {
            let mut guard = state.lock().await;
            files::rename(&mut guard, *node_id, new_name.clone()).await
        }
        Command::Move { node_id, new_parent_id } => {
            let mut guard = state.lock().await;
            files::move_node(&mut guard, *node_id, *new_parent_id).await
        }
        Command::Delete { node_id } => {
            let mut guard = state.lock().await;
            files::delete(&mut guard, request_id, *node_id, cancel).await
        }
        Command::SetEncryptionDefault { mode } => {
            let mut guard = state.lock().await;
            files::set_encryption_default(&mut guard, *mode).await
        }
        Command::CancelOperation { target_request_id } => {
            let guard = state.lock().await;
            guard.operations.cancel(*target_request_id)?;
            Ok(CommandResult::OperationCancelled { target_request_id: *target_request_id })
        }
        Command::LabelOperation { request_id, label } => {
            let guard = state.lock().await;
            guard.operations.label(*request_id, label.clone())?;
            Ok(CommandResult::OperationLabeled { request_id: *request_id })
        }
    }
}

fn require_new_password(password: &protocol::SecretString) -> Result<(), AppError> {
    if password.is_empty() {
        return Err(AppError::PasswordRequired);
    }
    Ok(())
}
