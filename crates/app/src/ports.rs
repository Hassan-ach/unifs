use std::fmt;
use std::fs;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use oauth_kit::{BrowserLauncher, DefaultBrowserLauncher};
use support::{validate_timestamp, Clock, Rng};
use types::Timestamp;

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

    fn list_dir(&self, path: &Path) -> Result<Vec<std::path::PathBuf>, AppError>;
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

    fn list_dir(&self, path: &Path) -> Result<Vec<std::path::PathBuf>, AppError> {
        let entries = match fs::read_dir(path) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(_) => return Err(AppError::FileRead),
        };
        let mut paths = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|_| AppError::FileRead)?;
            if entry.file_type().map_err(|_| AppError::FileRead)?.is_file() {
                paths.push(entry.path());
            }
        }
        Ok(paths)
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
    fn fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), support::Error> {
        let mut inner = self.inner.lock().map_err(|_| support::Error::entropy_unavailable())?;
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
    fn fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), support::Error> {
        getrandom::fill(dest).map_err(|_| support::Error::entropy_unavailable())
    }
}

pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Result<Timestamp, support::Error> {
        let elapsed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| support::Error::invalid_timestamp())?;
        let millis =
            i64::try_from(elapsed.as_millis()).map_err(|_| support::Error::invalid_timestamp())?;
        validate_timestamp(millis)
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod filesystem_tests;
