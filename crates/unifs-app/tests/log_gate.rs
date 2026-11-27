#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::io;
use std::sync::{Arc, Mutex};

use unifs_protocol::{Command, CommandResult, SecretString};

#[derive(Clone)]
struct Capture(Arc<Mutex<Vec<u8>>>);

impl io::Write for Capture {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().expect("buffer").extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for Capture {
    type Writer = Capture;

    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

#[tokio::test]
async fn logs_never_contain_passwords_keys_or_recovery_keys() {
    let buffer = Arc::new(Mutex::new(Vec::new()));
    let _ = tracing_subscriber::fmt()
        .with_writer(Capture(Arc::clone(&buffer)))
        .with_ansi(false)
        .with_max_level(tracing::Level::TRACE)
        .try_init();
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
    let text = String::from_utf8_lossy(&buffer.lock().expect("buffer")).to_string();
    assert!(text.contains("command.started"), "expected structured command logs");
    assert!(!text.contains(common::PASSWORD));
    for key in keys.keys() {
        assert!(!text.contains(key.expose_secret()));
    }
}
