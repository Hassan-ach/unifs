use super::*;
use clap::Parser;

#[test]
fn default_socket_path() {
    let cli = Cli::try_parse_from(["unifs-cli", "session-state"]).expect("parse session-state");
    assert_eq!(cli.daemon_socket(), default_socket());
}

#[test]
fn explicit_socket_flag() {
    let cli = Cli::try_parse_from(["unifs-cli", "--socket", "/tmp/custom.sock", "session-state"])
        .expect("parse");
    assert_eq!(cli.daemon_socket(), std::path::PathBuf::from("/tmp/custom.sock"));
}

#[test]
fn existing_global_flags_and_subcommand_still_parse() {
    let cli = Cli::try_parse_from(["unifs-cli", "--socket", "/tmp/unifs.sock", "accounts"])
        .expect("parse");
    assert_eq!(cli.daemon_socket(), std::path::PathBuf::from("/tmp/unifs.sock"));
    assert!(matches!(cli.command, Some(Commands::Accounts)));
}
