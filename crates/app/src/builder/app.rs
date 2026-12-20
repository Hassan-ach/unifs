use std::sync::Arc;

use tokio::runtime::Runtime;
use tokio::sync::watch;
use tokio::task::JoinHandle;

use protocol::CoreHandle;

use crate::error::AppError;
use crate::state::CoreState;

pub struct UnifsApp {
    pub(super) runtime: Option<Runtime>,
    pub(super) handle: CoreHandle,
    pub(super) state: Arc<tokio::sync::Mutex<CoreState>>,
    pub(super) shutdown: watch::Sender<bool>,
    pub(super) service: JoinHandle<()>,
    pub(super) sync: JoinHandle<()>,
}

impl UnifsApp {
    pub fn handle(&self) -> CoreHandle {
        self.handle.clone()
    }

    pub fn protocol_version(&self) -> protocol::ProtocolVersion {
        self.handle.protocol_version()
    }

    pub async fn recover_interrupted(&self) -> Result<crate::RecoveryReport, AppError> {
        let report = {
            let mut state = self.state.lock().await;
            crate::recovery::recover_interrupted(&mut state).await
        };
        crate::maintenance::run(&self.state).await;
        crate::maintenance::run_deletes(&self.state).await;
        crate::maintenance::prune(&self.state).await;
        report
    }

    pub async fn resume_password_change(
        &self,
        current: &protocol::SecretString,
        new: &protocol::SecretString,
    ) -> Result<protocol::CommandResult, AppError> {
        let mut state = self.state.lock().await;
        let (request_id, _, _) = state
            .pending_key_journal(db::JournalKind::PasswordChange)?
            .ok_or(AppError::OperationNotFound)?;
        crate::vault_flow::change_password(
            &mut state,
            request_id,
            current.expose_secret().as_bytes(),
            new.expose_secret().as_bytes(),
        )
        .await
    }

    pub async fn rollback_recovery_replacement(&self) -> Result<(), AppError> {
        let mut state = self.state.lock().await;
        let Some((request_id, journal_state, lookups, _)) =
            state.pending_key_journal_full(db::JournalKind::RecoverySetReplacement)?
        else {
            return Err(AppError::OperationNotFound);
        };
        if journal_state != "new_copies_uploaded" {
            return Err(AppError::OperationInProgress);
        }
        let store = crate::commit::load_store(&mut state).await?;
        for lookup in lookups {
            if let Some(object) = store.find_recovery(&lookup).await? {
                store.delete(&object).await?;
            }
        }
        let entry = state.db.journal_entry(request_id)?.ok_or(AppError::OperationNotFound)?;
        let now = state.clock.now()?;
        let at = if now.unix_ms < entry.updated_at.unix_ms { entry.updated_at } else { now };
        state.db.mark_journal_failed(request_id, at)?;
        Ok(())
    }

    pub async fn scan_orphans(&self) -> Result<sync::OrphanPlan, AppError> {
        let mut state = self.state.lock().await;
        let mut listed = Vec::new();
        for account_id in state.accounts.keys().copied().collect::<Vec<_>>() {
            if let Ok(provider) = state.provider(account_id) {
                let location =
                    state.ensure_location(account_id, provider_api::LocationKind::Data).await?;
                let cancel = provider_api::CancelFlag::new();
                let mut token = None;
                loop {
                    let page = provider
                        .list_page(
                            &location,
                            &provider_api::PageRequest { page_size: 1000, page_token: token },
                            &cancel,
                        )
                        .await?;
                    listed.extend(page.items);
                    token = page.next_token;
                    if token.is_none() {
                        break;
                    }
                }
            }
        }
        let referenced =
            state.db.projection()?.parts.into_iter().map(|part| part.provider_object_id).collect();
        Ok(sync::plan_orphan_scan(
            &listed,
            &referenced,
            state.clock.now()?,
            state.config.orphan_safety_window(),
        ))
    }

    pub async fn backup_behind(&self) -> bool {
        self.state.lock().await.backup_behind
    }

    pub async fn resume_rotation(
        &self,
        password: &protocol::SecretString,
    ) -> Result<protocol::CommandResult, AppError> {
        let mut state = self.state.lock().await;
        let request_id = types::RequestId::from_uuid(crate::ids::new_uuid(&mut state.rng)?);
        let resume = crate::vault_flow::rotation_resume(&mut state, request_id)?
            .ok_or(AppError::OperationNotFound)?;
        crate::vault_flow::rotate_resume(&mut state, resume, password.expose_secret().as_bytes())
            .await
    }

    pub fn shutdown(&mut self) {
        let _ = self.shutdown.send(true);
        self.service.abort();
        self.sync.abort();
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}

impl Drop for UnifsApp {
    fn drop(&mut self) {
        self.shutdown();
    }
}
