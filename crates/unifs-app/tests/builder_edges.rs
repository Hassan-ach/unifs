#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

mod common;

use std::sync::Arc;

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

#[test]
fn builder_requires_a_provider() {
    let error = match UnifsAppBuilder::new().build() {
        Ok(_) => panic!("a missing provider must fail"),
        Err(error) => error,
    };
    assert_eq!(error.code(), "app.config.provider");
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
