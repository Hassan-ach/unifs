#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::io::Write;

use tracing_subscriber::fmt::writer::MakeWriter;

use super::*;

fn temp_dir(label: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("unifs-logging-{label}-{}", uuid::Uuid::new_v4()))
}

#[test]
fn rotation_keeps_the_configured_number_of_files_and_the_newest_content() {
    let dir = temp_dir("rotation");
    let max_files = 3;
    let mut writer = SizeRotatingWriter::new(&dir, 10, max_files).expect("writer");
    for index in 0..12 {
        writer.write_all(format!("line-{index:02}\n").as_bytes()).expect("write");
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
    first.write_all(b"first\n").expect("write");
    first.flush().expect("flush");
    drop(first);
    let mut second = SizeRotatingWriter::new(&dir, 1024, 3).expect("second writer");
    second.write_all(b"second\n").expect("write");
    second.flush().expect("flush");
    let contents = std::fs::read_to_string(log_path(&dir, 0)).expect("log file");
    assert!(contents.contains("first") && contents.contains("second"));
    let _ = std::fs::remove_dir_all(&dir);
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

#[test]
fn rotation_happens_between_lines_not_inside_one() {
    let dir = temp_dir("line-boundary");
    let mut writer = LineBufferedWriter::new(SizeRotatingWriter::new(&dir, 10, 3).expect("writer"));
    writer.write_all(b"first\n").expect("write");
    writer.write_all(b"sec").expect("write");
    writer.flush().expect("flush");
    assert_eq!(std::fs::read_to_string(log_path(&dir, 0)).expect("current file"), "first\n");
    writer.write_all(b"ond\n").expect("write");
    writer.flush().expect("flush");
    assert_eq!(std::fs::read_to_string(log_path(&dir, 0)).expect("current file"), "second\n");
    assert_eq!(std::fs::read_to_string(log_path(&dir, 1)).expect("older file"), "first\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_line_larger_than_the_limit_is_written_whole() {
    let dir = temp_dir("oversized");
    let mut writer = LineBufferedWriter::new(SizeRotatingWriter::new(&dir, 10, 3).expect("writer"));
    writer.write_all(b"small\n").expect("write");
    let long = format!("{}\n", "x".repeat(32));
    writer.write_all(long.as_bytes()).expect("write");
    writer.flush().expect("flush");
    assert_eq!(std::fs::read_to_string(log_path(&dir, 0)).expect("current file"), long);
    assert_eq!(std::fs::read_to_string(log_path(&dir, 1)).expect("older file"), "small\n");
    let _ = std::fs::remove_dir_all(&dir);
}
