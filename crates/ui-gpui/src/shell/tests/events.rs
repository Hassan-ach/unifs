use super::*;
use types::RequestId;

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
    wait_for_surface(cx, &core, handle, "files-upload-submit");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("files-upload-submit", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    cx.run_until_parked();
    let upload_id = core.commands().first().expect("command").0;

    cx.update_window(handle, |_, window, cx| {
        window.click("0-1", cx);
    })
    .expect("window");
    wait_for_surface(cx, &core, handle, "activity-title");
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
fn activity_renders_authoritative_operations(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    let (handle, view) = open_security(cx, &core);
    let request_id = RequestId::parse_str("11111111-1111-4111-8111-111111111111").expect("id");
    cx.update(|cx| {
        view.update(cx, |this, _| {
            this.remote_operations = vec![protocol::OperationSummary {
                request_id,
                kind: protocol::OperationKind::DownloadFile,
                state: protocol::OperationState::Running,
                progress: Progress { completed: 3, total: Some(10), unit: ProgressUnit::Bytes },
            }];
        });
    });
    cx.update_window(handle, |_, window, cx| {
        window.click("0-1", cx);
        window.render_frame(cx);
        assert!(window.try_find(format!("activity-{request_id}")).is_some());
        assert_eq!(window.find(format!("activity-state-{request_id}")).value(), Some("Running"));
    })
    .expect("window");
}

#[gpui_kit::test]
fn the_lock_event_closes_the_recovery_dialog_without_a_render(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    let (handle, view) = open_security(cx, &core);
    cx.update(|cx| {
        view.update(cx, |this, cx| this.present_recovery_keys(recovery_keys(), true, cx));
    });
    assert!(cx.update(|cx| view.read(cx).recovery_dialog_open));
    cx.update(|cx| {
        view.update(cx, |this, cx| this.apply_global_event(GlobalEvent::VaultLocked, cx));
    });
    assert!(
        !cx.update(|cx| view.read(cx).recovery_dialog_open),
        "the lock handler must close the dialog, not render"
    );
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("recovery-confirm").is_none());
    })
    .expect("window");
}

#[gpui_kit::test]
fn a_closed_event_endpoint_is_fatal_without_a_fake_retry(cx: &mut TestAppContext) {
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
        assert!(window.try_find("events-retry").is_none(), "no fake resubscription control");
    })
    .expect("window");

    let before = core.queries().len();
    cx.run_until_parked();
    cx.run_until_parked();
    assert_eq!(core.queries().len(), before, "a closed core receiver cannot resubscribe");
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
    wait_for_surface(cx, &core, handle, "destination-title");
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
    wait_for_surface(cx, &core, handle, "destination-title");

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
    wait_for_surface(cx, &core, handle, "files-upload-submit");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("files-upload-submit", cx);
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
