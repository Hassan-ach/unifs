use super::*;
use clap::Parser;

#[test]
fn default_socket_path() {
    let cli = Cli::try_parse_from(["unifs-cli", "session-state"]).expect("parse session-state");
    assert_eq!(cli.daemon_socket(), default_socket());
    assert!(cli.resolved_daemon_token().is_none());
}

#[test]
fn explicit_socket_flag() {
    let cli = Cli::try_parse_from(["unifs-cli", "--socket", "/tmp/custom.sock", "session-state"])
        .expect("parse");
    assert_eq!(cli.daemon_socket(), std::path::PathBuf::from("/tmp/custom.sock"));
}

#[test]
fn explicit_daemon_token_flag() {
    let cli = Cli::try_parse_from(["unifs-cli", "--daemon-token", "secret-flag", "session-state"])
        .expect("parse");
    assert_eq!(cli.resolved_daemon_token().as_deref(), Some("secret-flag"));
}

#[test]
fn daemon_token_from_env_when_flag_missing() {
    let token = resolve_daemon_token(&None, || Some("secret-env".into()));
    assert_eq!(token.as_deref(), Some("secret-env"));
    let cli = Cli::try_parse_from(["unifs-cli", "session-state"]).expect("parse");
    assert!(cli.daemon_token.is_none());
    let token = resolve_daemon_token(&cli.daemon_token, || Some("secret-env".into()));
    assert_eq!(token.as_deref(), Some("secret-env"));
}

#[test]
fn daemon_token_flag_takes_precedence_over_env() {
    let cli = Cli::try_parse_from(["unifs-cli", "--daemon-token", "from-flag", "session-state"])
        .expect("parse");
    let token = resolve_daemon_token(&cli.daemon_token, || Some("from-env".into()));
    assert_eq!(token.as_deref(), Some("from-flag"));
}

#[test]
fn existing_global_flags_and_subcommand_still_parse() {
    let cli = Cli::try_parse_from(["unifs-cli", "--socket", "/tmp/unifs.sock", "accounts"])
        .expect("parse");
    assert_eq!(cli.daemon_socket(), std::path::PathBuf::from("/tmp/unifs.sock"));
    assert!(matches!(cli.command, Some(Commands::Accounts)));
}
