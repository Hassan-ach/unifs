use super::prelude::*;
use super::{Destination, Workspace};

impl Workspace {
    pub(crate) fn start_events(&mut self, cx: &mut Context<Self>) {
        let mut core = self.bus.handle();
        let mut events = core.event_receiver().clone();
        let task = cx.spawn(async move |this, cx| loop {
            match events.recv().await {
                Ok(event) => {
                    let _ = this.update(cx, |this, cx| {
                        this.apply_global_event(event, cx);
                    });
                }
                Err(_) => {
                    let closed = events.is_closed();
                    let _ = this.update(cx, |this, cx| {
                        if closed {
                            this.mark_events_closed(cx);
                        } else {
                            this.recover_from_overflow(cx);
                        }
                    });
                    if closed {
                        break;
                    }
                }
            }
        });
        self.push_task(task);
    }

    fn apply_account_status(
        &mut self,
        payload: protocol::AccountStatusChanged,
        cx: &mut Context<Self>,
    ) {
        if let Some(accounts) = self.boot.accounts() {
            let mut found = false;
            let updated: Vec<_> = accounts
                .iter()
                .cloned()
                .map(|mut account| {
                    if account.account_id == payload.account_id {
                        found = true;
                        account.status = payload.status;
                        account.role = payload.role;
                    }
                    account
                })
                .collect();
            if found {
                self.boot.set_accounts(updated);
                return;
            }
        }
        self.list_accounts(cx);
    }

    fn list_accounts(&mut self, cx: &mut Context<Self>) {
        let bus = self.bus.clone();
        let generation = self.data_generation;
        let task = cx.spawn(async move |this, cx| {
            let reply = boot::query(&bus, Query::ListAccounts).await;
            let _ = this.update(cx, |this, cx| {
                if generation != this.data_generation {
                    return;
                }
                if let Ok(QueryResult::Accounts(list)) = reply {
                    this.boot.set_accounts(list.accounts);
                }
                cx.notify();
            });
        });
        self.push_task(task);
    }

    pub(crate) fn apply_global_event(&mut self, event: GlobalEvent, cx: &mut Context<Self>) {
        match event {
            GlobalEvent::VaultUnlocked(payload) => {
                self.next_data_generation();
                self.session_vault = Some(payload.vault_id);
                self.recovery_unlock = None;
                self.boot.set_session(protocol::SessionState::Unlocked);
                self.focus_workspace(cx);
                self.load_dashboard(cx);
            }
            GlobalEvent::VaultLocked => {
                self.next_data_generation();
                self.boot.set_session(protocol::SessionState::Locked);
                self.clear_unlock_input(cx);
                self.focus_unlock_input(cx);
                self.unlock.field_error = None;
                self.unlock.failure = None;
                self.recovery = None;
                self.create = None;
                self.recovery_unlock = None;
                self.move_picker = None;
                self.mutation = None;
                self.security = Security::default();
                self.close_recovery_dialog(cx);
                self.destination = Destination::Drive;
            }
            GlobalEvent::SyncStateChanged(payload) => {
                if let Ok(now) = self.ports.clock().now() {
                    self.sync.observe(
                        payload.state,
                        payload.last_synced_revision,
                        payload.pending_local_changes,
                        now,
                    );
                }
            }
            GlobalEvent::RecoveryStatusChanged(payload) => {
                self.recovery_present = Some((payload.copies_present, payload.copies_total));
            }
            GlobalEvent::AccountStatusChanged(payload) => {
                self.apply_account_status(payload, cx);
                return;
            }
            GlobalEvent::FileFlagged(payload) => {
                self.dashboard.flag(payload.file_id, payload.reason);
            }
            GlobalEvent::OperationProgress(payload) => {
                self.observe_progress(payload.request_id, payload.progress);
            }
        }
        cx.notify();
    }
}
