use std::sync::Arc;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    point, px, size, AppContext as _, Bounds, TestAppContext, WindowBounds, WindowOptions,
};
use unifs_protocol::{
    AccountList, AccountSummary, CommandResult, ErrorCode, ErrorContext, ErrorDto, GlobalEvent,
    ProtocolError, QueryReply, QueryResult, RecoveryKeySet, RequestEvent, SecretString,
    SessionState, SessionStateReport, SyncState, SyncStateChanged, UnlockMethod,
};
use unifs_types::{
    AccountId, AccountRole, AccountStatus, EncryptionMode, EnvelopeRevision, ErrorKind, ProviderId,
    VaultId, VaultRevision,
};

use crate::ports::UiPorts;
use crate::shell::Workspace;
use crate::testing::{FakeClock, FakeCore, FakeDialogs, FakeIdentifiers};

fn account() -> AccountSummary {
    AccountSummary {
        account_id: AccountId::parse_str("11111111-1111-4111-8111-111111111111").expect("account"),
        provider: ProviderId::Gdrive,
        display_identifier: "person@example.com".to_owned(),
        status: AccountStatus::Active,
        role: AccountRole::Master,
        total_capacity_bytes: Some(1),
        used_capacity_bytes: Some(0),
    }
}

fn ports() -> UiPorts {
    UiPorts::new(
        Arc::new(FakeIdentifiers::sequence()),
        Arc::new(FakeDialogs::new()),
        Arc::new(FakeClock::new(1_000)),
    )
}

fn script_boot(core: &FakeCore, session: SessionState, accounts: Vec<AccountSummary>) {
    core.script_query(QueryReply::Ok(QueryResult::SessionState(SessionStateReport {
        state: session,
    })));
    core.script_query(QueryReply::Ok(QueryResult::Accounts(AccountList { accounts })));
}

fn recovery_keys() -> RecoveryKeySet {
    RecoveryKeySet::new([
        SecretString::new("key-one"),
        SecretString::new("key-two"),
        SecretString::new("key-three"),
        SecretString::new("key-four"),
        SecretString::new("key-five"),
    ])
}

fn script_settings(core: &FakeCore) {
    core.script_query(QueryReply::Ok(QueryResult::Settings(unifs_protocol::SettingsSnapshot {
        encryption_default: EncryptionMode::Plain,
        password_at_launch: false,
    })));
}

fn open(
    cx: &mut TestAppContext,
    core: &FakeCore,
) -> (gpui_kit::AnyWindowHandle, gpui_kit::Entity<Workspace>) {
    open_with_ports(cx, core, ports())
}

fn open_with_ports(
    cx: &mut TestAppContext,
    core: &FakeCore,
    ports: UiPorts,
) -> (gpui_kit::AnyWindowHandle, gpui_kit::Entity<Workspace>) {
    cx.update(gpui_kit::init);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(0.), px(0.)),
            size(px(900.), px(700.)),
        ))),
        ..Default::default()
    };
    let core = core.handle();
    cx.update(|cx| {
        gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| Workspace::new(core, ports, window, cx))
        })
    })
    .expect("open test window")
}

fn wait_for_surface(
    cx: &mut TestAppContext,
    core: &FakeCore,
    handle: gpui_kit::AnyWindowHandle,
    id: &'static str,
) {
    for _ in 0..400 {
        cx.run_until_parked();
        core.pump();
        cx.run_until_parked();
        let found = cx
            .update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                window.try_find(id).is_some()
            })
            .expect("window");
        if found {
            return;
        }
    }
    panic!("boot surface {id} did not appear");
}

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
        assert!(window.try_find("boot-restore").is_some());
        assert!(window.try_find("boot-unlock").is_none());
    })
    .expect("window");
}

#[gpui_kit::test]
fn a_locked_vault_shows_the_unlock_gate(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::Locked, vec![account()]);
    let (handle, _view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "boot-unlock");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("boot-unlock").value(), Some("Unlock your vault"));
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
        assert_eq!(window.find("destination-title").value(), Some("Dashboard"));
    })
    .expect("window");
}

fn invalid_password() -> ErrorDto {
    ErrorDto::new(
        ErrorCode::new("app.vault.invalid_password").expect("code"),
        ErrorKind::UserActionRequired,
        ErrorContext::new(),
    )
}

fn vault_unlocked() -> CommandResult {
    CommandResult::VaultUnlocked {
        vault_id: VaultId::parse_str("33333333-3333-4333-8333-333333333333").expect("vault"),
        envelope_revision: EnvelopeRevision(1),
        method: UnlockMethod::Password,
        recovery_keys: None,
    }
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
    core.pump();
    assert_eq!(core.commands().len(), 1);
    assert_eq!(
        core.commands().first().map(|entry| entry.1.kind()),
        Some(unifs_protocol::CommandKind::ConnectAccount,)
    );
    assert_eq!(core.held_terminals(), 1);

    script_boot(&core, SessionState::NoVault, vec![account()]);
    core.release_terminal();
    wait_for_surface(cx, &core, handle, "boot-interrupted");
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
    core.pump();
    assert!(core.commands().is_empty());
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("setup-mismatch").value(), Some("The passwords do not match."));
    })
    .expect("window");
}

#[test]
fn the_menu_bar_offers_file_edit_view_and_help() {
    let menus = super::menus();
    let names: Vec<String> = menus.iter().map(|menu| menu.name.to_string()).collect();
    assert_eq!(names, ["File", "Edit", "View", "Help"]);
    assert_eq!(menus.first().map(|menu| menu.items.len()), Some(5));
    assert_eq!(menus.get(1).map(|menu| menu.items.len()), Some(1));
    assert_eq!(menus.get(2).map(|menu| menu.items.len()), Some(5));
}

#[gpui_kit::test]
fn the_sidebar_switches_between_destinations(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::Unlocked, vec![account()]);
    let (handle, _view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "destination-title");

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("0-1", cx);
    })
    .expect("window");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("destination-files").value(), Some("Files"));
    })
    .expect("window");
}

#[gpui_kit::test]
fn the_status_bar_shows_time_since_the_last_sync(cx: &mut TestAppContext) {
    let clock = Arc::new(FakeClock::new(1_000));
    let ports = UiPorts::new(
        Arc::new(FakeIdentifiers::sequence()),
        Arc::new(FakeDialogs::new()),
        clock.clone(),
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
    core.pump();
    cx.run_until_parked();
    assert_eq!(core.commands().len(), 1);
    assert_eq!(
        core.commands().first().map(|entry| entry.1.kind()),
        Some(unifs_protocol::CommandKind::CreateVault)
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
    core.pump();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("recovery-confirm").is_none());
        assert!(window.try_find("destination-title").is_some());
    })
    .expect("window");
}
