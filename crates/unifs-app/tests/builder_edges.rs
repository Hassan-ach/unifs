#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

mod common;

use std::sync::Arc;

use unifs_types::RequestId;
use uuid::Uuid;

use unifs_app::{AppError, UnifsAppBuilder};
use unifs_protocol::ProtocolVersion;
use unifs_provider_gdrive::GDriveConfig;

#[test]
fn builder_rejects_zero_bus_capacity() {
    let error = match UnifsAppBuilder::new().with_bus_capacity(0, 1, 1).build() {
        Ok(_) => panic!("zero capacity must fail"),
        Err(error) => error,
    };
    assert_eq!(error.code(), "app.config.bus");
}

fn builder_without_a_provider() -> UnifsAppBuilder {
    UnifsAppBuilder::new()
        .with_config(common::test_config())
        .with_database_path(None)
        .with_clock(Arc::new(unifs_testkit::build_manual_clock(common::START_MS).expect("clock"))
            as Arc<dyn unifs_support::Clock>)
        .with_rng(Box::new(unifs_testkit::build_fixed_rng(42)))
        .with_credstore(Arc::new(unifs_credstore::MemoryCredStore::new()))
        .with_files(Arc::new(common::MemoryFiles::new()))
        .with_browser(Arc::new(common::RecordingBrowser::new()))
        .with_bus_capacity(16, 16, 16)
}

#[test]
fn builder_launches_without_a_drive_configuration() {
    let mut app = builder_without_a_provider().build().expect("app launches without Drive");
    app.shutdown();
}

#[tokio::test]
async fn connect_account_reports_the_missing_drive_configuration() {
    let app = builder_without_a_provider().build().expect("app");
    let handle = app.handle();
    let request_id = RequestId::from_uuid(Uuid::new_v4());
    let command = unifs_protocol::CommandEnvelope::new(
        request_id,
        unifs_protocol::Command::ConnectAccount {
            provider: unifs_types::ProviderId::Gdrive,
            reconnect_account_id: None,
        },
    );
    let request = handle.submit(command).expect("submit");
    let terminal = loop {
        if let Some(event) = request.try_next_event().expect("stream") {
            if event.is_terminal() {
                break event;
            }
        }
        tokio::task::yield_now().await;
    };
    match terminal {
        unifs_protocol::RequestEvent::Failed(error) => {
            assert_eq!(error.code.as_str(), "app.config.gdrive_missing");
        }
        other => panic!("unexpected terminal event {other:?}"),
    }
}

#[test]
fn builder_rejects_an_incomplete_drive_configuration() {
    let error = match UnifsAppBuilder::new().with_gdrive(GDriveConfig::new("", "secret")).build() {
        Ok(_) => panic!("an incomplete Drive configuration must fail"),
        Err(error) => error,
    };
    assert_eq!(error.code(), "app.config.gdrive");
}

#[test]
fn application_error_codes_kinds_and_debug_stay_stable() {
    let errors = [
        AppError::MissingProvider,
        AppError::InvalidGDrive,
        AppError::GdriveNotConfigured,
        AppError::InvalidBus,
        AppError::RebaseConflict,
        AppError::SyncPaused,
        AppError::QueryLimit,
        AppError::BrowserOpen,
        AppError::VaultLocked,
        AppError::InvalidPassword,
        AppError::RecoveryInvalidKey,
        AppError::VaultCorrupt,
        AppError::FileFlagged,
    ];
    for error in errors {
        assert!(!error.code().is_empty());
        let _ = error.kind();
        let rendered = format!("{error} {error:?}");
        assert_eq!(rendered.split_whitespace().next(), Some(error.code()));
    }
}

#[test]
fn builder_accepts_the_documented_options() {
    let harness = common::build_harness();
    assert_eq!(harness.app.protocol_version(), ProtocolVersion(1));
    let cache = std::env::temp_dir().join("unifs-app-builder-cache");
    let credstore: Arc<dyn unifs_credstore::CredStore> = harness.credstore.clone();
    let files: Arc<dyn unifs_app::LocalFiles> = harness.files.clone();
    let browser: Arc<dyn unifs_app::Browser> = harness.browser.clone();
    let mut app = UnifsAppBuilder::new()
        .with_config(common::test_config())
        .with_database_path(None)
        .with_cache_dir(cache)
        .with_password_at_launch(true)
        .with_provider_factory(
            Arc::clone(&harness.factory) as Arc<dyn unifs_provider_api::ProviderFactory>
        )
        .with_clock(Arc::clone(&harness.clock) as Arc<dyn unifs_support::Clock>)
        .with_rng(Box::new(unifs_testkit::build_fixed_rng(9)))
        .with_credstore(credstore)
        .with_files(files)
        .with_browser(browser)
        .with_bus_capacity(4, 4, 8)
        .build()
        .expect("the builder accepts every documented option");
    app.shutdown();
}
