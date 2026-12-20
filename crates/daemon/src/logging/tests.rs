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
