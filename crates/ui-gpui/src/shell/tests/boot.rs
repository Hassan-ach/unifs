use super::*;
use crate::shell::Destination;

#[gpui_kit::test]
fn a_vault_less_install_shows_the_first_use_welcome(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::NoVault, Vec::new());
    let (handle, _view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "boot-first-use");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("boot-first-use").value(), Some("Welcome to Unifs"));
        assert!(window.try_find("boot-connect").is_some());
    })
    .expect("window");
}
#[gpui_kit::test]
fn connected_accounts_without_a_vault_report_interrupted_onboarding(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::NoVault, vec![account()]);
    let (handle, _view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "boot-interrupted");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("boot-interrupted").value(), Some("Finish setting up your vault"));
        assert!(window.try_find("boot-create").is_some());
        assert!(
            window.try_find("boot-restore").is_none(),
            "inert restore action must not be offered"
        );
        assert!(window.try_find("boot-unlock").is_none());
    })
    .expect("window");
}
#[gpui_kit::test]
fn interrupted_onboarding_offers_reconnect_and_removal(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::NoVault, vec![account()]);
    let (handle, _view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "boot-interrupted");
    let account_id = account().account_id;

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(format!("boot-reconnect-{account_id}")).is_some());
        assert!(window.try_find(format!("boot-remove-{account_id}")).is_some());
        window.click(format!("boot-reconnect-{account_id}"), cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    cx.run_until_parked();
    match &core.commands().first().expect("reconnect command").1 {
        Command::ConnectAccount { provider, reconnect_account_id } => {
            assert_eq!(*provider, ProviderId::Gdrive);
            assert_eq!(*reconnect_account_id, Some(account_id));
        }
        other => panic!("unexpected command {other:?}"),
    }

    cx.update_window(handle, |_, window, cx| {
        window.click(format!("boot-remove-{account_id}"), cx);
    })
    .expect("window");
    wait_for_surface(cx, &core, handle, "account-remove-input");
    assert_eq!(core.commands().len(), 1, "removal waits for the typed identifier");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("account-remove-input", cx);
        window.input("person@example.com", cx);
        window.click("account-remove-submit", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    cx.run_until_parked();
    match &core.commands().last().expect("remove command").1 {
        Command::RemoveAccount { account_id: removed } => assert_eq!(*removed, account_id),
        other => panic!("unexpected command {other:?}"),
    }
}
#[gpui_kit::test]
fn a_successful_boot_reconnect_clears_the_account_error(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::NoVault, vec![account()]);
    let (handle, view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "boot-interrupted");
    let account_id = account().account_id;

    core.script_command(vec![
        RequestEvent::Accepted,
        RequestEvent::Failed(ErrorDto::from_protocol_error(ProtocolError::CommandBusClosed)),
    ]);
    cx.update_window(handle, |_, window, cx| {
        window.click(format!("boot-reconnect-{account_id}"), cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    cx.run_until_parked();
    assert_eq!(core.commands().len(), 1, "reconnect command was submitted");
    assert!(cx.update(|cx| view.read(cx).accounts_failure.is_some()));

    script_boot(&core, SessionState::NoVault, vec![account()]);
    cx.update(|cx| view.update(cx, |view, cx| view.start_boot(cx)));
    for _ in 0..4 {
        cx.run_until_parked();
        core.pump();
        cx.run_until_parked();
    }
    assert!(cx.update(|cx| view.read(cx).accounts_failure.is_none()));
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("boot-interrupted").is_some());
    })
    .expect("window");
}
#[gpui_kit::test]
fn a_locked_vault_shows_the_unlock_gate_with_reconnect(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::Locked, vec![account()]);
    let (handle, _view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "boot-unlock");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("boot-unlock").value(), Some("Unlock your vault"));
        assert!(window.try_find(format!("boot-reconnect-{}", account().account_id)).is_some());
    })
    .expect("window");
}
#[gpui_kit::test]
fn a_locked_vault_hides_actions_the_core_cannot_serve(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    let mut disconnected = account();
    disconnected.status = AccountStatus::Disconnected;
    let account_id = disconnected.account_id;
    script_boot(&core, SessionState::Locked, vec![disconnected]);
    let (handle, _view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "boot-unlock");

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(format!("boot-reconnect-{account_id}")).is_none());
        assert!(window.try_find(format!("boot-remove-{account_id}")).is_none());
    })
    .expect("window");
}
#[gpui_kit::test]
fn an_unlocked_session_enters_the_workspace_with_no_unlock_event(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::Unlocked, vec![account()]);
    let (handle, _view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "destination-title");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("destination-title").value(), Some("Activity"));
    })
    .expect("window");
}
#[gpui_kit::test]
fn a_wrong_password_stays_beside_the_field(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::Locked, vec![account()]);
    let (handle, _view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "boot-unlock");

    core.script_command(vec![RequestEvent::Accepted, RequestEvent::Failed(invalid_password())]);
    cx.update_window(handle, |_, window, cx| {
        window.click("unlock-password", cx);
        window.input("wrong password", cx);
        window.click("unlock-submit", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("unlock-field-error").value(),
            Some("That password is not correct.")
        );
        assert!(window.try_find("boot-unlock").is_some());
        assert_ne!(window.find("unlock-submit").disabled(), Some(true));
    })
    .expect("window");
}
#[gpui_kit::test]
fn a_recovery_key_unlock_requires_a_matching_new_password(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::Locked, vec![account()]);
    let (handle, _view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "boot-unlock");
    cx.update_window(handle, |_, window, cx| {
        window.click("unlock-recovery", cx);
    })
    .expect("window");
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("unlock-recovery-key", cx);
        window.input("key-one", cx);
        window.click("unlock-recovery-password", cx);
        window.input("new horse", cx);
        window.click("unlock-recovery-confirm", cx);
        window.input("different horse", cx);
        window.click("unlock-recovery-submit", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    assert!(core.commands().is_empty());
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("unlock-recovery-mismatch").value(),
            Some("The new passwords do not match.")
        );
    })
    .expect("window");
}
#[gpui_kit::test]
fn an_invalid_recovery_key_stays_beside_the_field(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::Locked, vec![account()]);
    let (handle, _view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "boot-unlock");
    cx.update_window(handle, |_, window, cx| {
        window.click("unlock-recovery", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.script_command(vec![RequestEvent::Accepted, RequestEvent::Failed(invalid_recovery_key())]);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("unlock-recovery-key", cx);
        window.input("not-a-key", cx);
        window.click("unlock-recovery-password", cx);
        window.input("new horse", cx);
        window.click("unlock-recovery-confirm", cx);
        window.input("new horse", cx);
        window.click("unlock-recovery-submit", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    cx.run_until_parked();
    assert_eq!(
        core.commands().first().map(|entry| entry.1.kind()),
        Some(protocol::CommandKind::UnlockWithRecoveryKey)
    );
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("unlock-recovery-key-error").value(),
            Some("That recovery key is not valid. Check it and try again.")
        );
        assert!(window.try_find("boot-unlock-recovery").is_some());
        assert_ne!(window.find("unlock-recovery-submit").disabled(), Some(true));
    })
    .expect("window");
}
#[gpui_kit::test]
fn unlocking_with_a_recovery_key_opens_the_replacement_keys(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::Locked, vec![account()]);
    let (handle, _view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "boot-unlock");
    cx.update_window(handle, |_, window, cx| {
        window.click("unlock-recovery", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.script_command(vec![
        RequestEvent::Accepted,
        RequestEvent::Completed(CommandResult::VaultUnlocked {
            vault_id: VaultId::parse_str("33333333-3333-4333-8333-333333333333").expect("vault"),
            envelope_revision: EnvelopeRevision(2),
            method: UnlockMethod::RecoveryKey,
            recovery_keys: Some(recovery_keys()),
        }),
    ]);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("unlock-recovery-key", cx);
        window.input("key-one", cx);
        window.click("unlock-recovery-password", cx);
        window.input("new horse", cx);
        window.click("unlock-recovery-confirm", cx);
        window.input("new horse", cx);
        window.click("unlock-recovery-submit", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    cx.run_until_parked();
    assert_eq!(
        core.commands().first().map(|entry| entry.1.kind()),
        Some(protocol::CommandKind::UnlockWithRecoveryKey)
    );
    wait_for_surface(cx, &core, handle, "recovery-confirm");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("destination-title").is_some());
    })
    .expect("window");

    core.script_command(vec![
        RequestEvent::Accepted,
        RequestEvent::Completed(CommandResult::RecoveryKeysConfirmed),
    ]);
    cx.update_window(handle, |_, window, cx| {
        window.click("recovery-confirm", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("recovery-confirm").is_none());
        assert!(window.try_find("destination-title").is_some());
    })
    .expect("window");
}
#[gpui_kit::test]
fn entering_the_password_commits_the_unlock_and_reaches_the_workspace(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::Locked, vec![account()]);
    let (handle, _view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "boot-unlock");

    core.script_command(vec![RequestEvent::Accepted, RequestEvent::Completed(vault_unlocked())]);
    cx.update_window(handle, |_, window, cx| {
        window.click("unlock-password", cx);
        window.input("correct horse", cx);
        window.press("enter", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    cx.run_until_parked();
    wait_for_surface(cx, &core, handle, "destination-title");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("boot-unlock").is_none());
    })
    .expect("window");
}
#[gpui_kit::test]
fn unlocking_with_an_empty_password_submits_nothing(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::Locked, vec![account()]);
    let (handle, _view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "boot-unlock");
    cx.update_window(handle, |_, window, cx| {
        window.click("unlock-submit", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    assert!(core.commands().is_empty());
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("unlock-empty").value(), Some("Enter your password."));
    })
    .expect("window");
}
#[gpui_kit::test]
fn a_failed_boot_query_shows_retry_and_recovers(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    core.script_query(QueryReply::Failed(ErrorDto::from_protocol_error(
        ProtocolError::QueryBusClosed,
    )));
    let (handle, _view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "boot-retry");
    script_boot(&core, SessionState::NoVault, Vec::new());
    cx.update_window(handle, |_, window, cx| {
        window.click("boot-retry", cx);
    })
    .expect("window");
    wait_for_surface(cx, &core, handle, "boot-first-use");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("boot-error").is_none());
    })
    .expect("window");
}
#[gpui_kit::test]
fn connecting_an_account_disables_the_action_and_routes_to_the_choice(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::NoVault, Vec::new());
    let (handle, _view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "boot-first-use");

    core.script_command_partial(vec![
        RequestEvent::Accepted,
        RequestEvent::Completed(CommandResult::AccountConnected { account: account() }),
    ]);
    cx.update_window(handle, |_, window, cx| {
        window.click("boot-connect", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    cx.run_until_parked();
    assert_eq!(core.commands().len(), 1, "the connect action was submitted");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
    })
    .expect("window");

    cx.update_window(handle, |_, window, cx| {
        window.click("boot-connect", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    assert_eq!(core.commands().len(), 1);
    assert_eq!(
        core.commands().first().map(|entry| entry.1.kind()),
        Some(protocol::CommandKind::ConnectAccount,)
    );
    assert_eq!(core.held_terminals(), 1);

    script_boot(&core, SessionState::NoVault, vec![account()]);
    core.release_terminal();
    wait_for_surface(cx, &core, handle, "boot-interrupted");
}
#[gpui_kit::test]
fn a_local_profile_connect_submits_the_local_provider(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::NoVault, Vec::new());
    let (handle, _view) = open_with_ports(cx, &core, ports_with_provider(ProviderId::Local));
    wait_for_surface(cx, &core, handle, "boot-first-use");

    cx.update_window(handle, |_, window, cx| {
        window.click("boot-connect", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    cx.run_until_parked();

    match &core.commands().first().expect("connect command").1 {
        Command::ConnectAccount { provider, reconnect_account_id } => {
            assert_eq!(*provider, ProviderId::Local);
            assert_eq!(*reconnect_account_id, None);
        }
        other => panic!("unexpected command {other:?}"),
    }
}
#[gpui_kit::test]
fn a_local_profile_connect_more_submits_the_local_provider(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::Unlocked, vec![account()]);
    let (handle, _view) = open_with_ports(cx, &core, ports_with_provider(ProviderId::Local));
    wait_for_surface(cx, &core, handle, "destination-title");
    cx.update_window(handle, |_, window, cx| {
        window.click("0-2", cx);
    })
    .expect("window");
    wait_for_surface(cx, &core, handle, "accounts-title");
    cx.update_window(handle, |_, window, cx| {
        window.click("accounts-connect", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();

    match &core.commands().last().expect("connect command").1 {
        Command::ConnectAccount { provider, reconnect_account_id } => {
            assert_eq!(*provider, ProviderId::Local);
            assert_eq!(*reconnect_account_id, None);
        }
        other => panic!("unexpected command {other:?}"),
    }
}
#[gpui_kit::test]
fn a_failed_connect_shows_the_catalog_message_and_re_enables_the_action(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::NoVault, Vec::new());
    let (handle, view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "boot-first-use");

    core.script_command(vec![
        RequestEvent::Accepted,
        RequestEvent::Failed(ErrorDto::from_protocol_error(ProtocolError::CommandBusClosed)),
    ]);
    cx.update_window(handle, |_, window, cx| {
        window.click("boot-connect", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    cx.run_until_parked();
    assert_eq!(core.commands().len(), 1, "the connect action was submitted");
    let failure =
        cx.update(|cx| view.read(cx).onboarding_failure().map(|failure| failure.message()));
    assert_eq!(failure, Some("The core stopped accepting commands. Restart the app."));
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_ne!(window.find("boot-connect").disabled(), Some(true));
    })
    .expect("window");

    core.script_command(vec![RequestEvent::Accepted]);
    cx.update_window(handle, |_, window, cx| {
        window.click("boot-connect", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    assert_eq!(core.commands().len(), 2, "the action is available again");
}
#[gpui_kit::test]
fn a_password_mismatch_keeps_the_create_form_without_submitting(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::NoVault, vec![account()]);
    let (handle, _view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "boot-interrupted");

    cx.update_window(handle, |_, window, cx| {
        window.click("boot-create", cx);
    })
    .expect("window");
    cx.run_until_parked();
    script_settings(&core);
    core.pump();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("setup-password", cx);
        window.input("correct horse", cx);
        window.click("setup-confirm", cx);
        window.input("different horse", cx);
        window.click("setup-submit", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    assert!(core.commands().is_empty());
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("setup-mismatch").value(), Some("The passwords do not match."));
    })
    .expect("window");
}

#[gpui_kit::test]
fn a_fresh_device_with_an_existing_vault_can_unlock_by_password_or_recovery_key(
    cx: &mut TestAppContext,
) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::Locked, vec![account()]);
    let (handle, _view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "boot-unlock");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("boot-restore").is_none());
        assert!(window.try_find("unlock-submit").is_some());
        assert!(window.try_find("unlock-recovery").is_some());
        window.click("unlock-recovery", cx);
    })
    .expect("window");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("unlock-recovery-submit").is_some());
    })
    .expect("window");
}

#[gpui_kit::test]
fn a_welcome_screen_ignores_file_actions(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::NoVault, Vec::new());
    let (handle, view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "boot-first-use");

    cx.update_window(handle, |_, window, cx| {
        let focus = view.read(cx).focus_handle.clone();
        window.focus(&focus, cx);
        window.press("ctrl-shift-n", cx);
    })
    .expect("window");
    cx.run_until_parked();
    assert!(
        cx.update(|cx| view.read(cx).ui_state.destination() == Destination::Activity),
        "file actions must be gated by the boot surface"
    );
}

#[gpui_kit::test]
fn rendering_a_workspace_does_not_clear_the_unlock_password(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::Locked, vec![account()]);
    let (handle, view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "boot-unlock");

    cx.update_window(handle, |_, window, cx| {
        window.click("unlock-password", cx);
        window.input("correct horse", cx);
    })
    .expect("window");
    cx.update(|cx| {
        view.update(cx, |this, cx| this.apply_global_event(GlobalEvent::VaultLocked, cx));
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
        })
        .expect("window");
    });
    let value = cx.update(|cx| view.read(cx).unlock.password.read(cx).value().to_string());
    assert_eq!(value, "", "the lock event must clear the password without relying on render");
}

#[gpui_kit::test]
fn rendering_a_workspace_does_not_open_the_recovery_dialog(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::Unlocked, vec![account()]);
    let (handle, view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "destination-title");

    // Simulate the state an event handler would set, without running that handler.
    cx.update(|cx| {
        view.update(cx, |this, _| {
            this.recovery = Some(crate::recovery_keys::RecoveryKeys::new(recovery_keys()));
        });
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                window.try_find("recovery-confirm").is_none(),
                "render must not open the recovery dialog"
            );
        })
        .expect("window");
    });
}

fn cancelled_connect_error() -> ErrorDto {
    ErrorDto::new(
        ErrorCode::new("app.operation.cancelled").expect("code"),
        ErrorKind::UserActionRequired,
        ErrorContext::new(),
    )
}

#[gpui_kit::test]
fn the_first_use_connect_wait_can_be_cancelled(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::NoVault, Vec::new());
    let (handle, view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "boot-first-use");
    core.script_command_partial(vec![
        RequestEvent::Accepted,
        RequestEvent::Failed(cancelled_connect_error()),
    ]);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("boot-connect", cx);
    })
    .expect("window");
    wait_for_surface(cx, &core, handle, "boot-cancel-connect");
    let connect_id = core.commands().first().expect("connect command").0;
    core.script_command(vec![
        RequestEvent::Accepted,
        RequestEvent::Completed(CommandResult::OperationCancelled {
            target_request_id: connect_id,
        }),
    ]);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("boot-cancel-connect", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    cx.run_until_parked();
    match &core.commands().last().expect("cancel command").1 {
        Command::CancelOperation { target_request_id } => {
            assert_eq!(*target_request_id, connect_id);
        }
        other => panic!("unexpected command {other:?}"),
    }
    core.release_terminal();
    cx.run_until_parked();
    assert!(!cx.update(|cx| view.read(cx).onboarding.is_connecting()));
    assert_eq!(
        cx.update(|cx| view.read(cx).onboarding.notice()),
        Some("Connection cancelled. Try again.")
    );
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("onboarding-notice").value(),
            Some("Connection cancelled. Try again.")
        );
        assert!(window.try_find("boot-cancel-connect").is_none());
        assert_ne!(window.find("boot-connect").disabled(), Some(true));
        assert!(window.try_find("onboarding-error").is_none());
    })
    .expect("window");
}

#[gpui_kit::test]
fn the_interrupted_onboarding_reconnect_wait_can_be_cancelled(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::NoVault, vec![account()]);
    let (handle, view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "boot-interrupted");
    let account_id = account().account_id;
    core.script_command_partial(vec![
        RequestEvent::Accepted,
        RequestEvent::Failed(cancelled_connect_error()),
    ]);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click(format!("boot-reconnect-{account_id}"), cx);
    })
    .expect("window");
    wait_for_surface(cx, &core, handle, "boot-cancel-connect");
    let connect_id = core.commands().first().expect("connect command").0;
    core.script_command(vec![
        RequestEvent::Accepted,
        RequestEvent::Completed(CommandResult::OperationCancelled {
            target_request_id: connect_id,
        }),
    ]);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("boot-cancel-connect", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    cx.run_until_parked();
    match &core.commands().last().expect("cancel command").1 {
        Command::CancelOperation { target_request_id } => {
            assert_eq!(*target_request_id, connect_id);
        }
        other => panic!("unexpected command {other:?}"),
    }
    core.release_terminal();
    cx.run_until_parked();
    assert!(!cx.update(|cx| view.read(cx).onboarding.is_connecting()));
    assert_eq!(
        cx.update(|cx| view.read(cx).accounts_notice),
        Some("Connection cancelled. Try again.")
    );
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("onboarding-notice").value(),
            Some("Connection cancelled. Try again.")
        );
    })
    .expect("window");
}
