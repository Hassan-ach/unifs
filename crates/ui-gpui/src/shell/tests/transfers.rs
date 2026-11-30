use super::*;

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
    wait_for_surface(cx, &core, handle, "files-upload-submit");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("files-upload-submit", cx);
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
fn a_failed_flag_lookup_does_not_fabricate_a_checksum_reason(cx: &mut TestAppContext) {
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
    core.script_query(QueryReply::Failed(ErrorDto::from_protocol_error(
        ProtocolError::QueryBusClosed,
    )));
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
    assert!(
        cx.update(|cx| view.read(cx).dashboard.flagged.is_empty()),
        "an unknown reason must not be invented as a checksum mismatch"
    );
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
fn a_late_security_result_does_not_mutate_a_replaced_form(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    let (handle, view) = open_security(cx, &core);
    core.script_command_partial(vec![
        RequestEvent::Accepted,
        RequestEvent::Failed(ErrorDto::from_protocol_error(ProtocolError::CommandBusClosed)),
    ]);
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
        window.input("new horse", cx);
        window.click("security-change-submit", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    cx.run_until_parked();
    assert_eq!(core.held_terminals(), 1);

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("security-form-cancel", cx);
    })
    .expect("window");
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("security-change-password", cx);
    })
    .expect("window");
    cx.run_until_parked();

    core.release_terminal();
    cx.run_until_parked();
    assert!(!cx.update(|cx| view.read(cx).security.submitting));
    assert!(cx.update(|cx| view.read(cx).security.failure.is_none()));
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
            Some("Local metadata is re-encrypted and old-key snapshots and copies are deleted. File keys do not change, and old snapshots that still exist remain readable with the old key. Save the new keys that appear next.")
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
fn an_upload_pick_previews_sizes_and_lets_the_user_choose_encryption(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    let dialogs = Arc::new(FakeDialogs::new());
    let path = PathBuf::from("/tmp/report.pdf");
    dialogs.set_pick_files(Some(vec![path.clone()]));
    let metadata = Arc::new(FakeMetadata::new());
    metadata.set(path, Some(2_048));
    let root = crate::files::root_id().expect("root");
    let listing = QueryReply::Ok(QueryResult::FolderListing(FolderListing {
        parent_id: root,
        entries: Vec::new(),
    }));
    let ports = ports_with_dialogs(dialogs).with_metadata(metadata);
    let (handle, _view) = open_files_view_with_ports(cx, &core, ports, listing);
    wait_for_files(cx, &core, handle, &_view, 0);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("files-upload", cx);
    })
    .expect("window");
    wait_for_surface(cx, &core, handle, "files-upload-submit");
    assert!(core.commands().is_empty(), "the pick must not submit before confirmation");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("files-upload-size").value(), Some("1 file · 2.0 KiB"));
        window.click("files-upload-encrypt", cx);
    })
    .expect("window");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("files-upload-submit", cx);
    })
    .expect("window");
    cx.run_until_parked();
    core.pump();
    cx.run_until_parked();
    let command = core.commands().first().expect("upload command").1.clone();
    match command {
        Command::UploadFiles { encryption, paths, .. } => {
            assert_eq!(encryption, Some(EncryptionMode::Encrypted));
            assert_eq!(paths, vec![PathBuf::from("/tmp/report.pdf")]);
        }
        other => panic!("unexpected command {other:?}"),
    }
}

#[gpui_kit::test]
fn a_password_change_failure_after_submission_offers_only_both_password_options(
    cx: &mut TestAppContext,
) {
    let core = FakeCore::new();
    let (handle, _view) = open_security(cx, &core);
    core.script_command(vec![
        RequestEvent::Accepted,
        RequestEvent::Failed(ErrorDto::from_protocol_error(ProtocolError::CommandBusClosed)),
    ]);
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
            window.find("security-notice").value(),
            Some("Password change may have succeeded. Try your new password first, then your old one.")
        );
        assert!(window.try_find("security-current-password").is_none());
        assert!(window.try_find("security-error").is_none());
    })
    .expect("window");
}

#[gpui_kit::test]
fn security_separates_unacknowledged_keys_from_missing_copies(cx: &mut TestAppContext) {
    let core = FakeCore::new();
    let (handle, view) = open_security(cx, &core);
    cx.update(|cx| {
        view.update(cx, |this, _| {
            this.dashboard.copies = Some((5, 5));
            this.dashboard.acknowledged = Some(false);
        });
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("security-unacknowledged").is_some());
        assert_eq!(window.find("security-copies").value(), Some("Recovery copies present: 5 of 5"));
    })
    .expect("window");
    cx.update(|cx| {
        view.update(cx, |this, _| {
            this.dashboard.copies = Some((3, 5));
            this.dashboard.acknowledged = Some(false);
        });
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("security-unacknowledged").is_none());
    })
    .expect("window");
}
