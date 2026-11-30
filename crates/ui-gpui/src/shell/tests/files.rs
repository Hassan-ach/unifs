use super::*;
use crate::state::Destination;
use protocol::Query;

#[gpui_kit::test]
fn the_sidebar_switches_between_destinations(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::Unlocked, vec![account()]);
    let (handle, view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "activity-title");

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("0-0", cx);
    })
    .expect("window");
    wait_for_surface(cx, &core, handle, "files-search");
    assert_eq!(cx.update(|cx| view.read(cx).ui_state.destination()), Destination::Drive);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("files-breadcrumb").value(), Some("My files"));
    })
    .expect("window");
}
#[gpui_kit::test]
fn accounts_shows_storage_and_security_shows_recovery(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::Unlocked, vec![account()]);
    script_dashboard(&core);
    let (handle, _view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "activity-loaded");
    cx.update_window(handle, |_, window, cx| {
        window.click("0-2", cx);
    })
    .expect("window");
    wait_for_surface(cx, &core, handle, "accounts-title");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("accounts-stat-accounts").value(), Some("1"));
        assert_eq!(window.find("accounts-stat-used").value(), Some("1.0 KiB"));
        assert_eq!(window.find("accounts-stat-available").value(), Some("3.0 KiB"));
        assert!(window.try_find("accounts-security-link").is_some());
        window.click("accounts-security-link", cx);
    })
    .expect("window");
    wait_for_surface(cx, &core, handle, "security-title");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("security-copies").value(), Some("Recovery copies present: 3 of 5"));
        assert_eq!(
            window.find("security-encryption").value(),
            Some("Default protection: Encrypted")
        );
    })
    .expect("window");
}
#[gpui_kit::test]
fn a_flagged_file_event_reaches_drive(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::Unlocked, vec![account()]);
    script_dashboard(&core);
    let (handle, view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "activity-loaded");

    let file_id = types::NodeId::parse_str("22222222-2222-4222-8222-222222222222").expect("node");
    core.send_event(GlobalEvent::FileFlagged(protocol::FileFlagged {
        file_id,
        reason: FlagReason::ProviderChecksumMismatch,
    }));
    cx.run_until_parked();
    let flagged = cx.update(|cx| view.read(cx).dashboard.flagged.clone());
    assert_eq!(flagged, vec![(file_id, FlagReason::ProviderChecksumMismatch)]);
    cx.update_window(handle, |_, window, cx| {
        window.click("0-0", cx);
    })
    .expect("window");
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("drive-flagged-empty").is_none());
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
    wait_for_surface(cx, &core, handle, "activity-loaded");
    cx.update_window(handle, |_, window, cx| {
        window.click("0-0", cx);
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
    wait_for_surface(cx, &core, handle, "activity-loaded");
    cx.update_window(handle, |_, window, cx| {
        window.click("0-0", cx);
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
    assert!(
        core.queries().iter().any(|query| {
            matches!(query, Query::Search { text, limit: None } if text == "report")
        }),
        "search must use the protocol default limit instead of a hard-coded 200"
    );
}
#[gpui_kit::test]
fn a_stale_folder_reply_does_not_replace_newer_entries(cx: &mut TestAppContext) {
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
    wait_for_surface(cx, &core, handle, "activity-loaded");
    cx.update_window(handle, |_, window, cx| {
        window.click("0-0", cx);
    })
    .expect("window");
    wait_for_files(cx, &core, handle, &view, 1);

    let current = cx.update(|cx| view.read(cx).files_generation);
    cx.update(|cx| {
        view.update(cx, |this, cx| {
            this.apply_entries(
                current.wrapping_sub(1),
                Ok(QueryResult::FolderListing(FolderListing {
                    parent_id: root,
                    entries: Vec::new(),
                })),
                Vec::new(),
                cx,
            );
        });
    });
    assert_eq!(
        cx.update(|cx| view.read(cx).files.entries.len()),
        1,
        "an older reply must not overwrite the current folder"
    );
}

#[gpui_kit::test]
fn file_detail_opens_from_drive_and_returns(cx: &mut TestAppContext) {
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
    core.script_query(QueryReply::Ok(QueryResult::File(FileDetail {
        node: node(file_id, "Report.txt", NodeKind::File),
        mime_type: Some("text/plain".to_owned()),
        key_version: None,
        provider_hash: None,
        app_hash: None,
        flagged_reason: None,
        media: None,
    })));
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("files-details", cx);
    })
    .expect("window");
    wait_for_surface(cx, &core, handle, "file-detail-name");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("file-detail-name").value(), Some("Report.txt"));
        window.click("file-detail-back", cx);
    })
    .expect("window");
    wait_for_surface(cx, &core, handle, "files-breadcrumb");
}

#[gpui_kit::test]
fn a_failed_folder_query_has_a_real_retry(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    let dialogs = Arc::new(FakeDialogs::new());
    let root = crate::files::root_id().expect("root");
    let file_id = NodeId::parse_str("22222222-2222-4222-8222-222222222222").expect("file");
    let (handle, view) = open_files_view(
        cx,
        &core,
        dialogs,
        QueryReply::Failed(ErrorDto::from_protocol_error(ProtocolError::QueryBusClosed)),
    );
    wait_for_surface(cx, &core, handle, "files-retry");
    core.script_query(QueryReply::Ok(QueryResult::FolderListing(FolderListing {
        parent_id: root,
        entries: vec![node(file_id, "Report.txt", NodeKind::File)],
    })));
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("files-retry", cx);
    })
    .expect("window");
    wait_for_files(cx, &core, handle, &view, 1);
}

#[gpui_kit::test]
fn selection_survives_a_reordered_refresh(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    let dialogs = Arc::new(FakeDialogs::new());
    let root = crate::files::root_id().expect("root");
    let first = NodeId::parse_str("22222222-2222-4222-8222-222222222222").expect("first");
    let second = NodeId::parse_str("44444444-4444-4444-8444-444444444444").expect("second");
    let (handle, view) = open_files_view(
        cx,
        &core,
        dialogs,
        QueryReply::Ok(QueryResult::FolderListing(FolderListing {
            parent_id: root,
            entries: vec![
                node(first, "A.txt", NodeKind::File),
                node(second, "B.txt", NodeKind::File),
            ],
        })),
    );
    wait_for_files(cx, &core, handle, &view, 2);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click(format!("file-row-{second}"), cx);
    })
    .expect("window");
    assert_eq!(cx.update(|cx| view.read(cx).files.selected), Some(second));

    core.script_query(QueryReply::Ok(QueryResult::FolderListing(FolderListing {
        parent_id: root,
        entries: vec![node(second, "B.txt", NodeKind::File), node(first, "A.txt", NodeKind::File)],
    })));
    cx.update(|cx| {
        view.update(cx, |this, cx| {
            this.load_folder(root, Vec::new(), cx);
        });
    });
    wait_for_files(cx, &core, handle, &view, 2);
    let selected = cx.update(|cx| view.read(cx).selected_entry().map(|entry| entry.name));
    assert_eq!(selected.as_deref(), Some("B.txt"));
}

#[gpui_kit::test]
fn a_non_transfer_operation_does_not_offer_cancel(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    script_boot(&core, SessionState::Unlocked, vec![account()]);
    script_dashboard(&core);
    let root = crate::files::root_id().expect("root");
    core.script_query(QueryReply::Ok(QueryResult::FolderListing(FolderListing {
        parent_id: root,
        entries: Vec::new(),
    })));
    let (handle, _view) = open(cx, &core);
    wait_for_surface(cx, &core, handle, "activity-loaded");
    cx.update_window(handle, |_, window, cx| {
        window.click("0-0", cx);
    })
    .expect("window");
    wait_for_value(cx, &core, handle, "files-breadcrumb", "My files");

    core.script_command_partial(vec![RequestEvent::Accepted]);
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
    let request_id = core.commands().first().expect("command").0;

    cx.update_window(handle, |_, window, cx| {
        window.click("0-0", cx);
        window.render_frame(cx);
        assert!(
            window.try_find(format!("activity-cancel-{request_id}")).is_none(),
            "Cancel is only valid for upload and download"
        );
    })
    .expect("window");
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
    wait_for_surface(cx, &core, handle, "activity-loaded");
    cx.update_window(handle, |_, window, cx| {
        window.click("0-0", cx);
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
    wait_for_surface(cx, &core, handle, "activity-loaded");
    cx.update_window(handle, |_, window, cx| {
        window.click("0-0", cx);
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
    wait_for_surface(cx, &core, handle, "activity-loaded");
    cx.update_window(handle, |_, window, cx| {
        window.click("0-0", cx);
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
fn a_failed_delete_reports_incomplete_deletion(cx: &mut TestAppContext) {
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
    wait_for_surface(cx, &core, handle, "activity-loaded");
    cx.update_window(handle, |_, window, cx| {
        window.click("0-0", cx);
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
        RequestEvent::Failed(ErrorDto::from_protocol_error(ProtocolError::CommandBusClosed)),
    ]);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("files-delete", cx);
    })
    .expect("window");
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("ok", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    cx.run_until_parked();
    assert_eq!(cx.update(|cx| view.read(cx).files.incomplete_delete), Some(file_id));
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("files-delete-incomplete").is_some());
    })
    .expect("window");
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
    wait_for_surface(cx, &core, handle, "activity-loaded");
    cx.update_window(handle, |_, window, cx| {
        window.click("0-0", cx);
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
