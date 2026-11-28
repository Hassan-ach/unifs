use std::fmt;
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use unifs_oauth_kit::{BrowserLauncher, DefaultBrowserLauncher};
use unifs_support::{validate_timestamp, Clock, Rng};
use unifs_types::Timestamp;

use crate::error::AppError;

pub trait LocalFiles: Send + Sync {
    fn read(&self, path: &Path) -> Result<Vec<u8>, AppError>;

    fn write(&self, path: &Path, bytes: &[u8]) -> Result<(), AppError>;

    fn ensure_dir(&self, path: &Path) -> Result<(), AppError>;
}

pub trait Browser: Send + Sync {
    fn open(&self, url: &str) -> Result<(), AppError>;
}

pub struct DecodedVideoFrame {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

pub trait VideoFrameDecoder: Send + Sync {
    fn decode_frame(&self, bytes: &[u8]) -> Result<Option<DecodedVideoFrame>, AppError>;
}

pub struct SystemFiles;

impl LocalFiles for SystemFiles {
    fn read(&self, path: &Path) -> Result<Vec<u8>, AppError> {
        fs::read(path).map_err(|_| AppError::FileRead)
    }

    fn write(&self, path: &Path, bytes: &[u8]) -> Result<(), AppError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|_| AppError::FileWrite)?;
        }
        fs::write(path, bytes).map_err(|_| AppError::FileWrite)
    }

    fn ensure_dir(&self, path: &Path) -> Result<(), AppError> {
        fs::create_dir_all(path).map_err(|_| AppError::FileWrite)
    }
}

pub struct SystemBrowser {
    launcher: Mutex<DefaultBrowserLauncher>,
}

impl SystemBrowser {
    pub fn new() -> Self {
        Self { launcher: Mutex::new(DefaultBrowserLauncher) }
    }
}

impl Default for SystemBrowser {
    fn default() -> Self {
        Self::new()
    }
}

impl Browser for SystemBrowser {
    fn open(&self, url: &str) -> Result<(), AppError> {
        let mut launcher = self.launcher.lock().map_err(|_| AppError::BrowserOpen)?;
        launcher.open(url).map_err(|_| AppError::BrowserOpen)
    }
}

#[derive(Clone)]
pub struct AppRng {
    inner: Arc<Mutex<Box<dyn Rng + Send>>>,
}

impl AppRng {
    pub fn new(rng: Box<dyn Rng + Send>) -> Self {
        Self { inner: Arc::new(Mutex::new(rng)) }
    }

    pub fn system() -> Self {
        Self::new(Box::new(SystemRng))
    }
}

impl Rng for AppRng {
    fn fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), unifs_support::Error> {
        let mut inner =
            self.inner.lock().map_err(|_| unifs_support::Error::entropy_unavailable())?;
        inner.fill_bytes(dest)
    }
}

impl fmt::Debug for AppRng {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("AppRng")
    }
}

pub struct SystemRng;

impl Rng for SystemRng {
    fn fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), unifs_support::Error> {
        getrandom::fill(dest).map_err(|_| unifs_support::Error::entropy_unavailable())
    }
}

pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Result<Timestamp, unifs_support::Error> {
        let elapsed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| unifs_support::Error::invalid_timestamp())?;
        let millis = i64::try_from(elapsed.as_millis())
            .map_err(|_| unifs_support::Error::invalid_timestamp())?;
        validate_timestamp(millis)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_clock_returns_a_valid_timestamp() {
        assert!(SystemClock.now().is_ok());
    }

    #[test]
    fn app_rng_is_cloneable_and_fills_bytes() {
        let mut first = AppRng::system();
        let mut second = first.clone();
        let mut bytes = [0u8; 16];
        assert!(first.fill_bytes(&mut bytes).is_ok());
        assert!(second.fill_bytes(&mut bytes).is_ok());
    }
}

#[cfg(test)]
mod filesystem_tests {
    use super::*;

    fn path(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("unifs-app-test-{name}-{}", uuid::Uuid::new_v4()))
    }

    #[test]
    fn system_files_write_read_and_create_directories() {
        let files = SystemFiles;
        let directory = path("dir");
        files.ensure_dir(&directory).unwrap();
        let file = directory.join("nested").join("file.txt");
        files.write(&file, b"payload").unwrap();
        assert_eq!(files.read(&file).unwrap(), b"payload");
        assert_eq!(files.read(&path("missing")).unwrap_err().code(), "app.file.read");
    }

    #[test]
    fn system_browser_reports_a_failure_without_panicking() {
        let browser = SystemBrowser::new();
        let error = browser.open("not a valid url").unwrap_err();
        assert_eq!(error.code(), "app.browser.open");
    }
}
