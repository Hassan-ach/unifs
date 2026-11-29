#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::fs;
use std::path::Path;

fn source_files() -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    for entry in fs::read_dir(root).expect("the source directory exists") {
        let path = entry.expect("the entry is readable").path();
        if path.extension().and_then(|value| value.to_str()) == Some("rs") {
            let text = fs::read_to_string(&path).expect("the source file is readable");
            files.push((path.display().to_string(), text));
        }
    }
    files
}

#[test]
fn no_comments_no_citations_and_no_panicking_helpers() {
    for (path, text) in source_files() {
        for (index, line) in text.lines().enumerate() {
            let trimmed = line.trim_start();
            let comment = trimmed.starts_with("//")
                || trimmed.starts_with("/*")
                || trimmed.starts_with("///")
                || trimmed.starts_with("//!");
            assert!(!comment, "comment at {path}:{}", index + 1);
            assert!(!line.contains(".unwrap()"), "unwrap at {path}:{}", index + 1);
            assert!(!line.contains(".expect("), "expect at {path}:{}", index + 1);
            assert!(!line.contains("panic!("), "panic at {path}:{}", index + 1);
            assert!(!line.contains("unsafe "), "unsafe at {path}:{}", index + 1);
        }
    }
}

#[test]
fn public_surface_names_no_runtime_type() {
    for (path, text) in source_files() {
        for (index, line) in text.lines().enumerate() {
            if line.trim_start().starts_with("pub ") || line.trim_start().starts_with("pub(") {
                assert!(
                    !line.contains("tokio::"),
                    "runtime type in public item at {path}:{}",
                    index + 1
                );
            }
        }
    }
}
