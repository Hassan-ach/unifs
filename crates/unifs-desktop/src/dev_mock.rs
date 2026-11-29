use std::path::Path;
use std::sync::Arc;

use unifs_app::{sleep_ms, SystemClock, UnifsAppBuilder};
use unifs_provider_api::{Clock, ProviderFuture, QuotaState};
use unifs_provider_mock::{build_dev_factory_with_reporter, MockFactory, PersistReporter, Sleeper};

use crate::StartupFailure;

const MOCK_ALIGNMENT: u64 = 262_144;
const MOCK_TOTAL_BYTES: u64 = 10 * 1024 * 1024 * 1024;

struct AppSleeper;

struct TracingReporter;

impl PersistReporter for TracingReporter {
    fn report(&self, message: &str) {
        tracing::warn!(detail = message, "dev mock provider state problem");
    }
}

impl Sleeper for AppSleeper {
    fn sleep(&self, millis: u64) -> ProviderFuture<'static, ()> {
        Box::pin(async move {
            sleep_ms(millis).await;
            Ok(())
        })
    }
}

pub(crate) fn install(
    builder: UnifsAppBuilder,
    data: &Path,
    delay_ms: u64,
) -> Result<(UnifsAppBuilder, Arc<MockFactory>), StartupFailure> {
    let root = data.join("mock-provider");
    let factory = build_dev_factory_with_reporter(
        Arc::new(SystemClock) as Arc<dyn Clock>,
        MOCK_ALIGNMENT,
        true,
        QuotaState::Finite { total_bytes: MOCK_TOTAL_BYTES, used_bytes: 0 },
        root,
        delay_ms,
        Arc::new(AppSleeper),
        Arc::new(TracingReporter),
    )
    .map_err(|error| StartupFailure {
        detail: format!("Dev mock provider failed: {}", error.code()),
    })?;
    let shared = Arc::new(factory);
    Ok((
        builder.with_provider_factory(
            Arc::clone(&shared) as Arc<dyn unifs_provider_api::ProviderFactory>
        ),
        shared,
    ))
}
