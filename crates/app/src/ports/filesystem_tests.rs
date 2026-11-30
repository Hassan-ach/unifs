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
