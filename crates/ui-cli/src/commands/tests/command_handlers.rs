use protocol::{ErrorCode, ErrorContext, ErrorDto, QueryResult};
use types::ErrorKind;

use crate::backend;
use crate::cli::{
    AccountAction, FileAction, FolderAction, NodeAction, OperationAction, RecoveryAction,
    SessionAction, SettingsAction, StorageAction, VaultAction,
};
use crate::commands::resolve::{
    resolve_account, resolve_file, resolve_folder, resolve_node, root_node_id,
};
use crate::commands::run_subcommand;
use crate::Commands;

use super::harness::{build_daemon_core, next_test_dir};

#[test]
fn format_command_error_includes_hints_for_known_codes() {
    let exists = backend::format_command_error(&ErrorDto::new(
        ErrorCode::new("app.account.exists").expect("valid code"),
        ErrorKind::NotFound,
        ErrorContext::default(),
    ));
    assert!(exists.contains("already connected"));

    let internal = backend::format_command_error(&ErrorDto::new(
        ErrorCode::new("provider.internal").expect("valid code"),
        ErrorKind::Bug,
        ErrorContext::default(),
    ));
    assert!(internal.contains("RUST_LOG=provider_gdrive=debug"));

    let vault_exists = backend::format_command_error(&ErrorDto::new(
        ErrorCode::new("app.vault.exists").expect("valid code"),
        ErrorKind::NotFound,
        ErrorContext::default(),
    ));
    assert!(vault_exists.contains("A vault already exists"));

    let invalid_password = backend::format_command_error(&ErrorDto::new(
        ErrorCode::new("app.vault.invalid_password").expect("valid code"),
        ErrorKind::UserActionRequired,
        ErrorContext::default(),
    ));
    assert!(invalid_password.contains("A vault was found, but the password did not match"));

    let vault_not_found = backend::format_command_error(&ErrorDto::new(
        ErrorCode::new("app.vault.not_found").expect("valid code"),
        ErrorKind::NotFound,
        ErrorContext::default(),
    ));
    assert!(vault_not_found.contains("No vault was found for the connected account"));

    let other = backend::format_command_error(&ErrorDto::new(
        ErrorCode::new("app.other").expect("valid code"),
        ErrorKind::NotFound,
        ErrorContext::default(),
    ));
    assert!(other.contains("code=app.other"));
}

#[test]
fn run_subcommand_exercises_account_vault_recovery_and_node_commands() {
    let data_dir = next_test_dir();
    let core = build_daemon_core(data_dir.clone());

    run_subcommand(&core.core, Commands::Account { action: AccountAction::List })
        .expect("empty account list");
    run_subcommand(&core.core, Commands::Session { action: SessionAction::State })
        .expect("session state before vault");

    let invalid_provider = run_subcommand(
        &core.core,
        Commands::Account { action: AccountAction::Connect { provider: "unknown".to_owned() } },
    );
    assert!(invalid_provider.is_err());

    let no_vault_err =
        run_subcommand(&core.core, Commands::Folder { action: FolderAction::List { name: None } })
            .expect_err("requires vault");
    assert!(no_vault_err.contains("no local vault state"));
    assert!(no_vault_err.contains("unifs-cli vault unlock"));

    run_subcommand(
        &core.core,
        Commands::Account { action: AccountAction::Connect { provider: "local".to_owned() } },
    )
    .expect("connect local");
    run_subcommand(&core.core, Commands::Account { action: AccountAction::List })
        .expect("populated account list");

    let missing_account = resolve_account(&core.core, "nonexistent-account");
    assert!(missing_account.is_err());

    run_subcommand(
        &core.core,
        Commands::Vault {
            action: VaultAction::Create {
                password: "pw-1".to_owned(),
                encryption: "encrypted".to_owned(),
            },
        },
    )
    .expect("create vault");
    run_subcommand(
        &core.core,
        Commands::Vault { action: VaultAction::Unlock { password: "pw-1".to_owned() } },
    )
    .expect("unlock vault");
    run_subcommand(&core.core, Commands::Session { action: SessionAction::State })
        .expect("session state unlocked");

    run_subcommand(&core.core, Commands::Recovery { action: RecoveryAction::Status })
        .expect("recovery status");
    run_subcommand(
        &core.core,
        Commands::Recovery { action: RecoveryAction::Regenerate { password: "pw-1".to_owned() } },
    )
    .expect("regenerate recovery keys");
    run_subcommand(&core.core, Commands::Recovery { action: RecoveryAction::Confirm })
        .expect("confirm recovery keys");
    run_subcommand(&core.core, Commands::Recovery { action: RecoveryAction::Acknowledge })
        .expect("acknowledge recovery keys");
    run_subcommand(
        &core.core,
        Commands::Vault {
            action: VaultAction::ChangePassword {
                current: "pw-1".to_owned(),
                new: "pw-2".to_owned(),
            },
        },
    )
    .expect("change password");
    run_subcommand(
        &core.core,
        Commands::Vault { action: VaultAction::RotateKey { password: "pw-2".to_owned() } },
    )
    .expect("rotate vault key");

    run_subcommand(&core.core, Commands::Settings { action: SettingsAction::Show })
        .expect("show settings");
    run_subcommand(
        &core.core,
        Commands::Settings { action: SettingsAction::SetEncryption { mode: "plain".to_owned() } },
    )
    .expect("set encryption default");
    run_subcommand(&core.core, Commands::Storage { action: StorageAction::Stats })
        .expect("storage stats");
    run_subcommand(&core.core, Commands::Operation { action: OperationAction::List })
        .expect("operation list");

    let bad_op_id = run_subcommand(
        &core.core,
        Commands::Operation {
            action: OperationAction::Cancel { target_request_id: "not-a-uuid".to_owned() },
        },
    );
    assert!(bad_op_id.is_err());

    let missing_op = run_subcommand(
        &core.core,
        Commands::Operation {
            action: OperationAction::Cancel {
                target_request_id: "00000000-0000-0000-0000-000000000000".to_owned(),
            },
        },
    );
    assert!(missing_op.is_err());

    run_subcommand(
        &core.core,
        Commands::Folder { action: FolderAction::Create { parent: None, name: "docs".to_owned() } },
    )
    .expect("create docs folder");
    run_subcommand(
        &core.core,
        Commands::Folder {
            action: FolderAction::Create {
                parent: Some("docs".to_owned()),
                name: "sub".to_owned(),
            },
        },
    )
    .expect("create nested folder");
    run_subcommand(&core.core, Commands::Folder { action: FolderAction::List { name: None } })
        .expect("list root folder");
    run_subcommand(
        &core.core,
        Commands::Folder { action: FolderAction::List { name: Some("docs".to_owned()) } },
    )
    .expect("list docs folder");

    let upload_src = data_dir.join("hello.txt");
    std::fs::write(&upload_src, b"hello unifs").expect("write upload source");
    run_subcommand(
        &core.core,
        Commands::File {
            action: FileAction::Upload {
                parent: None,
                paths: vec![upload_src.to_string_lossy().into_owned()],
                detach: false,
            },
        },
    )
    .expect("upload file");
    run_subcommand(
        &core.core,
        Commands::File { action: FileAction::Info { name: "hello.txt".to_owned() } },
    )
    .expect("file info");

    let download_dst = data_dir.join("downloaded.txt");
    run_subcommand(
        &core.core,
        Commands::File {
            action: FileAction::Download {
                name: "hello.txt".to_owned(),
                destination: download_dst.to_string_lossy().into_owned(),
                force: false,
                detach: false,
            },
        },
    )
    .expect("download file");
    assert_eq!(std::fs::read(&download_dst).expect("read downloaded"), b"hello unifs");

    run_subcommand(&core.core, Commands::Node { action: NodeAction::Resolve { path: vec![] } })
        .expect("resolve root path");
    run_subcommand(
        &core.core,
        Commands::Node { action: NodeAction::Resolve { path: vec!["hello.txt".to_owned()] } },
    )
    .expect("resolve file path");
    run_subcommand(
        &core.core,
        Commands::Node { action: NodeAction::Search { text: "hello".to_owned(), limit: Some(5) } },
    )
    .expect("search");
    run_subcommand(
        &core.core,
        Commands::Node {
            action: NodeAction::Rename {
                name: "hello.txt".to_owned(),
                new_name: "renamed.txt".to_owned(),
                detach: false,
            },
        },
    )
    .expect("rename");
    run_subcommand(
        &core.core,
        Commands::Node {
            action: NodeAction::Move {
                name: "renamed.txt".to_owned(),
                new_parent: "docs".to_owned(),
                detach: false,
            },
        },
    )
    .expect("move");

    assert!(resolve_folder(&core.core, root_node_id(), "missing-dir").is_err());
    assert!(resolve_file(&core.core, root_node_id(), "missing-file").is_err());
    assert!(resolve_node(&core.core, root_node_id(), "missing-node").is_err());

    run_subcommand(
        &core.core,
        Commands::Node { action: NodeAction::Delete { name: "docs".to_owned(), detach: false } },
    )
    .expect("delete docs");

    let accounts_handle = backend::query_accounts(&core.core).expect("query accounts");
    let accounts_res =
        backend::wait_for_query_result(&accounts_handle, std::time::Duration::from_secs(5))
            .expect("accounts result");
    let identifier = match accounts_res {
        QueryResult::Accounts(list) => {
            list.accounts.first().expect("account").display_identifier.clone()
        }
        other => panic!("unexpected result: {other:?}"),
    };
    let regen_handle = backend::submit_regenerate_recovery_keys(&core.core, "pw-2".to_owned())
        .expect("submit regenerate");
    let regen_event =
        backend::wait_for_command_terminal(&regen_handle, std::time::Duration::from_secs(120))
            .expect("regenerate terminal");
    let recovery_key = match regen_event {
        protocol::RequestEvent::Completed(protocol::CommandResult::RecoveryKeysRegenerated {
            keys,
        }) => keys.keys().first().expect("recovery key").expose_secret().to_owned(),
        other => panic!("unexpected regenerate result: {other:?}"),
    };
    run_subcommand(
        &core.core,
        Commands::Recovery {
            action: RecoveryAction::Unlock { recovery_key, new_password: "pw-3".to_owned() },
        },
    )
    .expect("unlock with recovery key");

    let disconnect_err = run_subcommand(
        &core.core,
        Commands::Account { action: AccountAction::Disconnect { identifier: identifier.clone() } },
    );
    assert!(disconnect_err.is_err());
    let remove_err = run_subcommand(
        &core.core,
        Commands::Account { action: AccountAction::Remove { identifier } },
    );
    assert!(remove_err.is_err());
}
