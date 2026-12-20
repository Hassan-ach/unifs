#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::io::Write;
use std::sync::{Arc, Mutex};

use tracing::{Event, Level, Subscriber};
use tracing_subscriber::fmt::writer::MakeWriter;
use tracing_subscriber::layer::{Context, Layer, SubscriberExt};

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

const APP_TARGET: &str = "app::files::upload";
const STORAGE_TARGET: &str = "storage::upload";
const EXTERNAL_TARGETS: [&str; 4] =
    ["hyper_util::client", "keyring", "tungstenite::protocol", "reqwest::connect"];
const ALL_LEVELS: [Level; 5] = [Level::TRACE, Level::DEBUG, Level::INFO, Level::WARN, Level::ERROR];

type Recorded = Vec<(String, Level)>;

#[derive(Clone, Default)]
struct Recorder {
    recorded: Arc<Mutex<Recorded>>,
}

impl Recorder {
    fn events(&self) -> Recorded {
        self.recorded.lock().expect("recorder lock").clone()
    }
}

impl<S: Subscriber> Layer<S> for Recorder {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        let metadata = event.metadata();
        self.recorded
            .lock()
            .expect("recorder lock")
            .push((metadata.target().to_owned(), *metadata.level()));
    }
}

fn capture(rust_log: Option<&str>, emit: impl FnOnce()) -> (Recorded, Recorded) {
    let stderr = Recorder::default();
    let file = Recorder::default();
    let subscriber = tracing_subscriber::registry()
        .with(workspace_only(rust_log))
        .with(stderr.clone())
        .with(file.clone());
    tracing::subscriber::with_default(subscriber, emit);
    (stderr.events(), file.events())
}

macro_rules! emit_target {
    ($target:literal) => {
        tracing::trace!(target: $target, "filter test event");
        tracing::debug!(target: $target, "filter test event");
        tracing::info!(target: $target, "filter test event");
        tracing::warn!(target: $target, "filter test event");
        tracing::error!(target: $target, "filter test event");
    };
}

fn emit_all() {
    emit_target!("app::files::upload");
    emit_target!("storage::upload");
    emit_target!("hyper_util::client");
    emit_target!("keyring");
    emit_target!("tungstenite::protocol");
    emit_target!("reqwest::connect");
}

fn levels(events: &Recorded, target: &str) -> Vec<Level> {
    events.iter().filter(|(recorded, _)| recorded == target).map(|(_, level)| *level).collect()
}

fn assert_workspace_levels(events: &Recorded, expected: &[Level]) {
    assert_eq!(levels(events, APP_TARGET), expected);
    assert_eq!(levels(events, STORAGE_TARGET), expected);
}

fn assert_external_suppressed(events: &Recorded) {
    for target in EXTERNAL_TARGETS {
        assert!(levels(events, target).is_empty(), "{target} must be suppressed");
    }
}

#[test]
fn unset_rust_log_keeps_workspace_info_and_above_on_both_layers() {
    let (stderr, file) = capture(None, emit_all);
    assert_eq!(stderr, file);
    assert_workspace_levels(&stderr, &[Level::INFO, Level::WARN, Level::ERROR]);
    assert_external_suppressed(&stderr);
}

#[test]
fn a_bare_debug_level_keeps_workspace_debug_and_above_without_trace() {
    let (stderr, file) = capture(Some("debug"), emit_all);
    assert_eq!(stderr, file);
    assert_workspace_levels(&stderr, &[Level::DEBUG, Level::INFO, Level::WARN, Level::ERROR]);
    assert_external_suppressed(&stderr);
}

#[test]
fn a_bare_trace_level_keeps_every_workspace_level() {
    let (stderr, file) = capture(Some("trace"), emit_all);
    assert_eq!(stderr, file);
    assert_workspace_levels(&stderr, &ALL_LEVELS);
    assert_external_suppressed(&stderr);
}

#[test]
fn a_crate_directive_overrides_only_that_crate() {
    let (stderr, file) = capture(Some("app=warn"), emit_all);
    assert_eq!(stderr, file);
    assert_eq!(levels(&stderr, APP_TARGET), [Level::WARN, Level::ERROR]);
    assert_eq!(levels(&stderr, STORAGE_TARGET), [Level::INFO, Level::WARN, Level::ERROR]);
    assert_external_suppressed(&stderr);
}

#[test]
fn external_directives_do_not_reenable_dependency_logs() {
    let (stderr, file) = capture(Some("hyper_util=debug,keyring=error"), emit_all);
    assert_eq!(stderr, file);
    assert_workspace_levels(&stderr, &[Level::INFO, Level::WARN, Level::ERROR]);
    assert_external_suppressed(&stderr);
}

#[test]
fn an_unparseable_rust_log_falls_back_to_the_workspace_default() {
    let (stderr, file) = capture(Some("nonsense,hyper_util"), emit_all);
    assert_eq!(stderr, file);
    assert_workspace_levels(&stderr, &[Level::INFO, Level::WARN, Level::ERROR]);
    assert_external_suppressed(&stderr);
}

#[test]
fn off_disables_everything_on_both_layers() {
    let (stderr, file) = capture(Some("off"), emit_all);
    assert_eq!(stderr, file);
    assert!(stderr.is_empty(), "RUST_LOG=off must disable all events: {stderr:?}");
}
