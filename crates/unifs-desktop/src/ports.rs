use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use gpui_kit::{App, PathPromptOptions};
use unifs_types::{RequestId, Timestamp};
use unifs_ui_gpui::{Clock, DialogFuture, Error, FileDialogs, IdentifierSource};
use uuid::Uuid;

pub struct DesktopIdentifiers {
    issued: AtomicU64,
}

impl DesktopIdentifiers {
    pub fn new() -> Self {
        Self { issued: AtomicU64::new(0) }
    }

    #[cfg(test)]
    pub fn issued(&self) -> u64 {
        self.issued.load(Ordering::Relaxed)
    }
}

impl Default for DesktopIdentifiers {
    fn default() -> Self {
        Self::new()
    }
}

impl IdentifierSource for DesktopIdentifiers {
    fn next_request_id(&self) -> Result<RequestId, Error> {
        self.issued.fetch_add(1, Ordering::Relaxed);
        Ok(RequestId::from_uuid(Uuid::new_v4()))
    }
}

pub struct DesktopDialogs;

impl FileDialogs for DesktopDialogs {
    fn pick_files(&self, cx: &App) -> DialogFuture<Vec<PathBuf>> {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        Box::pin(async move {
            match receiver.await {
                Ok(Ok(paths)) => Ok(paths),
                Ok(Err(_)) | Err(_) => Err(Error::DialogsFailed),
            }
        })
    }

    fn pick_save_path(&self, cx: &App, suggested_name: &str) -> DialogFuture<PathBuf> {
        let directory = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let receiver = cx.prompt_for_new_path(&directory, Some(suggested_name));
        Box::pin(async move {
            match receiver.await {
                Ok(Ok(path)) => Ok(path),
                Ok(Err(_)) | Err(_) => Err(Error::DialogsFailed),
            }
        })
    }
}

pub struct DesktopClock;

impl Clock for DesktopClock {
    fn now(&self) -> Result<Timestamp, Error> {
        let elapsed =
            SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_| Error::ClockFailed)?;
        let millis = i64::try_from(elapsed.as_millis()).map_err(|_| Error::ClockFailed)?;
        Ok(Timestamp { unix_ms: millis })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_are_distinct_and_counted() {
        let source = DesktopIdentifiers::new();
        let first = source.next_request_id().expect("id");
        let second = source.next_request_id().expect("id");
        assert_ne!(first, second);
        assert_eq!(source.issued(), 2);
    }

    #[test]
    fn the_desktop_clock_reads_the_system_time() {
        let now = DesktopClock.now().expect("time");
        assert!(now.unix_ms > 0);
    }
}
