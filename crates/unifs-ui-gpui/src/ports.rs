use std::path::{Path, PathBuf};
use std::sync::Arc;

use unifs_types::{RequestId, Timestamp};

use crate::error::Error;

pub trait IdentifierSource: Send + Sync {
    fn next_request_id(&self) -> Result<RequestId, Error>;
}

pub trait FileDialogs: Send + Sync {
    fn pick_files(&self) -> Result<Option<Vec<PathBuf>>, Error>;

    fn pick_save_path(&self, suggested_name: &str) -> Result<Option<PathBuf>, Error>;
}

pub trait Clock: Send + Sync {
    fn now(&self) -> Result<Timestamp, Error>;
}

#[derive(Clone)]
pub struct UiPorts {
    identifiers: Arc<dyn IdentifierSource>,
    dialogs: Arc<dyn FileDialogs>,
    clock: Arc<dyn Clock>,
}

impl UiPorts {
    pub fn new(
        identifiers: Arc<dyn IdentifierSource>,
        dialogs: Arc<dyn FileDialogs>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self { identifiers, dialogs, clock }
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
