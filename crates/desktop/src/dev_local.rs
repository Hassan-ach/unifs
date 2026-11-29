use std::path::{Path, PathBuf};
use std::sync::Arc;

use app::{sleep_ms, SystemClock, SystemRng, UnifsAppBuilder};
use provider_api::{Clock, ProviderFuture, QuotaState};
use provider_local::{build_dev_factory_with_reporter, MockFactory, PersistReporter, Sleeper};

use crate::StartupFailure;

const LOCAL_ALIGNMENT: u64 = 262_144;
const LOCAL_TOTAL_BYTES: u64 = 10 * 1024 * 1024 * 1024;
const LOCAL_ROOT: &str = "local-provider";
const LEGACY_ROOT: &str = "mock-provider";

fn provider_root(data: &Path) -> Result<PathBuf, StartupFailure> {
    let root = data.join(LOCAL_ROOT);
    let legacy = data.join(LEGACY_ROOT);
    if !root.exists() && legacy.exists() {
        std::fs::rename(&legacy, &root).map_err(|error| StartupFailure {
            detail: format!(
                "Could not migrate {} to {}: {error}",
                legacy.display(),
                root.display()
            ),
        })?;
    }
    Ok(root)
}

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
    let root = provider_root(data)?;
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

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    fn base(label: &str) -> PathBuf {
        let id = COUNTER.fetch_add(1, Ordering::SeqCst);
        let base = std::env::temp_dir()
            .join(format!("unifs-dev-root-{label}-{}-{id}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        base
    }

    #[test]
    fn a_legacy_provider_directory_is_migrated_once() {
        let base = base("migrate");
        let legacy = base.join(LEGACY_ROOT);
        std::fs::create_dir_all(&legacy).expect("legacy root");
        std::fs::write(legacy.join("marker"), b"kept").expect("legacy marker");

        let root = provider_root(&base).expect("migration");
        assert_eq!(root, base.join(LOCAL_ROOT));
        assert!(root.join("marker").exists());
        assert!(!legacy.exists());

        let second = provider_root(&base).expect("second open");
        assert_eq!(second, root);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn a_new_provider_directory_is_left_alone() {
        let base = base("new");
        let root = base.join(LOCAL_ROOT);
        std::fs::create_dir_all(&root).expect("new root");

        assert_eq!(provider_root(&base).expect("open"), root);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn an_existing_new_directory_wins_over_a_legacy_one() {
        let base = base("both");
        let legacy = base.join(LEGACY_ROOT);
        std::fs::create_dir_all(&legacy).expect("legacy root");
        std::fs::write(legacy.join("legacy-marker"), b"old").expect("legacy marker");
        let root = base.join(LOCAL_ROOT);
        std::fs::create_dir_all(&root).expect("new root");
        std::fs::write(root.join("new-marker"), b"new").expect("new marker");

        assert_eq!(provider_root(&base).expect("open"), root);
        assert!(root.join("new-marker").exists());
        assert!(legacy.join("legacy-marker").exists());
        let _ = std::fs::remove_dir_all(base);
    }
}
