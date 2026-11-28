use std::sync::Arc;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    point, px, size, AppContext as _, Bounds, TestAppContext, WindowBounds, WindowOptions,
};
use unifs_protocol::{
    AccountList, AccountSummary, CommandResult, ErrorDto, ProtocolError, QueryReply, QueryResult,
    RequestEvent, SessionState, SessionStateReport,
};
use unifs_types::{AccountId, AccountRole, AccountStatus, ProviderId};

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

fn open(
    cx: &mut TestAppContext,
    core: &FakeCore,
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
    let ports = ports();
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
    wait_for_surface(cx, &core, handle, "boot-workspace");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("boot-workspace").value(), Some("Workspace"));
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
