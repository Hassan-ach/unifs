#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::io::{self, Write};
use std::sync::{Arc, Mutex};

use tracing_subscriber::fmt::writer::MakeWriter;

use super::*;

#[derive(Clone, Default)]
struct SharedBuffer(Arc<Mutex<Vec<u8>>>);

impl SharedBuffer {
    fn contents(&self) -> String {
        String::from_utf8(self.0.lock().expect("buffer lock").clone()).expect("utf8")
    }
}

impl Write for SharedBuffer {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.lock().expect("buffer lock").extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for SharedBuffer {
    type Writer = SharedBuffer;

    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

fn capture(event: impl FnOnce()) -> String {
    let buffer = SharedBuffer::default();
    let subscriber = tracing_subscriber::fmt()
        .event_format(JsonEventFormatter)
        .with_writer(buffer.clone())
        .finish();
    tracing::subscriber::with_default(subscriber, event);
    buffer.contents()
}

#[test]
fn json_formatter_writes_one_object_per_line_with_the_event_fields() {
    let output = capture(|| tracing::info!(request_id = "req-42", attempt = 3, "upload started"));
    assert_eq!(output.lines().count(), 1);
    let value: Value = serde_json::from_str(output.lines().next().expect("line")).expect("json");
    assert_eq!(value["level"], "INFO");
    assert_eq!(value["message"], "upload started");
    assert_eq!(value["fields"]["request_id"], "req-42");
    assert_eq!(value["fields"]["attempt"], 3);
    assert!(value["timestamp"].as_str().is_some_and(|text| text.ends_with('Z')));
    assert!(value["target"].as_str().is_some_and(|text| !text.is_empty()));
}

#[test]
fn json_formatter_keeps_odd_field_values_as_text() {
    let output = capture(|| tracing::warn!(ratio = f64::NAN, "odd value"));
    let value: Value = serde_json::from_str(output.lines().next().expect("line")).expect("json");
    assert_eq!(value["fields"]["ratio"], "NaN");
}

#[test]
fn json_formatter_has_an_empty_fields_object_for_message_only_events() {
    let output = capture(|| tracing::info!("only a message"));
    let value: Value = serde_json::from_str(output.lines().next().expect("line")).expect("json");
    assert_eq!(value["fields"], serde_json::json!({}));
}

fn temp_dir(label: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("unifs-logging-{label}-{}", uuid::Uuid::new_v4()))
}

#[test]
fn rotation_keeps_the_configured_number_of_files_and_the_newest_content() {
    let dir = temp_dir("rotation");
    let max_files = 3;
    let mut writer = SizeRotatingWriter::new(&dir, 10, max_files).expect("writer");
    for index in 0..12 {
        writer.write_line(&format!("line-{index:02}\n")).expect("write");
    }
    writer.flush().expect("flush");
    for index in 0..max_files {
        assert!(log_path(&dir, index).exists(), "file {index} should exist");
    }
    assert!(!log_path(&dir, max_files).exists(), "files beyond the limit must be deleted");
    let current = std::fs::read_to_string(log_path(&dir, 0)).expect("current file");
    assert!(current.contains("line-11"));
    for index in 1..max_files {
        let older = std::fs::read_to_string(log_path(&dir, index)).expect("older file");
        assert!(!older.contains("line-11"), "the newest line must only be in the current file");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_new_writer_appends_to_an_existing_log_file() {
    let dir = temp_dir("append");
    let mut first = SizeRotatingWriter::new(&dir, 1024, 3).expect("first writer");
    first.write_line("first\n").expect("write");
    first.flush().expect("flush");
    drop(first);
    let mut second = SizeRotatingWriter::new(&dir, 1024, 3).expect("second writer");
    second.write_line("second\n").expect("write");
    second.flush().expect("flush");
    let contents = std::fs::read_to_string(log_path(&dir, 0)).expect("log file");
    assert!(contents.contains("first") && contents.contains("second"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_channel_writer_drops_lines_instead_of_blocking_when_full() {
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    assert!(sender.try_send(LogMessage::Line("queued\n".to_owned())).is_ok());
    let mut writer = LogLineWriter::new(sender);
    writer.write_all(b"dropped\n").expect("write must not block");
    match receiver.try_recv() {
        Ok(LogMessage::Line(line)) => assert_eq!(line, "queued\n"),
        _ => panic!("expected the queued line"),
    }
    assert!(receiver.try_recv().is_err());
}

#[test]
fn the_guard_flushes_queued_lines_when_dropped() {
    let dir = temp_dir("guard");
    let (handle, guard) = non_blocking(&dir).expect("log writer");
    let mut writer = handle.make_writer();
    writer.write_all(b"{\"message\":\"flushed\"}\n").expect("write");
    drop(writer);
    drop(guard);
    let contents = std::fs::read_to_string(log_path(&dir, 0)).expect("log file");
    assert!(contents.contains("flushed"));
    let _ = std::fs::remove_dir_all(&dir);
}
