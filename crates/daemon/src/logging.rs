#![allow(dead_code)]

use std::fmt;
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};
use std::thread::JoinHandle;

use serde_json::{Map, Value};
use tracing::field::{Field, Visit};
use tracing::{Event, Subscriber};
use tracing_subscriber::fmt::format::Writer;
use tracing_subscriber::fmt::time::{FormatTime, SystemTime};
use tracing_subscriber::fmt::{FmtContext, FormatEvent, FormatFields, MakeWriter};
use tracing_subscriber::registry::LookupSpan;

pub const MAX_LOG_BYTES: u64 = 16 * 1024 * 1024;
pub const MAX_LOG_FILES: usize = 7;
pub const LOG_CHANNEL_CAPACITY: usize = 4096;
const LOG_FILE_STEM: &str = "unifsd";
const LOG_FILE_EXTENSION: &str = "jsonl";

#[derive(Debug, Default, Clone, Copy)]
pub struct JsonEventFormatter;

impl<S, N> FormatEvent<S, N> for JsonEventFormatter
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
{
    fn format_event(
        &self,
        _ctx: &FmtContext<'_, S, N>,
        mut writer: Writer<'_>,
        event: &Event<'_>,
    ) -> fmt::Result {
        let metadata = event.metadata();
        let mut fields = Map::new();
        event.record(&mut JsonFieldVisitor { fields: &mut fields });
        let message =
            fields.remove("message").map(JsonFieldVisitor::value_to_string).unwrap_or_default();
        let mut record = Map::new();
        record.insert("timestamp".to_owned(), Value::from(timestamp()));
        record.insert("level".to_owned(), Value::from(metadata.level().as_str()));
        record.insert("target".to_owned(), Value::from(metadata.target()));
        record.insert("message".to_owned(), Value::from(message));
        record.insert("fields".to_owned(), Value::Object(fields));
        let line = serde_json::to_string(&Value::Object(record)).map_err(|_| fmt::Error)?;
        writeln!(writer, "{line}")
    }
}

fn timestamp() -> String {
    let mut text = String::new();
    let mut writer = Writer::new(&mut text);
    let _ = SystemTime.format_time(&mut writer);
    text
}

struct JsonFieldVisitor<'a> {
    fields: &'a mut Map<String, Value>,
}

impl JsonFieldVisitor<'_> {
    fn insert(&mut self, field: &Field, value: Value) {
        self.fields.insert(field.name().to_owned(), value);
    }

    fn value_to_string(value: Value) -> String {
        match value {
            Value::String(text) => text,
            other => other.to_string(),
        }
    }
}

impl Visit for JsonFieldVisitor<'_> {
    fn record_f64(&mut self, field: &Field, value: f64) {
        let value = serde_json::Number::from_f64(value)
            .map(Value::Number)
            .unwrap_or_else(|| Value::String(value.to_string()));
        self.insert(field, value);
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        self.insert(field, Value::from(value));
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        self.insert(field, Value::from(value));
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.insert(field, Value::from(value));
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        self.insert(field, Value::from(value));
    }

    fn record_error(&mut self, field: &Field, value: &(dyn std::error::Error + 'static)) {
        self.insert(field, Value::from(value.to_string()));
    }

    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        self.insert(field, Value::from(format!("{value:?}")));
    }
}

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

    pub fn write_line(&mut self, line: &str) -> io::Result<()> {
        let bytes = line.len() as u64;
        if self.file.is_none() {
            self.open_current()?;
        }
        if self.written > 0 && self.written.saturating_add(bytes) > self.max_bytes {
            self.rotate()?;
        }
        let Some(file) = self.file.as_mut() else {
            return Err(io::Error::other("log file is not open"));
        };
        file.write_all(line.as_bytes())?;
        self.written = self.written.saturating_add(bytes);
        Ok(())
    }

    pub fn flush(&mut self) -> io::Result<()> {
        match self.file.as_mut() {
            Some(file) => file.flush(),
            None => Ok(()),
        }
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

fn remove_if_exists(path: &Path) -> io::Result<()> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

enum LogMessage {
    Line(String),
    Shutdown,
}

pub struct LogHandle {
    sender: SyncSender<LogMessage>,
}

impl<'a> MakeWriter<'a> for LogHandle {
    type Writer = LogLineWriter;

    fn make_writer(&'a self) -> Self::Writer {
        LogLineWriter::new(self.sender.clone())
    }
}

pub struct LogLineWriter {
    sender: SyncSender<LogMessage>,
    buffer: String,
}

impl LogLineWriter {
    fn new(sender: SyncSender<LogMessage>) -> Self {
        Self { sender, buffer: String::new() }
    }

    fn send_or_drop(&self, line: String) {
        match self.sender.try_send(LogMessage::Line(line)) {
            Ok(()) | Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => {}
        }
    }
}

impl Write for LogLineWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.buffer.push_str(&String::from_utf8_lossy(buf));
        while let Some(position) = self.buffer.find('\n') {
            let line = self.buffer.drain(..=position).collect();
            self.send_or_drop(line);
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        if !self.buffer.is_empty() {
            let line = std::mem::take(&mut self.buffer);
            self.send_or_drop(line);
        }
        Ok(())
    }
}

impl Drop for LogLineWriter {
    fn drop(&mut self) {
        let _ = self.flush();
    }
}

pub struct WorkerGuard {
    sender: Option<SyncSender<LogMessage>>,
    worker: Option<JoinHandle<()>>,
}

impl Drop for WorkerGuard {
    fn drop(&mut self) {
        if let Some(sender) = self.sender.take() {
            let _ = sender.send(LogMessage::Shutdown);
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

pub fn non_blocking(dir: impl Into<PathBuf>) -> io::Result<(LogHandle, WorkerGuard)> {
    let mut writer = SizeRotatingWriter::new(dir, MAX_LOG_BYTES, MAX_LOG_FILES)?;
    let (sender, receiver) = sync_channel(LOG_CHANNEL_CAPACITY);
    let worker = std::thread::Builder::new()
        .name("unifsd-log".to_owned())
        .spawn(move || worker_loop(&mut writer, receiver))?;
    Ok((
        LogHandle { sender: sender.clone() },
        WorkerGuard { sender: Some(sender), worker: Some(worker) },
    ))
}

fn worker_loop(writer: &mut SizeRotatingWriter, receiver: Receiver<LogMessage>) {
    while let Ok(message) = receiver.recv() {
        match message {
            LogMessage::Line(line) => {
                if let Err(error) = writer.write_line(&line) {
                    eprintln!("unifsd log writer failed: {error}");
                }
            }
            LogMessage::Shutdown => break,
        }
    }
    if let Err(error) = writer.flush() {
        eprintln!("unifsd log writer flush failed: {error}");
    }
}

#[cfg(test)]
mod tests;
