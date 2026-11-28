use std::fmt;
use std::fs;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use unifs_oauth_kit::{BrowserLauncher, DefaultBrowserLauncher};
use unifs_support::{validate_timestamp, Clock, Rng};
use unifs_types::Timestamp;

use crate::error::AppError;

pub trait ReadHandle: Send {
    fn read(&mut self, out: &mut [u8]) -> Result<usize, AppError>;
}

pub trait WriteHandle: Send {
    fn write_all(&mut self, bytes: &[u8]) -> Result<(), AppError>;

    fn finish(self: Box<Self>) -> Result<(), AppError>;
}

pub trait LocalFiles: Send + Sync {
    fn read(&self, path: &Path) -> Result<Vec<u8>, AppError>;

    fn write(&self, path: &Path, bytes: &[u8]) -> Result<(), AppError>;

    fn ensure_dir(&self, path: &Path) -> Result<(), AppError>;

    fn open_read(&self, path: &Path) -> Result<Box<dyn ReadHandle>, AppError>;

    fn open_write(&self, path: &Path) -> Result<Box<dyn WriteHandle>, AppError>;

    fn size(&self, path: &Path) -> Result<u64, AppError>;

    fn rename(&self, from: &Path, to: &Path) -> Result<(), AppError>;

    fn remove(&self, path: &Path) -> Result<(), AppError>;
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

struct SystemRead {
    file: fs::File,
}

impl ReadHandle for SystemRead {
    fn read(&mut self, out: &mut [u8]) -> Result<usize, AppError> {
        self.file.read(out).map_err(|_| AppError::FileRead)
    }
}

struct SystemWrite {
    file: fs::File,
}

impl WriteHandle for SystemWrite {
    fn write_all(&mut self, bytes: &[u8]) -> Result<(), AppError> {
        self.file.write_all(bytes).map_err(|_| AppError::FileWrite)
    }

    fn finish(mut self: Box<Self>) -> Result<(), AppError> {
        self.file.flush().map_err(|_| AppError::FileWrite)
    }
}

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

    fn open_read(&self, path: &Path) -> Result<Box<dyn ReadHandle>, AppError> {
        let file = fs::File::open(path).map_err(|_| AppError::FileRead)?;
        Ok(Box::new(SystemRead { file }))
    }

    fn open_write(&self, path: &Path) -> Result<Box<dyn WriteHandle>, AppError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|_| AppError::FileWrite)?;
        }
        let file = fs::File::create(path).map_err(|_| AppError::FileWrite)?;
        Ok(Box::new(SystemWrite { file }))
    }

    fn size(&self, path: &Path) -> Result<u64, AppError> {
        let metadata = fs::metadata(path).map_err(|_| AppError::FileRead)?;
        Ok(metadata.len())
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), AppError> {
        fs::rename(from, to).map_err(|_| AppError::FileWrite)
    }

    fn remove(&self, path: &Path) -> Result<(), AppError> {
        match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err(AppError::FileWrite),
        }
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
    fn system_file_handles_stream_rename_and_remove() {
        let files = SystemFiles;
        let directory = path("handles");
        files.ensure_dir(&directory).unwrap();
        let source = directory.join("source.bin");
        {
            let mut handle = files.open_write(&source).unwrap();
            handle.write_all(b"first").unwrap();
            handle.write_all(b"-second").unwrap();
            handle.finish().unwrap();
        }
        assert_eq!(files.size(&source).unwrap(), 12);
        {
            let mut handle = files.open_read(&source).unwrap();
            let mut buffer = [0u8; 5];
            assert_eq!(handle.read(&mut buffer).unwrap(), 5);
            assert_eq!(&buffer, b"first");
        }
        let target = directory.join("target.bin");
        files.rename(&source, &target).unwrap();
        assert_eq!(files.read(&target).unwrap(), b"first-second");
        files.remove(&target).unwrap();
        files.remove(&target).unwrap();
    }

    #[test]
    fn system_browser_reports_a_failure_without_panicking() {
        let browser = SystemBrowser::new();
        let error = browser.open("not a valid url").unwrap_err();
        assert_eq!(error.code(), "app.browser.open");
    }
}
