use std::path::Path;

use crate::builder::UnifsAppBuilder;
use crate::config_file::{load_config, ConfigWarning};
pub struct BootstrapResult {
    pub app: crate::UnifsApp,
    pub warnings: Vec<ConfigWarning>,
}

#[cfg(feature = "dev-local-provider")]
use provider_api::QuotaState;
#[cfg(feature = "dev-local-provider")]
use provider_local::{build_dev_factory_with_reporter, PersistReporter, Sleeper};

#[cfg(feature = "dev-local-provider")]
use crate::ports::{SystemClock, SystemRng};

#[cfg(feature = "dev-local-provider")]
struct SilentReporter;

#[cfg(feature = "dev-local-provider")]
impl PersistReporter for SilentReporter {
    fn report(&self, _message: &str) {}
}

#[cfg(feature = "dev-local-provider")]
struct SystemSleeper;

#[cfg(feature = "dev-local-provider")]
impl Sleeper for SystemSleeper {
    fn sleep(&self, millis: u64) -> provider_api::ProviderFuture<'static, ()> {
        Box::pin(async move {
            crate::sleep_ms(millis).await;
            Ok(())
        })
    }
}

#[cfg(feature = "dev-local-provider")]
const LOCAL_TOTAL_BYTES: u64 = 10 * 1024 * 1024 * 1024;
#[cfg(feature = "dev-local-provider")]
const LOCAL_ROOT_NAME: &str = "local-provider";
#[cfg(feature = "dev-local-provider")]
const LOCAL_ALIGNMENT: u64 = 262_144;

fn secure_data_dir(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        Ok(())
    }
}

pub fn bootstrap_daemon(data_dir: &Path) -> Result<BootstrapResult, Box<dyn std::error::Error>> {
    std::fs::create_dir_all(data_dir).map_err(|error| {
        Box::new(std::io::Error::other(format!("create data dir {data_dir:?}: {error}")))
            as Box<dyn std::error::Error>
    })?;
    secure_data_dir(data_dir).map_err(|error| {
        Box::new(std::io::Error::other(format!("secure data dir {data_dir:?}: {error}")))
            as Box<dyn std::error::Error>
    })?;

    let loaded = load_config();
    for warning in &loaded.warnings {
        tracing::warn!(warning = %warning.message(), "configuration warning");
    }

    let database_path = data_dir.join("unifs.sqlite");
    let cache_dir = data_dir.join("cache");
    let log_dir = data_dir.join("logs");

    let mut builder = UnifsAppBuilder::daemon()
        .with_config(loaded.config)
        .with_config_warnings(
            loaded.warnings.iter().map(ConfigWarning::sanitized_message).collect(),
        )
        .with_database_path(Some(database_path))
        .with_cache_dir(cache_dir)
        .with_log_dir(log_dir);

    if let Some(gdrive_config) = loaded.gdrive {
        builder = builder.with_gdrive(gdrive_config);
    }

    #[cfg(feature = "dev-local-provider")]
    {
        use provider_api::ProviderFactory;
        use std::sync::Arc;

        let root = data_dir.join(LOCAL_ROOT_NAME);
        let factory = build_dev_factory_with_reporter(
            Arc::new(SystemClock) as Arc<dyn support::Clock>,
            LOCAL_ALIGNMENT,
            true,
            QuotaState::Finite { total_bytes: LOCAL_TOTAL_BYTES, used_bytes: 0 },
            root,
            loaded.local_authorize_delay_ms,
            Arc::new(SystemSleeper),
            Box::new(SystemRng),
            Arc::new(SilentReporter),
        )?;
        builder = builder.with_provider_factory(Arc::new(factory) as Arc<dyn ProviderFactory>);
        builder = builder.with_local_database(true);
    }

    let app = builder.build().map_err(|error| Box::new(error) as Box<dyn std::error::Error>)?;

    Ok(BootstrapResult { app, warnings: loaded.warnings })
}
