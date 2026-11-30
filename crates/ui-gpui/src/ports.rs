use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;

use gpui_kit::App;

use types::{ProviderId, RequestId, Timestamp};

use crate::error::Error;

pub trait IdentifierSource: Send + Sync {
    fn next_request_id(&self) -> Result<RequestId, Error>;
}

pub type DialogFuture<T> = Pin<Box<dyn Future<Output = Result<Option<T>, Error>> + 'static>>;

pub trait FileDialogs {
    fn pick_files(&self, cx: &App) -> DialogFuture<Vec<PathBuf>>;

    fn pick_save_path(&self, cx: &App, suggested_name: &str) -> DialogFuture<PathBuf>;
}

/// Reads the size of a file the user selected, before upload.
pub trait FileMetadata: Send + Sync {
    /// The size in bytes, or `None` when it cannot be read.
    fn size(&self, path: &Path) -> Option<u64>;
}

pub trait Clock: Send + Sync {
    fn now(&self) -> Result<Timestamp, Error>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnvironmentInfo {
    pub config_path: PathBuf,
    pub data_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub gdrive_configured: bool,
}

impl EnvironmentInfo {
    pub fn new(
        config_path: PathBuf,
        data_dir: PathBuf,
        cache_dir: PathBuf,
        gdrive_configured: bool,
    ) -> Self {
        Self { config_path, data_dir, cache_dir, gdrive_configured }
    }
}

#[derive(Clone)]
pub struct UiPorts {
    identifiers: Arc<dyn IdentifierSource>,
    dialogs: Arc<dyn FileDialogs>,
    clock: Arc<dyn Clock>,
    provider: ProviderId,
    environment: Option<EnvironmentInfo>,
    metadata: Option<Arc<dyn FileMetadata>>,
}

impl UiPorts {
    pub fn new(
        identifiers: Arc<dyn IdentifierSource>,
        dialogs: Arc<dyn FileDialogs>,
        clock: Arc<dyn Clock>,
        provider: ProviderId,
    ) -> Self {
        Self { identifiers, dialogs, clock, provider, environment: None, metadata: None }
    }

    #[must_use]
    pub fn with_metadata(mut self, metadata: Arc<dyn FileMetadata>) -> Self {
        self.metadata = Some(metadata);
        self
    }

    pub fn metadata(&self) -> Option<&Arc<dyn FileMetadata>> {
        self.metadata.as_ref()
    }

    #[must_use]
    pub fn with_environment(mut self, environment: EnvironmentInfo) -> Self {
        self.environment = Some(environment);
        self
    }

    pub fn environment(&self) -> Option<&EnvironmentInfo> {
        self.environment.as_ref()
    }

    pub fn provider(&self) -> ProviderId {
        self.provider
    }

    pub fn identifiers(&self) -> &Arc<dyn IdentifierSource> {
        &self.identifiers
    }

    pub fn dialogs(&self) -> &Arc<dyn FileDialogs> {
        &self.dialogs
    }

    pub fn clock(&self) -> &Arc<dyn Clock> {
        &self.clock
    }
}

pub fn suggested_file_name(path: &Path) -> String {
    path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{FakeClock, FakeDialogs, FakeIdentifiers};
    use types::ProviderId;

    #[test]
    fn environment_is_carried_through_the_ports() {
        let environment = EnvironmentInfo::new(
            PathBuf::from("/tmp/config.toml"),
            PathBuf::from("/tmp/data"),
            PathBuf::from("/tmp/cache"),
            true,
        );
        let ports = UiPorts::new(
            Arc::new(FakeIdentifiers::sequence()),
            Arc::new(FakeDialogs::new()),
            Arc::new(FakeClock::new(1)),
            ProviderId::Gdrive,
        )
        .with_environment(environment.clone());
        assert_eq!(ports.environment(), Some(&environment));
    }
}
