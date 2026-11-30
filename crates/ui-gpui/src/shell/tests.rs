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
use crate::testing::{FakeClock, FakeCore, FakeDialogs, FakeIdentifiers, FakeMetadata};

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
        acknowledged: false,
    })));
    core.script_query(QueryReply::Ok(QueryResult::Settings(SettingsSnapshot {
        encryption_default: EncryptionMode::Encrypted,
        password_at_launch: false,
    })));
    core.script_query(QueryReply::Ok(QueryResult::Operations(protocol::OperationList {
        operations: Vec::new(),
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
fn invalid_recovery_key() -> ErrorDto {
    ErrorDto::new(
        ErrorCode::new("app.recovery.invalid_key").expect("code"),
        ErrorKind::UserActionRequired,
        ErrorContext::new(),
    )
}
#[test]
fn the_menu_bar_offers_only_working_actions() {
    let menus = super::menus();
    let names: Vec<String> = menus.iter().map(|menu| menu.name.to_string()).collect();
    assert_eq!(names, ["File", "Edit", "View"]);
    assert_eq!(menus.first().map(|menu| menu.items.len()), Some(5));
    assert_eq!(menus.get(1).map(|menu| menu.items.len()), Some(1));
    assert_eq!(menus.get(2).map(|menu| menu.items.len()), Some(5));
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
    open_files_view_with_ports(cx, core, ports_with_dialogs(dialogs), listing)
}
fn open_files_view_with_ports(
    cx: &mut TestAppContext,
    core: &FakeCore,
    ports: UiPorts,
    listing: QueryReply,
) -> (gpui_kit::AnyWindowHandle, gpui_kit::Entity<Workspace>) {
    script_boot(core, SessionState::Unlocked, vec![account()]);
    script_dashboard(core);
    core.script_query(listing);
    let (handle, view) = open_with_ports(cx, core, ports);
    wait_for_surface(cx, core, handle, "activity-loaded");
    cx.update_window(handle, |_, window, cx| {
        window.click("0-0", cx);
    })
    .expect("window");
    (handle, view)
}
fn open_security(
    cx: &mut TestAppContext,
    core: &FakeCore,
) -> (gpui_kit::AnyWindowHandle, gpui_kit::Entity<Workspace>) {
    script_boot(core, SessionState::Unlocked, vec![account()]);
    script_dashboard(core);
    let (handle, view) = open(cx, core);
    wait_for_surface(cx, core, handle, "activity-loaded");
    cx.update_window(handle, |_, window, cx| {
        window.click("0-3", cx);
    })
    .expect("window");
    wait_for_surface(cx, core, handle, "security-title");
    (handle, view)
}

mod boot;
mod close;
mod events;
mod files;
mod settings;
mod transfers;
