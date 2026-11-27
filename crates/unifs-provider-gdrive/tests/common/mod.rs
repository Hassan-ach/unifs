#![allow(dead_code)]

use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;

use unifs_provider_gdrive::GDriveConfig;
use unifs_support::test_util::SteppedClock;
use unifs_support::{Clock, Error, Rng};
use unifs_types::Timestamp;

#[derive(Clone)]
pub struct TestClock {
    unix_ms: Arc<AtomicI64>,
}

impl TestClock {
    pub fn new(unix_ms: i64) -> Self {
        Self { unix_ms: Arc::new(AtomicI64::new(unix_ms)) }
    }

    pub fn set(&self, unix_ms: i64) {
        self.unix_ms.store(unix_ms, Ordering::SeqCst);
    }

    pub fn advance(&self, delta_ms: i64) {
        self.unix_ms.fetch_add(delta_ms, Ordering::SeqCst);
    }
}

impl Clock for TestClock {
    fn now(&self) -> Result<Timestamp, Error> {
        unifs_support::validate_timestamp(self.unix_ms.load(Ordering::SeqCst))
    }
}

pub fn stepped_clock() -> SteppedClock {
    SteppedClock::new(1_700_000_000_000)
}

pub fn config(server_uri: &str) -> GDriveConfig {
    let mut config = GDriveConfig::new("test-client-id", "test-client-secret");
    config.api_base_url = server_uri.to_owned();
    config.token_base_url = server_uri.to_owned();
    config.consent_base_url = server_uri.to_owned();
    config
}

pub fn fixed_rng(seed: u64) -> Box<dyn Rng + Send> {
    Box::new(unifs_support::test_util::FixedSeedRng::new(seed))
}
