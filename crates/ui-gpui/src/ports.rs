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

pub trait Clock: Send + Sync {
    fn now(&self) -> Result<Timestamp, Error>;
}

#[derive(Clone)]
pub struct UiPorts {
    identifiers: Arc<dyn IdentifierSource>,
    dialogs: Arc<dyn FileDialogs>,
    clock: Arc<dyn Clock>,
    provider: ProviderId,
}

impl UiPorts {
    pub fn new(
        identifiers: Arc<dyn IdentifierSource>,
        dialogs: Arc<dyn FileDialogs>,
        clock: Arc<dyn Clock>,
        provider: ProviderId,
    ) -> Self {
        Self { identifiers, dialogs, clock, provider }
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
