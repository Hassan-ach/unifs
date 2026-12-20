use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use tracing_appender::non_blocking::{NonBlocking, NonBlockingBuilder, WorkerGuard};

mod filter;

pub use filter::workspace_only;

pub const MAX_LOG_BYTES: u64 = 16 * 1024 * 1024;
pub const MAX_LOG_FILES: usize = 7;
pub const LOG_CHANNEL_CAPACITY: usize = 4096;
const LOG_FILE_STEM: &str = "unifsd";
const LOG_FILE_EXTENSION: &str = "jsonl";

fn log_path(dir: &Path, index: usize) -> PathBuf {
    if index == 0 {
        dir.join(format!("{LOG_FILE_STEM}.{LOG_FILE_EXTENSION}"))
    } else {
        dir.join(format!("{LOG_FILE_STEM}.{index}.{LOG_FILE_EXTENSION}"))
    }
}

pub struct SizeRotatingWriter {
    dir: PathBuf,
    max_bytes: u64,
    max_files: usize,
    file: Option<File>,
    written: u64,
}

impl SizeRotatingWriter {
    pub fn new(dir: impl Into<PathBuf>, max_bytes: u64, max_files: usize) -> io::Result<Self> {
        let dir = dir.into();
        std::fs::create_dir_all(&dir)?;
        let mut writer =
            Self { dir, max_bytes, max_files: max_files.max(1), file: None, written: 0 };
        writer.open_current()?;
        Ok(writer)
    }

    fn open_current(&mut self) -> io::Result<()> {
        let file = OpenOptions::new().create(true).append(true).open(log_path(&self.dir, 0))?;
        self.written = file.metadata()?.len();
        self.file = Some(file);
        Ok(())
    }

    fn rotate(&mut self) -> io::Result<()> {
        if let Some(mut file) = self.file.take() {
            file.flush()?;
        }
        for index in (1..self.max_files).rev() {
            let from = log_path(&self.dir, index - 1);
            if !from.exists() {
                continue;
            }
            let to = log_path(&self.dir, index);
            remove_if_exists(&to)?;
            std::fs::rename(&from, &to)?;
        }
        if self.max_files == 1 {
            remove_if_exists(&log_path(&self.dir, 0))?;
        }
        remove_if_exists(&log_path(&self.dir, self.max_files))?;
        self.open_current()
    }
}

impl Write for SizeRotatingWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let bytes = buf.len() as u64;
        if self.file.is_none() {
            self.open_current()?;
        }
        if self.written > 0 && self.written.saturating_add(bytes) > self.max_bytes {
            self.rotate()?;
        }
        let Some(file) = self.file.as_mut() else {
            return Err(io::Error::other("log file is not open"));
        };
        file.write_all(buf)?;
        self.written = self.written.saturating_add(bytes);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        match self.file.as_mut() {
            Some(file) => file.flush(),
            None => Ok(()),
        }
    }
}

fn remove_if_exists(path: &Path) -> io::Result<()> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

struct LineBufferedWriter<W> {
    inner: W,
    buffer: Vec<u8>,
}

impl<W: Write> LineBufferedWriter<W> {
    fn new(inner: W) -> Self {
        Self { inner, buffer: Vec::new() }
    }
}

impl<W: Write> Write for LineBufferedWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.buffer.extend_from_slice(buf);
        while let Some(position) = self.buffer.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = self.buffer.drain(..=position).collect();
            self.inner.write_all(&line)?;
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

pub fn non_blocking(dir: impl Into<PathBuf>) -> io::Result<(NonBlocking, WorkerGuard)> {
    let writer = SizeRotatingWriter::new(dir, MAX_LOG_BYTES, MAX_LOG_FILES)?;
    let writer = LineBufferedWriter::new(writer);
    Ok(NonBlockingBuilder::default()
        .buffered_lines_limit(LOG_CHANNEL_CAPACITY)
        .thread_name("unifsd-log")
        .finish(writer))
}

#[cfg(test)]
mod tests;
