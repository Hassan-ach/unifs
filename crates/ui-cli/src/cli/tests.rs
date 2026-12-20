use super::*;
use clap::Parser;
use protocol::{JournalKind, JournalState, LogLevel};

#[test]
fn default_socket_path() {
    let cli = Cli::try_parse_from(["unifs-cli", "session", "state"]).expect("parse session state");
    assert_eq!(cli.daemon_socket(), default_socket());
}

#[test]
fn explicit_socket_flag() {
    let cli =
        Cli::try_parse_from(["unifs-cli", "--socket", "/tmp/custom.sock", "session", "state"])
            .expect("parse");
    assert_eq!(cli.daemon_socket(), std::path::PathBuf::from("/tmp/custom.sock"));
}

#[test]
fn existing_global_flags_and_subcommand_still_parse() {
    let cli = Cli::try_parse_from(["unifs-cli", "--socket", "/tmp/unifs.sock", "account", "list"])
        .expect("parse");
    assert_eq!(cli.daemon_socket(), std::path::PathBuf::from("/tmp/unifs.sock"));
    assert!(matches!(cli.command, Some(Commands::Account { action: AccountAction::List })));
}

#[test]
fn account_subcommands_parse() {
    let connect =
        Cli::try_parse_from(["unifs-cli", "account", "connect", "local"]).expect("connect");
    assert!(matches!(
        connect.command,
        Some(Commands::Account { action: AccountAction::Connect { provider } }) if provider == "local"
    ));

    let disconnect =
        Cli::try_parse_from(["unifs-cli", "account", "disconnect", "user@example.com"])
            .expect("disconnect");
    assert!(matches!(
        disconnect.command,
        Some(Commands::Account { action: AccountAction::Disconnect { identifier } })
            if identifier == "user@example.com"
    ));

    let remove = Cli::try_parse_from(["unifs-cli", "account", "remove", "user@example.com"])
        .expect("remove");
    assert!(matches!(
        remove.command,
        Some(Commands::Account { action: AccountAction::Remove { identifier } })
            if identifier == "user@example.com"
    ));
}

#[test]
fn vault_and_recovery_subcommands_parse() {
    let create =
        Cli::try_parse_from(["unifs-cli", "vault", "create", "pw", "encrypted"]).expect("create");
    assert!(matches!(
        create.command,
        Some(Commands::Vault { action: VaultAction::Create { password, encryption } })
            if password == "pw" && encryption == "encrypted"
    ));

    let unlock = Cli::try_parse_from(["unifs-cli", "vault", "unlock", "pw"]).expect("unlock");
    assert!(matches!(
        unlock.command,
        Some(Commands::Vault { action: VaultAction::Unlock { password } }) if password == "pw"
    ));

    let change = Cli::try_parse_from(["unifs-cli", "vault", "change-password", "old", "new"])
        .expect("change-password");
    assert!(matches!(
        change.command,
        Some(Commands::Vault { action: VaultAction::ChangePassword { current, new } })
            if current == "old" && new == "new"
    ));

    let rotate = Cli::try_parse_from(["unifs-cli", "vault", "rotate-key", "pw"]).expect("rotate");
    assert!(matches!(
        rotate.command,
        Some(Commands::Vault { action: VaultAction::RotateKey { password } }) if password == "pw"
    ));

    let status = Cli::try_parse_from(["unifs-cli", "recovery", "status"]).expect("status");
    assert!(matches!(status.command, Some(Commands::Recovery { action: RecoveryAction::Status })));

    let rec_unlock = Cli::try_parse_from(["unifs-cli", "recovery", "unlock", "key123", "newpw"])
        .expect("rec unlock");
    assert!(matches!(
        rec_unlock.command,
        Some(Commands::Recovery {
            action: RecoveryAction::Unlock { recovery_key, new_password }
        }) if recovery_key == "key123" && new_password == "newpw"
    ));

    let regen = Cli::try_parse_from(["unifs-cli", "recovery", "regenerate", "pw"]).expect("regen");
    assert!(matches!(
        regen.command,
        Some(Commands::Recovery { action: RecoveryAction::Regenerate { password } })
            if password == "pw"
    ));

    let confirm = Cli::try_parse_from(["unifs-cli", "recovery", "confirm"]).expect("confirm");
    assert!(matches!(
        confirm.command,
        Some(Commands::Recovery { action: RecoveryAction::Confirm })
    ));

    let ack = Cli::try_parse_from(["unifs-cli", "recovery", "acknowledge"]).expect("ack");
    assert!(matches!(
        ack.command,
        Some(Commands::Recovery { action: RecoveryAction::Acknowledge })
    ));
}

#[test]
fn folder_file_and_node_subcommands_parse() {
    let folder_root = Cli::try_parse_from(["unifs-cli", "folder", "list"]).expect("folder root");
    assert!(matches!(
        folder_root.command,
        Some(Commands::Folder { action: FolderAction::List { name: None } })
    ));

    let folder_create =
        Cli::try_parse_from(["unifs-cli", "folder", "create", "Vacation", "Photos"])
            .expect("folder create");
    assert!(matches!(
        folder_create.command,
        Some(Commands::Folder {
            action: FolderAction::Create { name, parent: Some(parent) }
        }) if name == "Vacation" && parent == "Photos"
    ));

    let file_info = Cli::try_parse_from(["unifs-cli", "file", "info", "notes.txt"]).expect("info");
    assert!(matches!(
        file_info.command,
        Some(Commands::File { action: FileAction::Info { name } }) if name == "notes.txt"
    ));

    let upload = Cli::try_parse_from([
        "unifs-cli",
        "file",
        "upload",
        "a.txt",
        "b.txt",
        "--parent",
        "Photos",
    ])
    .expect("upload");
    assert!(matches!(
        upload.command,
        Some(Commands::File {
            action: FileAction::Upload { paths, parent: Some(parent), detach: false }
        }) if paths == vec!["a.txt", "b.txt"] && parent == "Photos"
    ));

    let download = Cli::try_parse_from(["unifs-cli", "file", "download", "a.txt", "/tmp/a.txt"])
        .expect("download");
    assert!(matches!(
        download.command,
        Some(Commands::File {
            action: FileAction::Download { name, destination, force: false, detach: false }
        }) if name == "a.txt" && destination == "/tmp/a.txt"
    ));

    let forced_download =
        Cli::try_parse_from(["unifs-cli", "file", "download", "a.txt", "/tmp/a.txt", "--force"])
            .expect("forced download");
    assert!(matches!(
        forced_download.command,
        Some(Commands::File { action: FileAction::Download { force: true, .. } })
    ));

    let rename =
        Cli::try_parse_from(["unifs-cli", "node", "rename", "a.txt", "b.txt"]).expect("rename");
    assert!(matches!(
        rename.command,
        Some(Commands::Node { action: NodeAction::Rename { name, new_name, .. } })
            if name == "a.txt" && new_name == "b.txt"
    ));

    let mv = Cli::try_parse_from(["unifs-cli", "node", "move", "b.txt", "Photos"]).expect("move");
    assert!(matches!(
        mv.command,
        Some(Commands::Node { action: NodeAction::Move { name, new_parent, .. } })
            if name == "b.txt" && new_parent == "Photos"
    ));

    let del = Cli::try_parse_from(["unifs-cli", "node", "delete", "b.txt"]).expect("delete");
    assert!(matches!(
        del.command,
        Some(Commands::Node { action: NodeAction::Delete { name, .. } }) if name == "b.txt"
    ));

    let resolve = Cli::try_parse_from(["unifs-cli", "node", "resolve", "Photos", "notes.txt"])
        .expect("resolve");
    assert!(matches!(
        resolve.command,
        Some(Commands::Node { action: NodeAction::Resolve { path } })
            if path == vec!["Photos", "notes.txt"]
    ));

    let search =
        Cli::try_parse_from(["unifs-cli", "node", "search", "notes", "-l", "5"]).expect("search");
    assert!(matches!(
        search.command,
        Some(Commands::Node {
            action: NodeAction::Search { text, limit: Some(5) }
        }) if text == "notes"
    ));
}

fn detach_of(argv: &[&str]) -> bool {
    let cli = Cli::try_parse_from(argv).expect("parse detach case");
    match cli.command {
        Some(Commands::File { action: FileAction::Upload { detach, .. } })
        | Some(Commands::File { action: FileAction::Download { detach, .. } })
        | Some(Commands::Node { action: NodeAction::Rename { detach, .. } })
        | Some(Commands::Node { action: NodeAction::Move { detach, .. } })
        | Some(Commands::Node { action: NodeAction::Delete { detach, .. } }) => detach,
        _ => false,
    }
}

#[test]
fn detach_flags_parse_for_long_running_actions() {
    let cases: [&[&str]; 5] = [
        &["file", "upload", "a.txt"],
        &["file", "download", "a.txt", "/tmp/a.txt"],
        &["node", "rename", "a.txt", "b.txt"],
        &["node", "move", "a.txt", "Photos"],
        &["node", "delete", "a.txt"],
    ];
    for case in cases {
        let mut default = vec!["unifs-cli"];
        default.extend_from_slice(case);
        assert!(!detach_of(&default), "detach must default to false for {case:?}");

        let mut short = default.clone();
        short.push("-d");
        assert!(detach_of(&short), "-d must set detach for {case:?}");

        let mut long = default;
        long.push("--detach");
        assert!(detach_of(&long), "--detach must set detach for {case:?}");
    }
}

#[test]
fn settings_storage_operation_and_completions_parse() {
    let show = Cli::try_parse_from(["unifs-cli", "settings", "show"]).expect("settings show");
    assert!(matches!(show.command, Some(Commands::Settings { action: SettingsAction::Show })));

    let set_enc = Cli::try_parse_from(["unifs-cli", "settings", "set-encryption", "plain"])
        .expect("set-encryption");
    assert!(matches!(
        set_enc.command,
        Some(Commands::Settings {
            action: SettingsAction::SetEncryption { mode }
        }) if mode == "plain"
    ));

    let stats = Cli::try_parse_from(["unifs-cli", "storage", "stats"]).expect("storage stats");
    assert!(matches!(stats.command, Some(Commands::Storage { action: StorageAction::Stats })));

    let ops = Cli::try_parse_from(["unifs-cli", "operation", "list"]).expect("operation list");
    assert!(matches!(ops.command, Some(Commands::Operation { action: OperationAction::List })));

    let cancel = Cli::try_parse_from(["unifs-cli", "operation", "cancel", "req-1"])
        .expect("operation cancel");
    assert!(matches!(
        cancel.command,
        Some(Commands::Operation {
            action: OperationAction::Cancel { target_request_id }
        }) if target_request_id == "req-1"
    ));

    let completions =
        Cli::try_parse_from(["unifs-cli", "completions", "bash"]).expect("completions");
    assert!(matches!(
        completions.command,
        Some(Commands::Completions { shell }) if shell == "bash"
    ));
}

#[test]
fn journal_subcommand_parses_defaults_and_filters() {
    let default = Cli::try_parse_from(["unifs-cli", "journal"]).expect("journal defaults");
    assert!(matches!(
        default.command,
        Some(Commands::Journal { limit: 10, kind: None, state: None })
    ));

    let filtered = Cli::try_parse_from([
        "unifs-cli",
        "journal",
        "--limit",
        "5",
        "--kind",
        "upload",
        "--state",
        "pending",
    ])
    .expect("journal filters");
    assert!(matches!(
        filtered.command,
        Some(Commands::Journal {
            limit: 5,
            kind: Some(JournalKind::Upload),
            state: Some(JournalState::Pending)
        })
    ));

    assert!(Cli::try_parse_from(["unifs-cli", "journal", "--kind", "bogus"]).is_err());
    assert!(Cli::try_parse_from(["unifs-cli", "journal", "--state", "bogus"]).is_err());
}

#[test]
fn logs_subcommand_parses_defaults_and_filters() {
    let default = Cli::try_parse_from(["unifs-cli", "logs"]).expect("logs defaults");
    assert!(matches!(default.command, Some(Commands::Logs { limit: 50, level: None, grep: None })));

    let filtered = Cli::try_parse_from([
        "unifs-cli",
        "logs",
        "--limit",
        "20",
        "--level",
        "warn",
        "--grep",
        "recovery",
    ])
    .expect("logs filters");
    assert!(matches!(
        filtered.command,
        Some(Commands::Logs {
            limit: 20,
            level: Some(LogLevel::Warn),
            grep: Some(grep)
        }) if grep == "recovery"
    ));

    assert!(Cli::try_parse_from(["unifs-cli", "logs", "--level", "bogus"]).is_err());
}
