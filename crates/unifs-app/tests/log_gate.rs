#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::io;
use std::sync::{Arc, Mutex, OnceLock};

use tokio::sync::MutexGuard;
use unifs_credstore::CredStore;
use unifs_protocol::{Command, CommandResult, SecretString};

static LOG_SINK: Mutex<Option<Arc<Mutex<Vec<u8>>>>> = Mutex::new(None);
static LOG_TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
static LOG_SUBSCRIBER: OnceLock<()> = OnceLock::new();

struct SinkWriter;

impl io::Write for SinkWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let sink = LOG_SINK.lock().expect("log sink");
        if let Some(buffer) = sink.as_ref() {
            buffer.lock().expect("log buffer").extend_from_slice(bytes);
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for SinkWriter {
    type Writer = SinkWriter;

    fn make_writer(&'a self) -> Self::Writer {
        SinkWriter
    }
}

struct CapturedLogs {
    buffer: Arc<Mutex<Vec<u8>>>,
    _turn: MutexGuard<'static, ()>,
}

impl CapturedLogs {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.buffer.lock().expect("log buffer")).to_string()
    }
}

impl Drop for CapturedLogs {
    fn drop(&mut self) {
        *LOG_SINK.lock().expect("log sink") = None;
    }
}

async fn start_log_capture() -> CapturedLogs {
    LOG_SUBSCRIBER.get_or_init(|| {
        let _ = tracing_subscriber::fmt()
            .with_writer(SinkWriter)
            .with_ansi(false)
            .with_max_level(tracing::Level::TRACE)
            .try_init();
    });
    let turn = LOG_TURN.lock().await;
    let buffer = Arc::new(Mutex::new(Vec::new()));
    *LOG_SINK.lock().expect("log sink") = Some(Arc::clone(&buffer));
    CapturedLogs { buffer, _turn: turn }
}

#[tokio::test]
async fn logs_never_contain_passwords_keys_or_recovery_keys() {
    let capture = start_log_capture().await;
    let harness = common::build_harness();
    harness
        .submit_and_wait(Command::ConnectAccount {
            provider: unifs_types::ProviderId::Gdrive,
            reconnect_account_id: None,
        })
        .await;
    harness
        .submit_and_wait(Command::CreateVault {
            password: SecretString::new(common::PASSWORD),
            encryption_default: unifs_types::EncryptionMode::Plain,
        })
        .await;
    let events = harness
        .submit_and_wait(Command::RegenerateRecoveryKeys {
            password: SecretString::new(common::PASSWORD),
        })
        .await;
    let keys = match common::completed(&events) {
        CommandResult::RecoveryKeysRegenerated { keys } => keys.clone(),
        other => panic!("unexpected result {other:?}"),
    };
    let text = capture.text();
    assert!(text.contains("command.started"), "expected structured command logs");
    assert!(!text.contains(common::PASSWORD));
    for key in keys.keys() {
        assert!(!text.contains(key.expose_secret()));
    }
}

#[tokio::test]
async fn a_failed_rollback_cleanup_is_logged_with_the_node_id() {
    let capture = start_log_capture().await;
    let harness = common::build_harness();
    let connected = harness
        .submit_and_wait(Command::ConnectAccount {
            provider: unifs_types::ProviderId::Gdrive,
            reconnect_account_id: None,
        })
        .await;
    let account_id = match common::completed(&connected) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    let created = harness
        .submit_and_wait(Command::CreateVault {
            password: SecretString::new(common::PASSWORD),
            encryption_default: unifs_types::EncryptionMode::Plain,
        })
        .await;
    let vault_id = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => *vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    let slot = unifs_credstore::CredentialSlot::oauth_account(vault_id, account_id);
    let credentials = harness.credstore.load(&slot).expect("credentials").expect("present");
    harness
        .factory
        .arm_failure_after(
            credentials.as_bytes(),
            "begin_upload",
            "provider.quota_exceeded",
            Some(1500),
            1,
        )
        .expect("arm");
    harness.files.put("/in/blocked.txt", b"blocked");
    let events = harness
        .submit_and_wait(Command::UploadFiles {
            parent_id: unifs_types::NodeId::from_uuid(uuid::Uuid::nil()),
            paths: vec![std::path::PathBuf::from("/in/blocked.txt")],
            encryption: None,
        })
        .await;
    let error = common::failed(&events);
    assert_eq!(error.code.as_str(), "provider.quota_exceeded");
    let text = capture.text();
    assert!(text.contains("rollback cleanup failed"), "the swallowed cleanup must be logged");
    assert!(!text.contains("/in/blocked.txt"), "paths never appear in logs");
}

#[tokio::test]
async fn a_failed_poll_is_logged_with_its_error_code() {
    let capture = start_log_capture().await;
    let harness = common::build_harness();
    let connected = harness
        .submit_and_wait(Command::ConnectAccount {
            provider: unifs_types::ProviderId::Gdrive,
            reconnect_account_id: None,
        })
        .await;
    let account_id = match common::completed(&connected) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    let created = harness
        .submit_and_wait(Command::CreateVault {
            password: SecretString::new(common::PASSWORD),
            encryption_default: unifs_types::EncryptionMode::Plain,
        })
        .await;
    let vault_id = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => *vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    let slot = unifs_credstore::CredentialSlot::oauth_account(vault_id, account_id);
    let credentials = harness.credstore.load(&slot).expect("credentials").expect("present");
    harness
        .factory
        .arm_failure(credentials.as_bytes(), "list_page", "provider.transient", None)
        .expect("arm");
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let text = capture.text();
    assert!(text.contains("poll failed"), "a failed poll must be observable in the logs");
    assert!(text.contains("provider.transient"), "the stable error code must appear");
}

#[tokio::test]
async fn a_failed_compaction_is_logged_with_its_error_code() {
    let capture = start_log_capture().await;
    let config = unifs_support::build_config([
        ("sync.poll_interval", unifs_support::ConfigValue::U64(3_600_000)),
        ("transport.max_retries", unifs_support::ConfigValue::U32(1)),
        ("transport.piece_size", unifs_support::ConfigValue::U32(1)),
        ("placement.headroom", unifs_support::ConfigValue::U64(0)),
        ("argon2.memory_kib", unifs_support::ConfigValue::U32(19_456)),
        ("argon2.iterations", unifs_support::ConfigValue::U32(2)),
        ("argon2.parallelism", unifs_support::ConfigValue::U32(1)),
        ("compaction.max_records", unifs_support::ConfigValue::U32(1)),
    ])
    .expect("config");
    let harness = common::build_harness_with_config(config);
    let connected = harness
        .submit_and_wait(Command::ConnectAccount {
            provider: unifs_types::ProviderId::Gdrive,
            reconnect_account_id: None,
        })
        .await;
    let account_id = match common::completed(&connected) {
        CommandResult::AccountConnected { account } => account.account_id,
        other => panic!("unexpected result {other:?}"),
    };
    let created = harness
        .submit_and_wait(Command::CreateVault {
            password: SecretString::new(common::PASSWORD),
            encryption_default: unifs_types::EncryptionMode::Plain,
        })
        .await;
    let vault_id = match common::completed(&created) {
        CommandResult::VaultCreated { vault_id, .. } => *vault_id,
        other => panic!("unexpected result {other:?}"),
    };
    harness
        .submit_and_wait(Command::UnlockVault { password: SecretString::new(common::PASSWORD) })
        .await;
    let slot = unifs_credstore::CredentialSlot::oauth_account(vault_id, account_id);
    let credentials = harness.credstore.load(&slot).expect("credentials").expect("present");
    harness
        .factory
        .arm_failure(credentials.as_bytes(), "delete_object", "provider.transient", None)
        .expect("arm");
    let events = harness
        .submit_and_wait(Command::CreateFolder {
            parent_id: unifs_types::NodeId::from_uuid(uuid::Uuid::nil()),
            name: "Docs".to_owned(),
        })
        .await;
    assert!(matches!(common::completed(&events), CommandResult::FolderCreated { .. }));
    let text = capture.text();
    assert!(
        text.contains("compaction failed"),
        "a failed compaction must be observable in the logs"
    );
    assert!(text.contains("provider.transient"), "the stable error code must appear");
}
