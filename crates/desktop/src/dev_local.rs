use std::path::Path;
use std::sync::Arc;

use app::{sleep_ms, SystemClock, SystemRng, UnifsAppBuilder};
use provider_api::{Clock, ProviderFuture, QuotaState};
use provider_local::{build_dev_factory_with_reporter, MockFactory, PersistReporter, Sleeper};

use crate::StartupFailure;

const LOCAL_ALIGNMENT: u64 = 262_144;
const LOCAL_TOTAL_BYTES: u64 = 10 * 1024 * 1024 * 1024;

struct AppSleeper;

struct TracingReporter;

impl PersistReporter for TracingReporter {
    fn report(&self, message: &str) {
        tracing::warn!(detail = message, "dev local provider state problem");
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
        LOCAL_ALIGNMENT,
        true,
        QuotaState::Finite { total_bytes: LOCAL_TOTAL_BYTES, used_bytes: 0 },
        root,
        delay_ms,
        Arc::new(AppSleeper),
        Box::new(SystemRng),
        Arc::new(TracingReporter),
    )
    .map_err(|error| StartupFailure {
        detail: format!("Dev local provider failed: {}", error.code()),
    })?;
    let shared = Arc::new(factory);
    Ok((
        builder
            .with_local_database(true)
            .with_provider_factory(Arc::clone(&shared) as Arc<dyn provider_api::ProviderFactory>),
        shared,
    ))
}
