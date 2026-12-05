use super::*;
use crate::ports::EnvironmentInfo;

#[gpui_kit::test]
fn the_settings_screen_shows_session_info_and_sets_encryption(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::Unlocked, vec![account()]);
    script_dashboard(&core);
    let (handle, view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "destination-title");
    cx.update_window(handle, |_, window, cx| {
        window.click("0-4", cx);
    })
    .expect("window");
    wait_for_surface(cx, &core, handle, "settings-title");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("settings-session").value(), Some("State: Unlocked"));
        assert_eq!(window.find("settings-method").value(), Some("Unlock method: -"));
        assert!(window.try_find("settings-launch-note").is_some());
    })
    .expect("window");

    core.script_command(vec![
        RequestEvent::Accepted,
        RequestEvent::Completed(CommandResult::EncryptionDefaultSet {
            mode: EncryptionMode::Encrypted,
        }),
    ]);
    cx.update_window(handle, |_, window, cx| {
        window.click("settings-encryption-encrypted", cx);
    })
    .expect("window");
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("settings-save", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    cx.run_until_parked();
    assert_eq!(
        core.commands().last().map(|entry| entry.1.kind()),
        Some(protocol::CommandKind::SetEncryptionDefault)
    );
    let encryption = cx.update(|cx| view.read(cx).dashboard.encryption);
    assert_eq!(encryption, Some(EncryptionMode::Encrypted));
}
#[gpui_kit::test]
fn the_accounts_screen_lists_connects_and_disconnects(cx: &mut TestAppContext) {
    let mut secondary = account();
    secondary.role = AccountRole::Secondary;
    let account_id = secondary.account_id;
    let core = FakeCore::new();
    script_boot(&core, SessionState::Unlocked, vec![secondary]);
    let (handle, view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "destination-title");
    cx.update_window(handle, |_, window, cx| {
        window.click("0-2", cx);
    })
    .expect("window");
    wait_for_surface(cx, &core, handle, "accounts-title");
    assert_eq!(cx.update(|cx| view.read(cx).boot.accounts().map(|a| a.len())), Some(1));
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(format!("account-row-{account_id}")).is_some());
        window.click("accounts-connect", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    assert_eq!(
        core.commands().last().map(|entry| entry.1.kind()),
        Some(protocol::CommandKind::ConnectAccount)
    );

    core.script_command(vec![
        RequestEvent::Accepted,
        RequestEvent::Completed(CommandResult::AccountDisconnected { account_id }),
    ]);
    cx.update_window(handle, |_, window, cx| {
        window.click(format!("account-disconnect-{account_id}"), cx);
    })
    .expect("window");
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
    })
    .expect("window");
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.click("ok", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    assert_eq!(
        core.commands().last().map(|entry| entry.1.kind()),
        Some(protocol::CommandKind::DisconnectAccount)
    );
}
#[gpui_kit::test]
fn a_disconnected_account_can_be_removed_after_naming_it(cx: &mut TestAppContext) {
    let mut disconnected = account();
    disconnected.status = AccountStatus::Disconnected;
    let account_id = disconnected.account_id;
    let core = FakeCore::new();
    script_boot(&core, SessionState::Unlocked, vec![disconnected]);
    let (handle, _view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "destination-title");
    cx.update_window(handle, |_, window, cx| {
        window.click("0-2", cx);
    })
    .expect("window");
    wait_for_surface(cx, &core, handle, "accounts-title");
    cx.update_window(handle, |_, window, cx| {
        window.click(format!("account-remove-{account_id}"), cx);
    })
    .expect("window");
    wait_for_surface(cx, &core, handle, "account-remove-input");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("account-remove-input", cx);
        window.input("person@example.com", cx);
        window.click("account-remove-submit", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    assert_eq!(
        core.commands().last().map(|entry| entry.1.kind()),
        Some(protocol::CommandKind::RemoveAccount)
    );
}
#[gpui_kit::test]
fn an_active_master_is_removed_instead_of_disconnected(cx: &mut TestAppContext) {
    let master = account();
    let account_id = master.account_id;
    let core = FakeCore::new();
    script_boot(&core, SessionState::Unlocked, vec![master]);
    let (handle, _view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "destination-title");
    cx.update_window(handle, |_, window, cx| {
        window.click("0-2", cx);
    })
    .expect("window");
    wait_for_surface(cx, &core, handle, "accounts-title");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(format!("account-disconnect-{account_id}")).is_none());
        assert!(window.try_find(format!("account-remove-{account_id}")).is_some());
        window.click(format!("account-remove-{account_id}"), cx);
    })
    .expect("window");
    wait_for_surface(cx, &core, handle, "account-remove-master-warning");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("account-remove-input", cx);
        window.input("person@example.com", cx);
        window.click("account-remove-submit", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    assert_eq!(
        core.commands().last().map(|entry| entry.1.kind()),
        Some(protocol::CommandKind::RemoveAccount)
    );
}
#[gpui_kit::test]
fn the_status_bar_shows_time_since_the_last_sync(cx: &mut TestAppContext) {
    let clock = Arc::new(FakeClock::new(1_000));
    let ports = UiPorts::new(
        Arc::new(FakeIdentifiers::sequence()),
        Arc::new(FakeDialogs::new()),
        clock.clone(),
        ProviderId::Gdrive,
    );
    let core = FakeCore::new();
    script_boot(&core, SessionState::Unlocked, vec![account()]);
    let (handle, _view) = open_with_ports(cx, &core, ports);
    wait_for_surface(cx, &core, handle, "destination-title");

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("status-sync").value(), Some("Sync idle"));
    })
    .expect("window");

    core.send_event(GlobalEvent::SyncStateChanged(SyncStateChanged {
        state: SyncState::Idle,
        last_synced_revision: Some(VaultRevision(3)),
        pending_local_changes: 0,
    }));
    cx.run_until_parked();
    clock.advance(5_000);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("status-sync").value(), Some("Up to date · Synced 5 seconds ago"));
    })
    .expect("window");
}
#[gpui_kit::test]
fn creating_a_vault_shows_the_keys_and_requires_confirmation(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::NoVault, vec![account()]);
    let (handle, _view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "boot-interrupted");

    core.script_command(vec![
        RequestEvent::Accepted,
        RequestEvent::Completed(CommandResult::VaultCreated {
            vault_id: VaultId::parse_str("33333333-3333-4333-8333-333333333333").expect("vault"),
            encryption_default: EncryptionMode::Plain,
            recovery_keys: Some(recovery_keys()),
        }),
    ]);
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
        window.input("correct horse", cx);
        window.click("setup-submit", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    cx.run_until_parked();
    assert_eq!(core.commands().len(), 1);
    assert_eq!(
        core.commands().first().map(|entry| entry.1.kind()),
        Some(protocol::CommandKind::CreateVault)
    );

    wait_for_surface(cx, &core, handle, "recovery-confirm");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("destination-title").is_some());
    })
    .expect("window");

    core.script_command(vec![
        RequestEvent::Accepted,
        RequestEvent::Completed(CommandResult::RecoveryKeysAcknowledged),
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
fn removing_the_master_account_warns_and_requires_the_typed_identifier(cx: &mut TestAppContext) {
    let mut master = account();
    master.status = AccountStatus::Disconnected;
    assert_eq!(master.role, AccountRole::Master);
    let account_id = master.account_id;
    let core = FakeCore::new();
    script_boot(&core, SessionState::Unlocked, vec![master]);
    let (handle, _view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "destination-title");
    cx.update_window(handle, |_, window, cx| {
        window.click("0-2", cx);
    })
    .expect("window");
    wait_for_surface(cx, &core, handle, "accounts-title");
    cx.update_window(handle, |_, window, cx| {
        window.click(format!("account-remove-{account_id}"), cx);
    })
    .expect("window");
    wait_for_surface(cx, &core, handle, "account-remove-input");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("account-remove-master-warning").is_some());
        window.click("account-remove-input", cx);
        window.input("wrong@example.com", cx);
        window.click("account-remove-submit", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    assert!(core.commands().is_empty(), "a mismatched identifier must not remove the account");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("account-remove-error").is_some());
    })
    .expect("window");
}

#[gpui_kit::test]
fn settings_shows_environment_paths_and_copy_controls(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::Unlocked, vec![account()]);
    script_dashboard(&core);
    let environment = EnvironmentInfo::new(
        PathBuf::from("/tmp/unifs-config.toml"),
        PathBuf::from("/tmp/unifs-data"),
        PathBuf::from("/tmp/unifs-cache"),
        true,
    );
    let ports = ports().with_environment(environment);
    let (handle, _view) = open_with_ports(cx, &core, ports);
    wait_for_surface(cx, &core, handle, "activity-loaded");
    cx.update_window(handle, |_, window, cx| {
        window.click("0-4", cx);
    })
    .expect("window");
    wait_for_surface(cx, &core, handle, "settings-title");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("settings-env-config-path").value(),
            Some("Config: /tmp/unifs-config.toml")
        );
        assert_eq!(window.find("settings-env-data-path").value(), Some("Data: /tmp/unifs-data"));
        assert_eq!(window.find("settings-env-cache-path").value(), Some("Cache: /tmp/unifs-cache"));
        assert_eq!(
            window.find("settings-env-gdrive").value(),
            Some("Google Drive configured: yes")
        );
        assert!(window.try_find("settings-env-config-copy").is_some());
    })
    .expect("window");
}

#[gpui_kit::test]
fn the_accounts_connect_wait_can_be_cancelled(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::Unlocked, vec![account()]);
    script_dashboard(&core);
    let (handle, view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "activity-loaded");
    cx.update_window(handle, |_, window, cx| {
        window.click("0-2", cx);
    })
    .expect("window");
    wait_for_surface(cx, &core, handle, "accounts-title");
    core.script_command_partial(vec![
        RequestEvent::Accepted,
        RequestEvent::Failed(ErrorDto::new(
            ErrorCode::new("app.operation.cancelled").expect("code"),
            ErrorKind::UserActionRequired,
            ErrorContext::new(),
        )),
    ]);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("accounts-connect", cx);
    })
    .expect("window");
    wait_for_surface(cx, &core, handle, "accounts-cancel-connect");
    let connect_id = core.commands().first().expect("connect command").0;
    core.script_command(vec![
        RequestEvent::Accepted,
        RequestEvent::Completed(CommandResult::OperationCancelled {
            target_request_id: connect_id,
        }),
    ]);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("accounts-cancel-connect", cx);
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
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("accounts-notice").value(),
            Some("Connection cancelled. Try again.")
        );
        assert!(window.try_find("accounts-cancel-connect").is_none());
        assert_ne!(window.find("accounts-connect").disabled(), Some(true));
        assert!(window.try_find("accounts-error").is_none());
    })
    .expect("window");
}
