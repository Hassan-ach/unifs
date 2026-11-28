#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::path::PathBuf;

use common::{decoded, round_trip};
use unifs_protocol::{Command, CommandEnvelope, CommandKind, SecretString};
use unifs_types::{AccountId, EncryptionMode, NodeId, ProviderId, RequestId};

const SECRET_FIXTURE: &str = include_str!("fixtures/secret_value.txt");

fn node(raw: &str) -> NodeId {
    NodeId::parse_str(raw).unwrap()
}

fn account() -> AccountId {
    AccountId::parse_str("11111111-1111-4111-8111-111111111111").unwrap()
}

fn request() -> RequestId {
    RequestId::parse_str("44444444-4444-4444-8444-444444444444").unwrap()
}

fn password() -> SecretString {
    SecretString::new(SECRET_FIXTURE.trim())
}

fn command_samples() -> Vec<(Command, CommandKind)> {
    vec![
        (
            Command::ConnectAccount {
                provider: ProviderId::Gdrive,
                reconnect_account_id: Some(account()),
            },
            CommandKind::ConnectAccount,
        ),
        (Command::DisconnectAccount { account_id: account() }, CommandKind::DisconnectAccount),
        (Command::RemoveAccount { account_id: account() }, CommandKind::RemoveAccount),
        (
            Command::CreateVault {
                password: password(),
                encryption_default: EncryptionMode::Encrypted,
            },
            CommandKind::CreateVault,
        ),
        (Command::UnlockVault { password: password() }, CommandKind::UnlockVault),
        (
            Command::UnlockWithRecoveryKey { recovery_key: password(), new_password: password() },
            CommandKind::UnlockWithRecoveryKey,
        ),
        (
            Command::ChangePassword { current_password: password(), new_password: password() },
            CommandKind::ChangePassword,
        ),
        (
            Command::RegenerateRecoveryKeys { password: password() },
            CommandKind::RegenerateRecoveryKeys,
        ),
        (Command::ConfirmRecoveryKeysSaved, CommandKind::ConfirmRecoveryKeysSaved),
        (Command::RotateVaultKey { password: password() }, CommandKind::RotateVaultKey),
        (
            Command::UploadFiles {
                parent_id: node("22222222-2222-4222-8222-222222222222"),
                paths: vec![PathBuf::from("/tmp/one.bin"), PathBuf::from("/tmp/two.bin")],
                encryption: Some(EncryptionMode::Encrypted),
            },
            CommandKind::UploadFiles,
        ),
        (
            Command::DownloadFile {
                file_id: node("22222222-2222-4222-8222-222222222222"),
                destination: PathBuf::from("/tmp/download.bin"),
            },
            CommandKind::DownloadFile,
        ),
        (
            Command::CreateFolder {
                parent_id: node("22222222-2222-4222-8222-222222222222"),
                name: "Photos".to_owned(),
            },
            CommandKind::CreateFolder,
        ),
        (
            Command::Rename {
                node_id: node("22222222-2222-4222-8222-222222222222"),
                new_name: "Holiday".to_owned(),
            },
            CommandKind::Rename,
        ),
        (
            Command::Move {
                node_id: node("22222222-2222-4222-8222-222222222222"),
                new_parent_id: node("55555555-5555-4555-8555-555555555555"),
            },
            CommandKind::Move,
        ),
        (
            Command::Delete { node_id: node("22222222-2222-4222-8222-222222222222") },
            CommandKind::Delete,
        ),
        (
            Command::SetEncryptionDefault { mode: EncryptionMode::Plain },
            CommandKind::SetEncryptionDefault,
        ),
        (Command::CancelOperation { target_request_id: request() }, CommandKind::CancelOperation),
    ]
}

#[test]
fn every_command_kind_matches_its_variant() {
    for (command, kind) in command_samples() {
        assert_eq!(command.kind(), kind);
    }
}

#[test]
fn every_command_round_trips() {
    for (command, _) in command_samples() {
        round_trip(&command);
        let restored: Command = decoded(&command);
        assert_eq!(restored.kind(), command.kind());
    }
}

#[test]
fn command_encoding_uses_the_command_tag() {
    let command = Command::Delete { node_id: node("22222222-2222-4222-8222-222222222222") };
    let mut bytes = Vec::new();
    ciborium::into_writer(&command, &mut bytes).unwrap();
    let value: ciborium::Value = ciborium::from_reader(bytes.as_slice()).unwrap();
    let map = value.as_map().unwrap();
    let tag_key = ciborium::Value::Text("command".to_owned());
    let tag_value =
        map.iter().find(|(key, _)| key == &tag_key).map(|(_, value)| value.clone()).unwrap();
    assert_eq!(tag_value, ciborium::Value::Text("Delete".to_owned()));
    assert!(map.iter().any(|(key, _)| key == &ciborium::Value::Text("payload".to_owned())));
}

#[test]
fn exactly_the_six_secret_bearing_commands_are_flagged() {
    let secret_kinds: Vec<CommandKind> = command_samples()
        .into_iter()
        .filter(|(command, _)| command.contains_secret())
        .map(|(_, kind)| kind)
        .collect();
    assert_eq!(
        secret_kinds,
        vec![
            CommandKind::CreateVault,
            CommandKind::UnlockVault,
            CommandKind::UnlockWithRecoveryKey,
            CommandKind::ChangePassword,
            CommandKind::RegenerateRecoveryKeys,
            CommandKind::RotateVaultKey,
        ]
    );
}

#[test]
fn secret_bearing_command_debug_never_contains_the_value() {
    let text = SECRET_FIXTURE.trim();
    for (command, kind) in command_samples() {
        if kind == CommandKind::CreateVault
            || kind == CommandKind::UnlockVault
            || kind == CommandKind::UnlockWithRecoveryKey
            || kind == CommandKind::ChangePassword
            || kind == CommandKind::RegenerateRecoveryKeys
            || kind == CommandKind::RotateVaultKey
        {
            let rendered = format!("{command:?}");
            assert!(!rendered.contains(text), "leaked secret from {kind:?}");
            assert!(rendered.contains("[redacted]"));
        }
    }
}

#[test]
fn secret_bearing_command_serialization_never_contains_the_value() {
    let text = SECRET_FIXTURE.trim();
    for (command, _) in command_samples() {
        if command.contains_secret() {
            let mut bytes = Vec::new();
            ciborium::into_writer(&command, &mut bytes).unwrap();
            let rendered = String::from_utf8_lossy(&bytes);
            assert!(!rendered.contains(text), "leaked secret from {command:?}");
            assert!(rendered.contains("[secret]"), "missing placeholder for {command:?}");
        }
    }
    let envelope = CommandEnvelope::new(request(), Command::UnlockVault { password: password() });
    let mut bytes = Vec::new();
    ciborium::into_writer(&envelope, &mut bytes).unwrap();
    let rendered = String::from_utf8_lossy(&bytes);
    assert!(!rendered.contains(text), "the envelope leaked the secret");
    assert!(rendered.contains("[secret]"), "the envelope missed the placeholder");
}

#[test]
fn envelope_carries_and_returns_the_request_identifier() {
    let envelope = CommandEnvelope::new(
        request(),
        Command::Delete { node_id: node("22222222-2222-4222-8222-222222222222") },
    );
    assert_eq!(envelope.request_id(), request());
    assert_eq!(envelope.command().kind(), CommandKind::Delete);
}

#[test]
fn envelope_round_trips_with_identifier_and_command() {
    let envelope = CommandEnvelope::new(
        request(),
        Command::UnlockVault { password: SecretString::new(SECRET_FIXTURE.trim()) },
    );
    round_trip(&envelope);
    let restored: CommandEnvelope = decoded(&envelope);
    assert_eq!(restored.request_id(), request());
    assert_eq!(restored.command().kind(), CommandKind::UnlockVault);
}

#[test]
fn envelope_into_parts_returns_both_halves() {
    let envelope =
        CommandEnvelope::new(request(), Command::CancelOperation { target_request_id: request() });
    let (request_id, command) = envelope.into_parts();
    assert_eq!(request_id, request());
    assert_eq!(command.kind(), CommandKind::CancelOperation);
}

#[test]
fn envelope_decode_requires_a_request_identifier() {
    let envelope = CommandEnvelope::new(
        request(),
        Command::Delete { node_id: node("22222222-2222-4222-8222-222222222222") },
    );
    let mut bytes = Vec::new();
    ciborium::into_writer(&envelope, &mut bytes).unwrap();
    let mut value: ciborium::Value = ciborium::from_reader(bytes.as_slice()).unwrap();
    match &mut value {
        ciborium::Value::Map(entries) => {
            entries.retain(|(key, _)| key != &ciborium::Value::Text("request_id".to_owned()));
        }
        other => panic!("unexpected envelope encoding {other:?}"),
    }
    let mut stripped = Vec::new();
    ciborium::into_writer(&value, &mut stripped).unwrap();
    assert!(ciborium::from_reader::<CommandEnvelope, _>(stripped.as_slice()).is_err());
}
