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
                    if events.is_closed() {
                        break;
                    }
                    let _ = this.update(cx, |this, cx| {
                        this.start_boot(cx);
                    });
                }
            }
        });
        self.tasks.push(task);
    }

    pub(crate) fn apply_global_event(&mut self, event: GlobalEvent, cx: &mut Context<Self>) {
        match event {
            GlobalEvent::VaultUnlocked(payload) => {
                self.session_vault = Some(payload.vault_id);
                self.recovery_unlock = None;
                self.boot.set_session(unifs_protocol::SessionState::Unlocked);
                self.load_dashboard(cx);
            }
            GlobalEvent::VaultLocked => {
                self.boot.set_session(unifs_protocol::SessionState::Locked);
                self.unlock_clear_pending = true;
                self.unlock_focus_pending = true;
                self.unlock.field_error = None;
                self.unlock.failure = None;
                self.recovery = None;
                self.create = None;
                self.recovery_unlock = None;
                self.recovery_dialog_open = false;
                self.destination = Destination::Dashboard;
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
            GlobalEvent::AccountStatusChanged(_) => {
                self.start_boot(cx);
                return;
            }
            GlobalEvent::FileFlagged(payload) => {
                self.dashboard.flag(payload.file_id, payload.reason);
            }
            GlobalEvent::OperationProgress(_) => {}
        }
        cx.notify();
    }
}
