use super::*;
use crate::shell::close::CloseBlocker;
use crate::shell::transfers::{OperationState, UiOperation};
use protocol::CommandKind;
use types::{RequestId, Timestamp};

fn open_workspace(
    cx: &mut TestAppContext,
) -> (gpui_kit::AnyWindowHandle, gpui_kit::Entity<Workspace>) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::Unlocked, vec![account()]);
    script_dashboard(&core);
    let (handle, view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "activity-loaded");
    (handle, view)
}

#[gpui_kit::test]
fn an_idle_workspace_allows_close(cx: &mut TestAppContext) {
    let (handle, view) = open_workspace(cx);
    let allowed = cx
        .update_window(handle, |_, window, cx| {
            view.update(cx, |this, cx| this.request_close(window, cx))
        })
        .expect("window");
    assert!(allowed);
}

#[gpui_kit::test]
fn an_active_upload_blocks_close_and_explains_why(cx: &mut TestAppContext) {
    let (handle, view) = open_workspace(cx);
    let request_id = RequestId::parse_str("33333333-3333-4333-8333-333333333333").expect("id");
    cx.update(|cx| {
        view.update(cx, |this, _| {
            this.operations.push(UiOperation {
                request_id,
                kind: CommandKind::UploadFiles,
                label: "Upload 2 files".to_owned(),
                state: OperationState::Running,
                progress: None,
                started: Timestamp { unix_ms: 0 },
                failure: None,
            });
        });
    });
    let blockers = cx.update(|cx| view.read(cx).close_blockers());
    assert_eq!(blockers, vec![CloseBlocker::ActiveOperation]);
    let allowed = cx
        .update_window(handle, |_, window, cx| {
            view.update(cx, |this, cx| this.request_close(window, cx))
        })
        .expect("window");
    assert!(!allowed);
    assert!(cx.update(|cx| view.read(cx).close_warning_open));
    wait_for_surface(cx, &FakeCore::new(), handle, "close-cancel");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("close-anyway").is_some());
        assert!(window.try_find("close-cancel").is_some());
    })
    .expect("window");
}

#[gpui_kit::test]
fn unsaved_recovery_keys_block_close(cx: &mut TestAppContext) {
    let (handle, view) = open_workspace(cx);
    cx.update(|cx| {
        view.update(cx, |this, _| {
            this.recovery = Some(crate::recovery_keys::RecoveryKeys::new(recovery_keys()));
        });
    });
    let blockers = cx.update(|cx| view.read(cx).close_blockers());
    assert_eq!(blockers, vec![CloseBlocker::RecoveryKeys]);
    let allowed = cx
        .update_window(handle, |_, window, cx| {
            view.update(cx, |this, cx| this.request_close(window, cx))
        })
        .expect("window");
    assert!(!allowed);
    assert!(cx.update(|cx| view.read(cx).close_warning_open));
    for _ in 0..5 {
        cx.run_until_parked();
    }
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        eprintln!(
            "cancel={:?} warning={:?}",
            window.try_find("close-cancel").is_some(),
            window.try_find("close-warning").is_some()
        );
    })
    .expect("window");
    wait_for_surface(cx, &FakeCore::new(), handle, "close-cancel");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("close-anyway").is_some());
    })
    .expect("window");
}

#[gpui_kit::test]
fn programmatic_close_drops_key_copies_and_password_fields(cx: &mut TestAppContext) {
    let (handle, view) = open_workspace(cx);
    cx.update_window(handle, |_, window, cx| {
        view.update(cx, |this, cx| {
            this.unlock.password.update(cx, |state, cx| {
                state.set_value("secret-canary", window, cx);
            });
        });
    })
    .expect("window");
    cx.update(|cx| {
        view.update(cx, |this, cx| {
            this.recovery = Some(crate::recovery_keys::RecoveryKeys::new(recovery_keys()));
            this.create = Some(crate::onboarding::CreateVault::new(
                this.unlock.password.clone(),
                this.unlock.password.clone(),
                EncryptionMode::Encrypted,
            ));
            this.drop_ui_key_copies(cx);
            assert!(this.recovery.is_none());
            assert!(this.create.is_none());
            assert!(this.security.form.is_none());
            assert!(this.unlock.password.read(cx).value().is_empty());
        });
    });
    cx.update_window(handle, |_, window, cx| window.render_frame(cx)).expect("window");
}

#[gpui_kit::test]
fn the_quit_action_uses_the_same_warning_instead_of_quitting(cx: &mut TestAppContext) {
    let (handle, view) = open_workspace(cx);
    let request_id = RequestId::parse_str("55555555-5555-4555-8555-555555555555").expect("id");
    cx.update(|cx| {
        view.update(cx, |this, _| {
            this.operations.push(UiOperation {
                request_id,
                kind: CommandKind::Delete,
                label: "Delete".to_owned(),
                state: OperationState::Pending,
                progress: None,
                started: Timestamp { unix_ms: 0 },
                failure: None,
            });
        });
    });
    cx.update_window(handle, |_, window, cx| {
        window.dispatch_action(Box::new(crate::shell::Quit), cx);
    })
    .expect("window");
    wait_for_surface(cx, &FakeCore::new(), handle, "close-anyway");
    assert!(cx.update(|cx| view.read(cx).close_warning_open));
}

#[gpui_kit::test]
fn the_shell_renders_the_title_bar(cx: &mut TestAppContext) {
    let (handle, _view) = open_workspace(cx);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("title-bar").is_some());
        assert!(window.try_find("titlebar-title").is_some());
    })
    .expect("window");
}
