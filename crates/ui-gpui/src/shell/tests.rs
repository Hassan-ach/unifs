use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    point, px, size, AppContext as _, Bounds, TestAppContext, WindowBounds, WindowOptions,
};
use protocol::{
    AccountList, AccountSummary, AccountUsage, Command, CommandResult, ErrorCode, ErrorContext,
    ErrorDto, FileDetail, FlagReason, FolderListing, GlobalEvent, NodeSummary, Progress,
    ProgressUnit, ProtocolError, QueryReply, QueryResult, RecoveryKeySet, RecoveryStatusReport,
    RequestEvent, SecretString, SessionState, SessionStateReport, SettingsSnapshot,
    StorageStatsReport, SyncState, SyncStateChanged, UnlockMethod, VaultUnlockedEvent,
};
use types::{
    AccountId, AccountRole, AccountStatus, EncryptionMode, EnvelopeRevision, ErrorKind, KeyVersion,
    NodeId, NodeKind, NodeStatus, ProviderId, VaultId, VaultRevision,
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
    ports_with_provider(ProviderId::Gdrive)
}

fn ports_with_provider(provider: ProviderId) -> UiPorts {
    UiPorts::new(
        Arc::new(FakeIdentifiers::sequence()),
        Arc::new(FakeDialogs::new()),
        Arc::new(FakeClock::new(1_000)),
        provider,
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

fn node(node_id: NodeId, name: &str, kind: NodeKind) -> NodeSummary {
    NodeSummary {
        node_id,
        parent_id: Some(crate::files::root_id().expect("root")),
        kind,
        name: name.to_owned(),
        size_bytes: if kind == NodeKind::File { Some(2_048) } else { None },
        stored_size_bytes: if kind == NodeKind::File { Some(2_048) } else { None },
        encryption_mode: if kind == NodeKind::File {
            Some(EncryptionMode::Encrypted)
        } else {
            None
        },
        status: NodeStatus::Complete,
        part_count: if kind == NodeKind::File { 2 } else { 0 },
        has_thumbnail: false,
    }
}

fn script_settings(core: &FakeCore) {
    core.script_query(QueryReply::Ok(QueryResult::Settings(protocol::SettingsSnapshot {
        encryption_default: EncryptionMode::Plain,
        password_at_launch: false,
    })));
}

fn script_dashboard(core: &FakeCore) {
    core.script_query(QueryReply::Ok(QueryResult::StorageStats(StorageStatsReport {
        total_capacity_bytes: 4_096,
        used_capacity_bytes: 1_024,
        available_bytes: 3_072,
        accounts: vec![AccountUsage {
            account_id: account().account_id,
            total_capacity_bytes: Some(4_096),
            used_capacity_bytes: 1_024,
            reserved_bytes: 0,
        }],
    })));
    core.script_query(QueryReply::Ok(QueryResult::RecoveryStatus(RecoveryStatusReport {
        copies_present: 3,
        copies_total: 5,
    })));
    core.script_query(QueryReply::Ok(QueryResult::Settings(SettingsSnapshot {
        encryption_default: EncryptionMode::Encrypted,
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

fn wait_for_files(
    cx: &mut TestAppContext,
    core: &FakeCore,
    _handle: gpui_kit::AnyWindowHandle,
    view: &gpui_kit::Entity<Workspace>,
    count: usize,
) {
    for _ in 0..400 {
        cx.run_until_parked();
        core.pump();
        cx.run_until_parked();
        if cx.update(|cx| view.read(cx).files.entries.len() == count) {
            return;
        }
    }
    panic!("files listing never held {count} entries");
}

fn wait_for_path(
    cx: &mut TestAppContext,
    core: &FakeCore,
    _handle: gpui_kit::AnyWindowHandle,
    view: &gpui_kit::Entity<Workspace>,
    depth: usize,
) {
    for _ in 0..400 {
        cx.run_until_parked();
        core.pump();
        cx.run_until_parked();
        if cx.update(|cx| view.read(cx).files.path.len() == depth) {
            return;
        }
    }
    panic!("files path never reached depth {depth}");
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

fn wait_for_value(
    cx: &mut TestAppContext,
    core: &FakeCore,
    handle: gpui_kit::AnyWindowHandle,
    id: &'static str,
    expected: &str,
) {
    for _ in 0..400 {
        cx.run_until_parked();
        core.pump();
        cx.run_until_parked();
        let value = cx
            .update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                window.try_find(id).and_then(|snapshot| snapshot.value().map(str::to_owned))
            })
            .expect("window");
        if value.as_deref() == Some(expected) {
            return;
        }
    }
    panic!("{id} never showed {expected}");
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
    cx.run_until_parked();
    assert_eq!(core.commands().len(), 1, "removal waits for confirmation");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("ok", cx);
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

fn invalid_recovery_key() -> ErrorDto {
    ErrorDto::new(
        ErrorCode::new("app.recovery.invalid_key").expect("code"),
        ErrorKind::UserActionRequired,
        ErrorContext::new(),
    )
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
    wait_for_surface(cx, &core, handle, "files-search");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("files-breadcrumb").value(), Some("My files"));
    })
    .expect("window");
}

#[gpui_kit::test]
fn the_dashboard_shows_stats_recovery_and_encryption(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::Unlocked, vec![account()]);
    script_dashboard(&core);
    let (handle, _view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "dashboard-stat-accounts");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("dashboard-stat-accounts").value(), Some("1"));
        assert_eq!(window.find("dashboard-stat-used").value(), Some("1.0 KiB"));
        assert_eq!(window.find("dashboard-stat-available").value(), Some("3.0 KiB"));
        assert_eq!(window.find("dashboard-stat-recovery").value(), Some("3 of 5"));
        assert_eq!(window.find("dashboard-stat-encryption").value(), Some("Encrypted"));
        assert!(window.try_find("dashboard-flagged-empty").is_some());
        assert!(window.try_find("dashboard-security-link").is_some());
        window.click("dashboard-security-link", cx);
    })
    .expect("window");
    wait_for_surface(cx, &core, handle, "security-title");
}

#[gpui_kit::test]
fn a_flagged_file_event_reaches_the_dashboard(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::Unlocked, vec![account()]);
    script_dashboard(&core);
    let (handle, view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "dashboard-stat-accounts");

    let file_id = types::NodeId::parse_str("22222222-2222-4222-8222-222222222222").expect("node");
    core.send_event(GlobalEvent::FileFlagged(protocol::FileFlagged {
        file_id,
        reason: FlagReason::ProviderChecksumMismatch,
    }));
    cx.run_until_parked();
    let flagged = cx.update(|cx| view.read(cx).dashboard.flagged.clone());
    assert_eq!(flagged, vec![(file_id, FlagReason::ProviderChecksumMismatch)]);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("dashboard-flagged-empty").is_none());
        assert_eq!(
            window.find(format!("flagged-reason-{file_id}")).value(),
            Some("Checksum mismatch")
        );
    })
    .expect("window");
}

#[gpui_kit::test]
fn the_files_listing_shows_rows_and_navigates_into_a_folder(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::Unlocked, vec![account()]);
    script_dashboard(&core);
    let folder_id = NodeId::parse_str("44444444-4444-4444-8444-444444444444").expect("folder");
    let file_id = NodeId::parse_str("22222222-2222-4222-8222-222222222222").expect("file");
    core.script_query(QueryReply::Ok(QueryResult::FolderListing(FolderListing {
        parent_id: crate::files::root_id().expect("root"),
        entries: vec![
            node(folder_id, "Docs", NodeKind::Folder),
            node(file_id, "Report.txt", NodeKind::File),
        ],
    })));
    let (handle, view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "dashboard-stat-accounts");
    cx.update_window(handle, |_, window, cx| {
        window.click("0-1", cx);
    })
    .expect("window");
    wait_for_files(cx, &core, handle, &view, 2);
    let entries = cx.update(|cx| view.read(cx).files.entries.clone());
    assert_eq!(entries.len(), 2);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(format!("file-row-{folder_id}")).is_some());
        assert!(window.try_find(format!("file-row-{file_id}")).is_some());
    })
    .expect("window");

    core.script_query(QueryReply::Ok(QueryResult::FolderListing(FolderListing {
        parent_id: folder_id,
        entries: Vec::new(),
    })));
    cx.update_window(handle, |_, window, cx| {
        window.double_click(format!("file-row-{folder_id}"), cx);
    })
    .expect("window");
    wait_for_path(cx, &core, handle, &view, 1);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("files-breadcrumb").value(), Some("My files / Docs"));
    })
    .expect("window");
}

#[gpui_kit::test]
fn searching_from_the_files_screen_shows_the_result_set(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::Unlocked, vec![account()]);
    script_dashboard(&core);
    core.script_query(QueryReply::Ok(QueryResult::FolderListing(FolderListing {
        parent_id: crate::files::root_id().expect("root"),
        entries: Vec::new(),
    })));
    let (handle, _view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "dashboard-stat-accounts");
    cx.update_window(handle, |_, window, cx| {
        window.click("0-1", cx);
    })
    .expect("window");
    wait_for_value(cx, &core, handle, "files-breadcrumb", "My files");

    let file_id = NodeId::parse_str("22222222-2222-4222-8222-222222222222").expect("file");
    core.script_query(QueryReply::Ok(QueryResult::SearchResults(protocol::SearchResults {
        text: "report".to_owned(),
        matches: vec![node(file_id, "Report.txt", NodeKind::File)],
    })));
    cx.update_window(handle, |_, window, cx| {
        window.click("files-search", cx);
        window.input("report", cx);
        window.press("enter", cx);
    })
    .expect("window");
    wait_for_value(cx, &core, handle, "files-search-active", "Results for report");
}

#[gpui_kit::test]
fn creating_a_folder_submits_the_parent_and_name(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::Unlocked, vec![account()]);
    script_dashboard(&core);
    let root = crate::files::root_id().expect("root");
    core.script_query(QueryReply::Ok(QueryResult::FolderListing(FolderListing {
        parent_id: root,
        entries: Vec::new(),
    })));
    let folder_id = NodeId::parse_str("44444444-4444-4444-8444-444444444444").expect("folder");
    let (handle, view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "dashboard-stat-accounts");
    cx.update_window(handle, |_, window, cx| {
        window.click("0-1", cx);
    })
    .expect("window");
    wait_for_value(cx, &core, handle, "files-breadcrumb", "My files");

    core.script_command(vec![
        RequestEvent::Accepted,
        RequestEvent::Completed(CommandResult::FolderCreated {
            folder: node(folder_id, "Plans", NodeKind::Folder),
        }),
    ]);
    core.script_query(QueryReply::Ok(QueryResult::FolderListing(FolderListing {
        parent_id: root,
        entries: vec![node(folder_id, "Plans", NodeKind::Folder)],
    })));
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("files-new-folder", cx);
    })
    .expect("window");
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("files-new-folder-name", cx);
        window.input("Plans", cx);
        window.click("files-new-folder-submit", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    cx.run_until_parked();
    let submitted = core.commands();
    assert_eq!(
        submitted.first().map(|entry| entry.1.kind()),
        Some(protocol::CommandKind::CreateFolder)
    );
    match &submitted.first().expect("command").1 {
        protocol::Command::CreateFolder { parent_id, name } => {
            assert_eq!(*parent_id, root);
            assert_eq!(name, "Plans");
        }
        other => panic!("unexpected command {other:?}"),
    }
    wait_for_files(cx, &core, handle, &view, 1);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("files-new-folder-name").is_none());
    })
    .expect("window");
}

#[gpui_kit::test]
fn renaming_the_selected_row_prefills_and_submits_the_name(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::Unlocked, vec![account()]);
    script_dashboard(&core);
    let root = crate::files::root_id().expect("root");
    let file_id = NodeId::parse_str("22222222-2222-4222-8222-222222222222").expect("file");
    core.script_query(QueryReply::Ok(QueryResult::FolderListing(FolderListing {
        parent_id: root,
        entries: vec![node(file_id, "Report.txt", NodeKind::File)],
    })));
    let (handle, view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "dashboard-stat-accounts");
    cx.update_window(handle, |_, window, cx| {
        window.click("0-1", cx);
    })
    .expect("window");
    wait_for_files(cx, &core, handle, &view, 1);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click(format!("file-row-{file_id}"), cx);
    })
    .expect("window");
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("files-rename", cx);
    })
    .expect("window");
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("files-rename-name").value(), Some("Report.txt"));
    })
    .expect("window");

    core.script_command(vec![
        RequestEvent::Accepted,
        RequestEvent::Completed(CommandResult::Renamed {
            node_id: file_id,
            name: "Report.txt v2".to_owned(),
        }),
    ]);
    core.script_query(QueryReply::Ok(QueryResult::FolderListing(FolderListing {
        parent_id: root,
        entries: vec![node(file_id, "Report.txt v2", NodeKind::File)],
    })));
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("files-rename-name", cx);
        window.input(" v2", cx);
        window.click("files-rename-submit", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    cx.run_until_parked();
    match &core.commands().first().expect("command").1 {
        protocol::Command::Rename { node_id, new_name } => {
            assert_eq!(*node_id, file_id);
            assert_eq!(new_name, "Report.txt v2");
        }
        other => panic!("unexpected command {other:?}"),
    }
    wait_for_files(cx, &core, handle, &view, 1);
    assert_eq!(
        cx.update(|cx| view.read(cx).files.entries.first().map(|entry| entry.name.clone())),
        Some("Report.txt v2".to_owned())
    );
}

#[gpui_kit::test]
fn deleting_the_selected_row_requires_naming_it_first(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::Unlocked, vec![account()]);
    script_dashboard(&core);
    let root = crate::files::root_id().expect("root");
    let file_id = NodeId::parse_str("22222222-2222-4222-8222-222222222222").expect("file");
    core.script_query(QueryReply::Ok(QueryResult::FolderListing(FolderListing {
        parent_id: root,
        entries: vec![node(file_id, "Report.txt", NodeKind::File)],
    })));
    let (handle, view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "dashboard-stat-accounts");
    cx.update_window(handle, |_, window, cx| {
        window.click("0-1", cx);
    })
    .expect("window");
    wait_for_files(cx, &core, handle, &view, 1);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click(format!("file-row-{file_id}"), cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.script_command(vec![
        RequestEvent::Accepted,
        RequestEvent::Completed(CommandResult::Deleted { node_id: file_id }),
    ]);
    core.script_query(QueryReply::Ok(QueryResult::FolderListing(FolderListing {
        parent_id: root,
        entries: Vec::new(),
    })));
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("files-delete", cx);
    })
    .expect("window");
    cx.run_until_parked();
    assert!(core.commands().is_empty());
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("ok", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    cx.run_until_parked();
    match &core.commands().first().expect("command").1 {
        protocol::Command::Delete { node_id } => assert_eq!(*node_id, file_id),
        other => panic!("unexpected command {other:?}"),
    }
    wait_for_files(cx, &core, handle, &view, 0);
}

#[gpui_kit::test]
fn moving_the_selected_row_uses_a_lazy_folder_picker(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::Unlocked, vec![account()]);
    script_dashboard(&core);
    let root = crate::files::root_id().expect("root");
    let docs_id = NodeId::parse_str("44444444-4444-4444-8444-444444444444").expect("docs");
    let target_id = NodeId::parse_str("55555555-5555-4555-8555-555555555555").expect("target");
    let root_listing = || {
        QueryReply::Ok(QueryResult::FolderListing(FolderListing {
            parent_id: root,
            entries: vec![
                node(docs_id, "Docs", NodeKind::Folder),
                node(target_id, "Target", NodeKind::Folder),
            ],
        }))
    };
    core.script_query(root_listing());
    let (handle, view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "dashboard-stat-accounts");
    cx.update_window(handle, |_, window, cx| {
        window.click("0-1", cx);
    })
    .expect("window");
    wait_for_files(cx, &core, handle, &view, 2);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click(format!("file-row-{docs_id}"), cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.script_query(root_listing());
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("files-move", cx);
    })
    .expect("window");
    wait_for_value(cx, &core, handle, "files-move-path", "My files");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(format!("move-folder-{docs_id}")).is_none());
        assert!(window.try_find(format!("move-folder-{target_id}")).is_some());
    })
    .expect("window");

    core.script_query(QueryReply::Ok(QueryResult::FolderListing(FolderListing {
        parent_id: target_id,
        entries: Vec::new(),
    })));
    cx.update_window(handle, |_, window, cx| {
        window.click(format!("move-folder-{target_id}"), cx);
    })
    .expect("window");
    wait_for_value(cx, &core, handle, "files-move-path", "My files / Target");

    core.script_command(vec![
        RequestEvent::Accepted,
        RequestEvent::Completed(CommandResult::Moved { node_id: docs_id, parent_id: target_id }),
    ]);
    core.script_query(root_listing());
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("files-move-submit", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    cx.run_until_parked();
    match &core.commands().first().expect("command").1 {
        protocol::Command::Move { node_id, new_parent_id } => {
            assert_eq!(*node_id, docs_id);
            assert_eq!(*new_parent_id, target_id);
        }
        other => panic!("unexpected command {other:?}"),
    }
    wait_for_files(cx, &core, handle, &view, 2);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("files-move-path").is_none());
    })
    .expect("window");
}

fn ports_with_dialogs(dialogs: Arc<FakeDialogs>) -> UiPorts {
    UiPorts::new(
        Arc::new(FakeIdentifiers::sequence()),
        dialogs,
        Arc::new(FakeClock::new(1_000)),
        ProviderId::Gdrive,
    )
}

fn open_files_view(
    cx: &mut TestAppContext,
    core: &FakeCore,
    dialogs: Arc<FakeDialogs>,
    listing: QueryReply,
) -> (gpui_kit::AnyWindowHandle, gpui_kit::Entity<Workspace>) {
    script_boot(core, SessionState::Unlocked, vec![account()]);
    script_dashboard(core);
    core.script_query(listing);
    let (handle, view) = open_with_ports(cx, core, ports_with_dialogs(dialogs));
    wait_for_surface(cx, core, handle, "dashboard-stat-accounts");
    cx.update_window(handle, |_, window, cx| {
        window.click("0-1", cx);
    })
    .expect("window");
    (handle, view)
}

#[gpui_kit::test]
fn uploading_reports_progress_and_refreshes_the_listing(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    let dialogs = Arc::new(FakeDialogs::new());
    let root = crate::files::root_id().expect("root");
    let listing = || {
        QueryReply::Ok(QueryResult::FolderListing(FolderListing {
            parent_id: root,
            entries: Vec::new(),
        }))
    };
    let (handle, view) = open_files_view(cx, &core, dialogs.clone(), listing());
    wait_for_files(cx, &core, handle, &view, 0);

    dialogs.set_pick_files(None);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("files-upload", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    assert!(core.commands().is_empty(), "an empty pick is a no-op");

    dialogs
        .set_pick_files(Some(vec![PathBuf::from("/tmp/one.pdf"), PathBuf::from("/tmp/two.pdf")]));
    core.script_command_partial(vec![
        RequestEvent::Accepted,
        RequestEvent::Progress(Progress {
            completed: 1,
            total: Some(2),
            unit: ProgressUnit::Items,
        }),
        RequestEvent::Completed(CommandResult::UploadCompleted { files: Vec::new() }),
    ]);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("files-upload", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    cx.run_until_parked();
    let command = core.commands().first().expect("command").clone();
    let request_id = command.0;
    match &command.1 {
        protocol::Command::UploadFiles { parent_id, paths, encryption } => {
            assert_eq!(*parent_id, root);
            assert_eq!(paths, &vec![PathBuf::from("/tmp/one.pdf"), PathBuf::from("/tmp/two.pdf")]);
            assert_eq!(*encryption, None);
        }
        other => panic!("unexpected command {other:?}"),
    }
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(format!("operation-{request_id}")).is_some());
        assert_eq!(window.find(format!("operation-progress-{request_id}")).value(), Some("1 of 2"));
    })
    .expect("window");

    core.script_query(listing());
    core.release_terminal();
    cx.run_until_parked();
    core.pump();
    cx.run_until_parked();
    assert_eq!(cx.update(|cx| view.read(cx).active_operation_count()), 0);
    assert_eq!(cx.update(|cx| view.read(cx).files.entries.len()), 0);
}

#[gpui_kit::test]
fn cancelling_an_upload_sends_the_cancel_command_for_its_request(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    let dialogs = Arc::new(FakeDialogs::new());
    let root = crate::files::root_id().expect("root");
    let listing = QueryReply::Ok(QueryResult::FolderListing(FolderListing {
        parent_id: root,
        entries: Vec::new(),
    }));
    let (handle, _view) = open_files_view(cx, &core, dialogs.clone(), listing);
    dialogs.set_pick_files(Some(vec![PathBuf::from("/tmp/one.pdf")]));
    core.script_command_partial(vec![RequestEvent::Accepted]);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("files-upload", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    cx.run_until_parked();
    let upload_id = core.commands().first().expect("command").0;

    core.script_command(vec![
        RequestEvent::Accepted,
        RequestEvent::Completed(CommandResult::OperationCancelled { target_request_id: upload_id }),
    ]);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click(format!("operation-cancel-{upload_id}"), cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    cx.run_until_parked();
    let commands = core.commands();
    match &commands.last().expect("cancel command").1 {
        protocol::Command::CancelOperation { target_request_id } => {
            assert_eq!(*target_request_id, upload_id);
        }
        other => panic!("unexpected command {other:?}"),
    }
    assert_eq!(
        cx.update(|cx| _view
            .read(cx)
            .operations
            .iter()
            .find(|operation| operation.request_id == upload_id)
            .map(|operation| operation.state)),
        Some(crate::shell::transfers::OperationState::Cancelled)
    );
}

#[gpui_kit::test]
fn downloading_reports_the_written_bytes_and_shows_a_notice(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    let dialogs = Arc::new(FakeDialogs::new());
    let root = crate::files::root_id().expect("root");
    let file_id = NodeId::parse_str("22222222-2222-4222-8222-222222222222").expect("file");
    let (handle, view) = open_files_view(
        cx,
        &core,
        dialogs.clone(),
        QueryReply::Ok(QueryResult::FolderListing(FolderListing {
            parent_id: root,
            entries: vec![node(file_id, "Report.txt", NodeKind::File)],
        })),
    );
    wait_for_files(cx, &core, handle, &view, 1);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click(format!("file-row-{file_id}"), cx);
    })
    .expect("window");
    cx.run_until_parked();
    dialogs.set_pick_save(Some(PathBuf::from("/tmp/report.txt")));
    core.script_command_partial(vec![
        RequestEvent::Accepted,
        RequestEvent::Progress(Progress {
            completed: 512,
            total: Some(2_048),
            unit: ProgressUnit::Bytes,
        }),
        RequestEvent::Completed(CommandResult::DownloadCompleted { file_id, bytes_written: 2_048 }),
    ]);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("files-download", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    cx.run_until_parked();
    assert_eq!(dialogs.suggested_names(), vec!["Report.txt".to_owned()]);
    match &core.commands().first().expect("command").1 {
        protocol::Command::DownloadFile { file_id: id, destination } => {
            assert_eq!(*id, file_id);
            assert_eq!(destination, &PathBuf::from("/tmp/report.txt"));
        }
        other => panic!("unexpected command {other:?}"),
    }
    let request_id = core.commands().first().expect("command").0;
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find(format!("operation-progress-{request_id}")).value(),
            Some("512 B of 2.0 KiB")
        );
    })
    .expect("window");
    core.release_terminal();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("files-notice").value(), Some("Downloaded 2.0 KiB."));
    })
    .expect("window");
}

#[gpui_kit::test]
fn an_integrity_failure_flags_the_downloaded_row_and_shows_the_error(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    let dialogs = Arc::new(FakeDialogs::new());
    let root = crate::files::root_id().expect("root");
    let file_id = NodeId::parse_str("22222222-2222-4222-8222-222222222222").expect("file");
    let (handle, view) = open_files_view(
        cx,
        &core,
        dialogs.clone(),
        QueryReply::Ok(QueryResult::FolderListing(FolderListing {
            parent_id: root,
            entries: vec![node(file_id, "Report.txt", NodeKind::File)],
        })),
    );
    wait_for_files(cx, &core, handle, &view, 1);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click(format!("file-row-{file_id}"), cx);
    })
    .expect("window");
    cx.run_until_parked();
    dialogs.set_pick_save(Some(PathBuf::from("/tmp/report.txt")));
    core.script_command(vec![
        RequestEvent::Accepted,
        RequestEvent::Failed(ErrorDto::new(
            ErrorCode::new("app.file.flagged").expect("code"),
            ErrorKind::Integrity,
            ErrorContext::new(),
        )),
    ]);
    core.script_query(QueryReply::Ok(QueryResult::File(FileDetail {
        node: node(file_id, "Report.txt", NodeKind::File),
        mime_type: None,
        key_version: None,
        provider_hash: None,
        app_hash: None,
        flagged_reason: Some(FlagReason::ProviderSizeMismatch),
        media: None,
    })));
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("files-download", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    cx.run_until_parked();
    core.pump();
    cx.run_until_parked();
    assert_eq!(
        cx.update(|cx| view.read(cx).dashboard.flagged.clone()),
        vec![(file_id, FlagReason::ProviderSizeMismatch)]
    );
    assert_eq!(
        cx.update(|cx| view.read(cx).files.notice.clone()),
        Some(
            "This file was flagged because its stored data did not match. Re-upload it to repair it."
                .to_owned()
        )
    );
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("files-notice").is_some());
    })
    .expect("window");
}

fn open_security(
    cx: &mut TestAppContext,
    core: &FakeCore,
) -> (gpui_kit::AnyWindowHandle, gpui_kit::Entity<Workspace>) {
    script_boot(core, SessionState::Unlocked, vec![account()]);
    script_dashboard(core);
    let (handle, view) = open(cx, core);
    wait_for_surface(cx, core, handle, "dashboard-stat-accounts");
    cx.update_window(handle, |_, window, cx| {
        window.click("0-3", cx);
    })
    .expect("window");
    wait_for_surface(cx, core, handle, "security-title");
    (handle, view)
}

#[gpui_kit::test]
fn changing_the_password_submits_both_secrets_and_reports_success(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    let (handle, _view) = open_security(cx, &core);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("security-change-password", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.script_command(vec![
        RequestEvent::Accepted,
        RequestEvent::Completed(CommandResult::PasswordChanged {
            envelope_revision: EnvelopeRevision(2),
        }),
    ]);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("security-current-password", cx);
        window.input("old horse", cx);
        window.click("security-new-password", cx);
        window.input("new horse", cx);
        window.click("security-confirm-password", cx);
        window.input("new horse", cx);
        window.click("security-change-submit", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    cx.run_until_parked();
    match &core.commands().first().expect("command").1 {
        protocol::Command::ChangePassword { current_password, new_password } => {
            assert_eq!(current_password.expose_secret(), "old horse");
            assert_eq!(new_password.expose_secret(), "new horse");
        }
        other => panic!("unexpected command {other:?}"),
    }
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("security-notice").value(), Some("Password changed."));
        assert!(window.try_find("security-current-password").is_none());
    })
    .expect("window");
}

#[gpui_kit::test]
fn a_password_change_requires_the_new_pair_to_match(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    let (handle, _view) = open_security(cx, &core);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("security-change-password", cx);
    })
    .expect("window");
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("security-current-password", cx);
        window.input("old horse", cx);
        window.click("security-new-password", cx);
        window.input("new horse", cx);
        window.click("security-confirm-password", cx);
        window.input("other horse", cx);
        window.click("security-change-submit", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    assert!(core.commands().is_empty());
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("security-mismatch").value(),
            Some("The new passwords do not match.")
        );
    })
    .expect("window");
}

#[gpui_kit::test]
fn a_wrong_current_password_stays_beside_the_field(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    let (handle, _view) = open_security(cx, &core);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("security-change-password", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.script_command(vec![RequestEvent::Accepted, RequestEvent::Failed(invalid_password())]);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("security-current-password", cx);
        window.input("wrong horse", cx);
        window.click("security-new-password", cx);
        window.input("new horse", cx);
        window.click("security-confirm-password", cx);
        window.input("new horse", cx);
        window.click("security-change-submit", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("security-field-error").value(),
            Some("That password is not correct.")
        );
        assert!(window.try_find("security-current-password").is_some());
    })
    .expect("window");
}

#[gpui_kit::test]
fn regenerating_recovery_keys_opens_the_new_keys_for_confirmation(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    let (handle, view) = open_security(cx, &core);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("security-regenerate", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.script_command(vec![
        RequestEvent::Accepted,
        RequestEvent::Completed(CommandResult::RecoveryKeysRegenerated { keys: recovery_keys() }),
    ]);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("security-regenerate-password", cx);
        window.input("correct horse", cx);
        window.click("security-regenerate-submit", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    cx.run_until_parked();
    match &core.commands().first().expect("command").1 {
        protocol::Command::RegenerateRecoveryKeys { password } => {
            assert_eq!(password.expose_secret(), "correct horse");
        }
        other => panic!("unexpected command {other:?}"),
    }
    wait_for_surface(cx, &core, handle, "recovery-confirm");
    assert!(cx.update(|cx| view.read(cx).recovery.is_some()));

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
    assert!(cx.update(|cx| view.read(cx).recovery.is_none()));
}

#[gpui_kit::test]
fn rotating_the_vault_key_warns_then_opens_the_new_keys(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    let (handle, _view) = open_security(cx, &core);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("security-rotate", cx);
    })
    .expect("window");
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("security-rotate-warning").value(),
            Some("Old-key snapshots and copies are deleted. Save the new keys that appear next.")
        );
    })
    .expect("window");
    core.script_command(vec![
        RequestEvent::Accepted,
        RequestEvent::Completed(CommandResult::VaultKeyRotated {
            key_version: KeyVersion(2),
            envelope_revision: EnvelopeRevision(3),
            recovery_keys: Some(recovery_keys()),
        }),
    ]);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("security-rotate-password", cx);
        window.input("correct horse", cx);
        window.click("security-rotate-submit", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    cx.run_until_parked();
    match &core.commands().first().expect("command").1 {
        protocol::Command::RotateVaultKey { password } => {
            assert_eq!(password.expose_secret(), "correct horse");
        }
        other => panic!("unexpected command {other:?}"),
    }
    wait_for_surface(cx, &core, handle, "recovery-confirm");
}

#[gpui_kit::test]
fn the_dashboard_lists_operations_with_a_cancel_action(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    let dialogs = Arc::new(FakeDialogs::new());
    let root = crate::files::root_id().expect("root");
    let (handle, view) = open_files_view(
        cx,
        &core,
        dialogs.clone(),
        QueryReply::Ok(QueryResult::FolderListing(FolderListing {
            parent_id: root,
            entries: Vec::new(),
        })),
    );
    wait_for_files(cx, &core, handle, &view, 0);
    dialogs.set_pick_files(Some(vec![PathBuf::from("/tmp/one.pdf")]));
    core.script_command_partial(vec![
        RequestEvent::Accepted,
        RequestEvent::Progress(Progress {
            completed: 1,
            total: Some(2),
            unit: ProgressUnit::Items,
        }),
    ]);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("files-upload", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    cx.run_until_parked();
    let upload_id = core.commands().first().expect("command").0;

    cx.update_window(handle, |_, window, cx| {
        window.click("0-0", cx);
    })
    .expect("window");
    wait_for_surface(cx, &core, handle, "dashboard-stat-accounts");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(format!("activity-{upload_id}")).is_some());
        assert_eq!(window.find(format!("activity-state-{upload_id}")).value(), Some("Running"));
        assert_eq!(window.find(format!("activity-progress-{upload_id}")).value(), Some("1 of 2"));
        assert!(window.try_find(format!("activity-cancel-{upload_id}")).is_some());
    })
    .expect("window");

    core.script_command(vec![
        RequestEvent::Accepted,
        RequestEvent::Completed(CommandResult::OperationCancelled { target_request_id: upload_id }),
    ]);
    cx.update_window(handle, |_, window, cx| {
        window.click(format!("activity-cancel-{upload_id}"), cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    cx.run_until_parked();
    match &core.commands().last().expect("cancel command").1 {
        protocol::Command::CancelOperation { target_request_id } => {
            assert_eq!(*target_request_id, upload_id);
        }
        other => panic!("unexpected command {other:?}"),
    }
    assert_eq!(
        cx.update(|cx| view
            .read(cx)
            .operations
            .iter()
            .find(|operation| operation.request_id == upload_id)
            .map(|operation| operation.state)),
        Some(crate::shell::transfers::OperationState::Cancelled)
    );
}

#[gpui_kit::test]
fn an_account_status_event_updates_the_matching_row(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    let (handle, view) = open_security(cx, &core);
    let account_id = account().account_id;
    core.send_event(GlobalEvent::AccountStatusChanged(protocol::AccountStatusChanged {
        account_id,
        status: AccountStatus::Disconnected,
        role: AccountRole::Master,
    }));
    cx.run_until_parked();
    assert_eq!(
        cx.update(|cx| view
            .read(cx)
            .boot
            .accounts()
            .and_then(|accounts| accounts.first().map(|account| account.status))),
        Some(AccountStatus::Disconnected)
    );
    let _ = handle;
}

#[gpui_kit::test]
fn an_unknown_account_status_event_refreshes_the_account_list(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    let (_handle, view) = open_security(cx, &core);
    let unknown = AccountId::parse_str("99999999-9999-4999-8999-999999999999").expect("account");
    core.script_query(QueryReply::Ok(QueryResult::Accounts(AccountList { accounts: Vec::new() })));
    core.send_event(GlobalEvent::AccountStatusChanged(protocol::AccountStatusChanged {
        account_id: unknown,
        status: AccountStatus::Active,
        role: AccountRole::Master,
    }));
    for _ in 0..50 {
        cx.run_until_parked();
        core.pump();
        cx.run_until_parked();
        if cx.update(|cx| view.read(cx).boot.accounts().is_some_and(<[_]>::is_empty)) {
            break;
        }
    }
    assert_eq!(cx.update(|cx| view.read(cx).boot.accounts().map(<[_]>::len)), Some(0));
}

#[gpui_kit::test]
fn an_event_overflow_reissues_the_launch_and_destination_queries(cx: &mut TestAppContext) {
    let mut core = FakeCore::new();
    let root = crate::files::root_id().expect("root");
    let (handle, view) = open_files_view(
        cx,
        &core,
        Arc::new(FakeDialogs::new()),
        QueryReply::Ok(QueryResult::FolderListing(FolderListing {
            parent_id: root,
            entries: vec![node(
                NodeId::parse_str("22222222-2222-4222-8222-222222222222").expect("file"),
                "Report.txt",
                NodeKind::File,
            )],
        })),
    );
    wait_for_files(cx, &core, handle, &view, 1);
    let before = core.queries().len();

    core.overflow_events(80);
    script_boot(&core, SessionState::Unlocked, vec![account()]);
    script_dashboard(&core);
    core.script_query(QueryReply::Ok(QueryResult::FolderListing(FolderListing {
        parent_id: root,
        entries: vec![node(
            NodeId::parse_str("22222222-2222-4222-8222-222222222222").expect("file"),
            "Report.txt",
            NodeKind::File,
        )],
    })));
    for _ in 0..50 {
        cx.run_until_parked();
        core.pump();
        cx.run_until_parked();
        if cx.update(|cx| view.read(cx).files.entries.len()) == 1
            && core.queries().len() > before + 5
        {
            break;
        }
    }
    assert!(core.queries().len() > before);
    assert_eq!(cx.update(|cx| view.read(cx).boot.session()), Some(SessionState::Unlocked));
    assert_eq!(cx.update(|cx| view.read(cx).files.entries.len()), 1);
}

#[gpui_kit::test]
fn a_closed_event_endpoint_shows_a_retry_banner(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    let (handle, view) = open_security(cx, &core);
    core.close_events();
    for _ in 0..50 {
        cx.run_until_parked();
        if cx.update(|cx| view.read(cx).events_closed) {
            break;
        }
    }
    assert!(cx.update(|cx| view.read(cx).events_closed));
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("events-closed").is_some());
    })
    .expect("window");

    let before = core.queries().len();
    script_boot(&core, SessionState::Unlocked, vec![account()]);
    script_dashboard(&core);
    core.script_query(QueryReply::Ok(QueryResult::Accounts(AccountList {
        accounts: vec![account()],
    })));
    cx.update_window(handle, |_, window, cx| {
        window.click("events-retry", cx);
    })
    .expect("window");
    for _ in 0..50 {
        cx.run_until_parked();
        core.pump();
        cx.run_until_parked();
        if core.queries().len() > before + 1 {
            break;
        }
    }
    assert!(core.queries().len() > before);
    assert!(!cx.update(|cx| view.read(cx).events_closed));
}

#[gpui_kit::test]
fn file_shortcuts_open_the_forms_and_escape_dismisses_the_delete_dialog(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    let dialogs = Arc::new(FakeDialogs::new());
    let root = crate::files::root_id().expect("root");
    let file_id = NodeId::parse_str("22222222-2222-4222-8222-222222222222").expect("file");
    let (handle, view) = open_files_view(
        cx,
        &core,
        dialogs,
        QueryReply::Ok(QueryResult::FolderListing(FolderListing {
            parent_id: root,
            entries: vec![node(file_id, "Report.txt", NodeKind::File)],
        })),
    );
    wait_for_files(cx, &core, handle, &view, 1);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click(format!("file-row-{file_id}"), cx);
    })
    .expect("window");
    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.press("f2", cx);
    })
    .expect("window");
    wait_for_surface(cx, &core, handle, "files-rename-name");
    cx.update_window(handle, |_, window, cx| {
        window.click("files-mutation-cancel", cx);
    })
    .expect("window");

    cx.update_window(handle, |_, window, cx| {
        window.press("ctrl-shift-n", cx);
    })
    .expect("window");
    wait_for_surface(cx, &core, handle, "files-new-folder-name");
    cx.update_window(handle, |_, window, cx| {
        window.click("files-mutation-cancel", cx);
    })
    .expect("window");

    cx.update_window(handle, |_, window, cx| {
        window.press("delete", cx);
    })
    .expect("window");
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("ok").is_some());
        window.press("escape", cx);
    })
    .expect("window");
    cx.run_until_parked();
    assert!(core.commands().is_empty());
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("ok").is_none());
    })
    .expect("window");
}

#[gpui_kit::test]
fn ctrl_f_selects_files_and_focuses_the_search_field(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::Unlocked, vec![account()]);
    script_dashboard(&core);
    core.script_query(QueryReply::Ok(QueryResult::FolderListing(FolderListing {
        parent_id: crate::files::root_id().expect("root"),
        entries: Vec::new(),
    })));
    let (handle, _view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "dashboard-stat-accounts");
    cx.update_window(handle, |_, window, cx| {
        window.press("ctrl-f", cx);
    })
    .expect("window");
    wait_for_surface(cx, &core, handle, "files-search");
    core.script_query(QueryReply::Ok(QueryResult::SearchResults(protocol::SearchResults {
        text: "report".to_owned(),
        matches: Vec::new(),
    })));
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.input("report", cx);
        window.press("enter", cx);
    })
    .expect("window");
    for _ in 0..50 {
        cx.run_until_parked();
        core.pump();
        cx.run_until_parked();
        let searched = core
            .queries()
            .iter()
            .any(|query| matches!(query, protocol::Query::Search { text, .. } if text == "report"));
        if searched {
            return;
        }
    }
    panic!("the search query was never submitted");
}

#[gpui_kit::test]
fn secrets_stay_in_masked_fields_and_the_keys_surface_then_drop_on_lock(cx: &mut TestAppContext) {
    let canary = "canary-secret-password-xyz";
    let core = FakeCore::new();
    script_boot(&core, SessionState::Locked, vec![account()]);
    let (handle, view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "boot-unlock");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("unlock-password", cx);
        window.input(canary, cx);
    })
    .expect("window");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_ne!(window.find("unlock-password").value(), Some(canary));
    })
    .expect("window");

    core.script_command(vec![
        RequestEvent::Accepted,
        RequestEvent::Completed(CommandResult::VaultUnlocked {
            vault_id: VaultId::parse_str("33333333-3333-4333-8333-333333333333").expect("vault"),
            envelope_revision: EnvelopeRevision(1),
            method: UnlockMethod::Password,
            recovery_keys: Some(protocol::RecoveryKeySet::new([
                protocol::SecretString::new("canary-recovery-key-xyz"),
                protocol::SecretString::new("key-two"),
                protocol::SecretString::new("key-three"),
                protocol::SecretString::new("key-four"),
                protocol::SecretString::new("key-five"),
            ])),
        }),
    ]);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("unlock-submit", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    cx.run_until_parked();
    assert!(cx.update(|cx| view.read(cx).recovery.is_some()));
    wait_for_surface(cx, &core, handle, "recovery-confirm");

    core.send_event(GlobalEvent::VaultLocked);
    for _ in 0..50 {
        cx.run_until_parked();
        if cx.update(|cx| view.read(cx).recovery.is_none()) {
            break;
        }
    }
    assert!(cx.update(|cx| view.read(cx).recovery.is_none()));
    assert!(cx.update(|cx| view.read(cx).recovery_unlock.is_none()));
    let mut still_open = true;
    for _ in 0..50 {
        cx.run_until_parked();
        still_open = cx
            .update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                window.try_find("recovery-confirm").is_some()
            })
            .expect("window");
        if !still_open {
            break;
        }
    }
    assert!(!still_open, "the keys surface stayed open after locking");
}

#[gpui_kit::test]
fn lock_and_unlock_events_switch_the_surface_live(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::Unlocked, vec![account()]);
    script_dashboard(&core);
    let (handle, _view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "dashboard-stat-accounts");

    core.send_event(GlobalEvent::VaultLocked);
    wait_for_surface(cx, &core, handle, "boot-unlock");

    script_dashboard(&core);
    core.send_event(GlobalEvent::VaultUnlocked(VaultUnlockedEvent {
        vault_id: VaultId::parse_str("33333333-3333-4333-8333-333333333333").expect("vault"),
    }));
    wait_for_surface(cx, &core, handle, "destination-title");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("boot-unlock").is_none());
    })
    .expect("window");
}

#[gpui_kit::test]
fn a_failed_keys_confirmation_keeps_the_surface_and_retry(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::NoVault, vec![account()]);
    let (handle, view) = open(cx, &core);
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
    wait_for_surface(cx, &core, handle, "recovery-confirm");

    core.script_command(vec![
        RequestEvent::Accepted,
        RequestEvent::Failed(ErrorDto::from_protocol_error(ProtocolError::RequestStreamClosed)),
    ]);
    cx.update_window(handle, |_, window, cx| {
        window.click("recovery-confirm", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    cx.run_until_parked();
    assert!(cx.update(|cx| view
        .read(cx)
        .recovery
        .as_ref()
        .and_then(|recovery| recovery.failure())
        .is_some()));
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("recovery-confirm").is_some());
        assert_ne!(window.find("recovery-confirm").disabled(), Some(true));
    })
    .expect("window");
}

#[gpui_kit::test]
fn a_failed_file_pick_shows_the_dialog_error_and_returns_to_idle(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    let dialogs = Arc::new(FakeDialogs::new());
    let root = crate::files::root_id().expect("root");
    let (handle, view) = open_files_view(
        cx,
        &core,
        dialogs.clone(),
        QueryReply::Ok(QueryResult::FolderListing(FolderListing {
            parent_id: root,
            entries: Vec::new(),
        })),
    );
    wait_for_files(cx, &core, handle, &view, 0);
    dialogs.fail_next();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("files-upload", cx);
    })
    .expect("window");
    cx.run_until_parked();
    assert!(core.commands().is_empty());
    assert_eq!(cx.update(|cx| view.read(cx).active_operation_count()), 0);
    assert_eq!(
        cx.update(|cx| view.read(cx).files.notice.clone()),
        Some("The file chooser could not be opened. Try again.".to_owned())
    );
    assert!(cx.update(|cx| view.read(cx).files.notice_error));
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("files-notice").is_some());
        assert_ne!(window.find("files-upload").disabled(), Some(true));
    })
    .expect("window");

    dialogs.set_pick_files(Some(vec![PathBuf::from("/tmp/one.pdf")]));
    core.script_command_partial(vec![RequestEvent::Accepted]);
    cx.update_window(handle, |_, window, cx| {
        window.click("files-upload", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    cx.run_until_parked();
    assert_eq!(core.commands().len(), 1);
}

#[gpui_kit::test]
fn a_failed_save_pick_shows_the_dialog_error_and_returns_to_idle(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    let dialogs = Arc::new(FakeDialogs::new());
    let root = crate::files::root_id().expect("root");
    let file_id = NodeId::parse_str("22222222-2222-4222-8222-222222222222").expect("file");
    let (handle, view) = open_files_view(
        cx,
        &core,
        dialogs.clone(),
        QueryReply::Ok(QueryResult::FolderListing(FolderListing {
            parent_id: root,
            entries: vec![node(file_id, "Report.txt", NodeKind::File)],
        })),
    );
    wait_for_files(cx, &core, handle, &view, 1);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click(format!("file-row-{file_id}"), cx);
    })
    .expect("window");
    cx.run_until_parked();
    dialogs.fail_next();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("files-download", cx);
    })
    .expect("window");
    cx.run_until_parked();
    assert!(core.commands().is_empty());
    assert_eq!(cx.update(|cx| view.read(cx).active_operation_count()), 0);
    assert_eq!(
        cx.update(|cx| view.read(cx).files.notice.clone()),
        Some("The file chooser could not be opened. Try again.".to_owned())
    );
    assert!(cx.update(|cx| view.read(cx).files.notice_error));
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("files-notice").is_some());
    })
    .expect("window");
}

#[gpui_kit::test]
fn the_settings_screen_shows_session_info_and_sets_encryption(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::Unlocked, vec![account()]);
    script_dashboard(&core);
    let (handle, view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "dashboard-stat-accounts");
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
        window.click("settings-encryption", cx);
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
    let core = FakeCore::new();
    script_boot(&core, SessionState::Unlocked, vec![account()]);
    let (handle, view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "destination-title");
    cx.update_window(handle, |_, window, cx| {
        window.click("0-2", cx);
    })
    .expect("window");
    wait_for_surface(cx, &core, handle, "accounts-title");
    let account_id = account().account_id;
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
