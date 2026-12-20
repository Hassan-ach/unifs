#![allow(clippy::expect_used, clippy::panic)]

mod common;

use std::sync::Arc;

use types::RequestId;
use uuid::Uuid;

use app::{AppError, UnifsAppBuilder};
use protocol::ProtocolVersion;
use provider_api::ProviderFactory;
use provider_gdrive::GDriveConfig;

#[test]
fn builder_rejects_zero_bus_capacity() {
    let error = match UnifsAppBuilder::new().with_bus_capacity(0, 1, 1).build() {
        Ok(_) => panic!("zero capacity must fail"),
        Err(error) => error,
    };
    assert_eq!(error.code(), "app.config.bus");
}

fn builder_without_a_provider() -> UnifsAppBuilder {
    UnifsAppBuilder::in_memory()
        .with_config(common::test_config())
        .with_clock(Arc::new(testkit::build_manual_clock(common::START_MS).expect("clock"))
            as Arc<dyn support::Clock>)
        .with_rng(Box::new(testkit::build_fixed_rng(42)))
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
    let command = protocol::CommandEnvelope::new(
        request_id,
        protocol::Command::ConnectAccount {
            provider: types::ProviderId::Gdrive,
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
        protocol::RequestEvent::Failed(error) => {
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
    let credstore: Arc<dyn credstore::CredStore> = harness.credstore.clone();
    let files: Arc<dyn app::LocalFiles> = harness.files.clone();
    let browser: Arc<dyn app::Browser> = harness.browser.clone();
    let mut app = UnifsAppBuilder::in_memory()
        .with_config(common::test_config())
        .with_cache_dir(cache)
        .with_password_at_launch(true)
        .with_provider_factory(
            Arc::clone(&harness.factory) as Arc<dyn provider_api::ProviderFactory>
        )
        .with_clock(Arc::clone(&harness.clock) as Arc<dyn support::Clock>)
        .with_rng(Box::new(testkit::build_fixed_rng(9)))
        .with_credstore(credstore)
        .with_files(files)
        .with_browser(browser)
        .with_bus_capacity(4, 4, 8)
        .build()
        .expect("the builder accepts every documented option");
    app.shutdown();
}

#[test]
fn builder_rejects_local_database_with_a_gdrive_provider() {
    let error = match UnifsAppBuilder::new()
        .with_config(common::test_config())
        .with_local_database(true)
        .with_gdrive(GDriveConfig::new("id", "secret"))
        .build()
    {
        Ok(_) => panic!("a local database with a gdrive provider must fail"),
        Err(error) => error,
    };
    assert_eq!(error.code(), "app.provider.unsupported");
}

#[test]
fn builder_allows_cloud_database_with_a_local_provider() {
    let harness = common::build_harness();
    let mut app = UnifsAppBuilder::in_memory()
        .with_config(common::test_config())
        .with_local_database(false)
        .with_provider_factory(Arc::clone(&harness.factory) as Arc<dyn ProviderFactory>)
        .build()
        .expect("a cloud database with a local provider launches");
    app.shutdown();
}

#[test]
fn builder_accepts_database_without_a_provider() {
    let mut app =
        builder_without_a_provider().build().expect("cloud database without a provider launches");
    app.shutdown();
}

#[tokio::test]
async fn get_settings_reports_configuration_warnings_before_a_vault_exists() {
    let path = std::env::temp_dir().join(format!("unifs-warning-{}.toml", Uuid::new_v4()));
    std::fs::write(&path, "[sync]\npoll_interval = 0\n").expect("write config");
    let warnings = app::load_config_from(&path)
        .warnings
        .iter()
        .map(app::ConfigWarning::sanitized_message)
        .collect();
    let mut app = builder_without_a_provider()
        .with_database_path(Some(common::temp_database_path()))
        .with_config_warnings(warnings)
        .build()
        .expect("app");
    let query = app.handle().query(protocol::Query::GetSettings).expect("query");
    match query.reply_receiver().recv().await.expect("reply") {
        protocol::QueryReply::Ok(protocol::QueryResult::Settings(settings)) => {
            assert_eq!(
                settings.warnings,
                vec!["sync.poll_interval: support.config.out_of_range".to_owned()]
            );
        }
        other => panic!("unexpected reply {other:?}"),
    }
    app.shutdown();
}
