//! One close and quit policy for every entry point.
//!
//! Native window close, the Quit action, and the Linux title-bar button all
//! call `request_close`. Work that would be lost is named before the window
//! closes, and programmatic cleanup drops UI-owned key and password copies.

use super::prelude::*;
use super::Workspace;

/// Something that makes an immediate close lossy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CloseBlocker {
    /// A command that changes state is still pending or running.
    ActiveOperation,
    /// Recovery keys are on screen and have not been saved.
    RecoveryKeys,
}

/// The warning sentence for a non-empty blocker list.
pub(crate) fn close_message(blockers: &[CloseBlocker]) -> &'static str {
    match (blockers.contains(&CloseBlocker::ActiveOperation), blockers.contains(&CloseBlocker::RecoveryKeys)) {
        (true, true) => {
            "An operation is still running and the recovery keys on screen are not saved. Closing stops the operation and discards the keys."
        }
        (true, false) => "An operation is still running. Closing now stops it.",
        (false, true) => {
            "The recovery keys on screen have not been saved. Closing discards them; they will not be shown again."
        }
        (false, false) => "",
    }
}

fn is_side_effecting(kind: CommandKind) -> bool {
    !matches!(kind, CommandKind::CancelOperation)
}

fn is_side_effecting_remote(kind: protocol::OperationKind) -> bool {
    !matches!(kind, protocol::OperationKind::CancelOperation)
}

impl Workspace {
    /// Every reason an immediate close would lose work.
    pub(crate) fn close_blockers(&self) -> Vec<CloseBlocker> {
        let mut blockers = Vec::new();
        let local_active = self
            .operations
            .iter()
            .any(|operation| operation.is_active() && is_side_effecting(operation.kind));
        let remote_active = self.remote_operations.iter().any(|operation| {
            matches!(
                operation.state,
                protocol::OperationState::Pending | protocol::OperationState::Running
            ) && is_side_effecting_remote(operation.kind)
        });
        if local_active || remote_active {
            blockers.push(CloseBlocker::ActiveOperation);
        }
        if self.recovery.is_some() || self.recovery_dialog_open {
            blockers.push(CloseBlocker::RecoveryKeys);
        }
        blockers
    }

    /// Decide whether the window may close now. Returns false after opening
    /// the warning; the caller must not close the window in that case.
    pub(crate) fn request_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let blockers = self.close_blockers();
        if !blockers.is_empty() {
            self.open_close_warning(window, cx, &blockers);
            return false;
        }
        self.drop_ui_key_copies(cx);
        true
    }

    /// The Quit action goes through the same policy as the window close.
    pub(crate) fn request_quit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.request_close(window, cx) {
            cx.quit();
        }
    }

    fn open_close_warning(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        blockers: &[CloseBlocker],
    ) {
        if self.close_warning_open {
            return;
        }
        self.close_warning_open = true;
        let message = close_message(blockers);
        let this = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, _, _| {
            let keep = Button::new("close-cancel").outline().label("Keep working").on_click({
                let this = this.clone();
                move |_, _, cx| {
                    let _ = this.update(cx, |this, cx| this.dismiss_close_warning(cx));
                }
            });
            let close = Button::new("close-anyway").danger().label("Close anyway").on_click({
                let this = this.clone();
                move |_, window, cx| {
                    let _ = this.update(cx, |this, cx| this.close_now(window, cx));
                }
            });
            dialog
                .title("Close Unifs?")
                .overlay_closable(false)
                .keyboard(false)
                .close_button(false)
                .child(Alert::warning("close-warning", message))
                .footer(
                    gpui_kit::component::dialog::DialogFooter::new()
                        .gap_2()
                        .child(keep)
                        .child(close),
                )
        });
    }

    fn dismiss_close_warning(&mut self, cx: &mut Context<Self>) {
        self.close_warning_open = false;
        let window_handle = self.window_handle;
        let _ = cx.update_window(window_handle, |_, window, cx| {
            window.close_dialog(cx);
        });
    }

    fn close_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_warning_open = false;
        self.drop_ui_key_copies(cx);
        window.close_dialog(cx);
        cx.quit();
    }

    /// Drop UI-owned recovery and password copies. The key wrapper zeroizes on
    /// drop; this only makes sure the UI stops holding them.
    pub(crate) fn drop_ui_key_copies(&mut self, cx: &mut Context<Self>) {
        self.recovery = None;
        self.close_recovery_dialog(cx);
        self.create = None;
        self.upload = None;
        self.connect_request = None;
        self.recovery_unlock = None;
        self.security.form = None;
        self.security.generation = self.security.generation.wrapping_add(1);
        self.clear_unlock_input(cx);
    }
}
