#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

mod common;

use std::sync::{Arc, Mutex};

use provider_api::{
    LocationKind, MimeType, ObjectName, ProviderFactory, ProviderObjectId, QuotaState, UploadToken,
};
use provider_local::{
    build_dev_factory, build_dev_factory_with_reporter, MockFactory, PersistReporter,
    STATE_FILE_NAME,
};

fn dev_factory(root: &std::path::Path) -> MockFactory {
    build_dev_factory(
        common::clock(0),
        common::DEFAULT_ALIGNMENT,
        true,
        QuotaState::Finite { total_bytes: common::DEFAULT_TOTAL, used_bytes: 0 },
        root.to_path_buf(),
        0,
        Arc::new(common::ImmediateSleeper),
        common::dev_rng(),
    )
    .expect("valid dev factory configuration")
}

#[derive(Default)]
struct RecordingReporter {
    messages: Mutex<Vec<String>>,
}

impl RecordingReporter {
    fn messages(&self) -> Vec<String> {
        self.messages.lock().expect("reporter").clone()
    }

    fn clear(&self) {
        self.messages.lock().expect("reporter").clear();
    }
}

impl PersistReporter for RecordingReporter {
    fn report(&self, message: &str) {
        self.messages.lock().expect("reporter").push(message.to_owned());
    }
}

fn dev_factory_with_reporter(
    root: &std::path::Path,
    reporter: Arc<dyn PersistReporter>,
) -> MockFactory {
    build_dev_factory_with_reporter(
        common::clock(0),
        common::DEFAULT_ALIGNMENT,
        true,
        QuotaState::Finite { total_bytes: common::DEFAULT_TOTAL, used_bytes: 0 },
        root.to_path_buf(),
        0,
        Arc::new(common::ImmediateSleeper),
        common::dev_rng(),
        reporter,
    )
    .expect("valid dev factory configuration")
}

fn authorize(factory: &MockFactory) -> provider_api::ConnectedAccount {
    let host = common::TestHost::new(common::clock(0));
    common::block_on(factory.authorize(&host)).expect("account")
}

#[test]
fn accounts_and_objects_survive_a_factory_rebuild() {
    let root = common::temp_root("rebuild");
    let credentials;
    let upload_id;
    {
        let factory = dev_factory(&root);
        let account = authorize(&factory);
        credentials = account.credentials.bytes().to_vec();
        let provider = account.provider.as_ref();
        let vault = common::block_on(provider.ensure_location(LocationKind::Vault))
            .expect("vault location");
        let name = ObjectName::from_bytes(b"hello.txt").expect("name");
        let mime = MimeType::from_bytes(b"text/plain").expect("mime");
        let mut session = common::block_on(provider.begin_upload(&vault, &name, 3, &mime))
            .expect("upload session");
        let cancel = provider_api::CancelFlag::new();
        common::block_on(session.send_piece(0, b"abc", &cancel)).expect("piece");
        let info = common::block_on(session.finish()).expect("finish");
        upload_id = ProviderObjectId::parse_bytes(&info.provider_object_id).expect("object id");
    }

    let rebuilt = dev_factory(&root);
    let provider = rebuilt.restore(&credentials).expect("restored account");
    let info = common::block_on(provider.stat(&upload_id)).expect("uploaded file survives");
    assert_eq!(info.name.as_slice(), b"hello.txt");
    assert_eq!(info.size, 3);
    let summary = common::block_on(provider.account_info()).expect("account info");
    assert_eq!(summary.display_identifier.as_str(), "user-1@mock.local");

    let second = authorize(&rebuilt);
    assert_eq!(second.display_identifier.as_str(), "user-2@mock.local");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn multiple_accounts_and_their_objects_survive_a_factory_rebuild() {
    let root = common::temp_root("multi-rebuild");
    let first_credentials;
    let second_credentials;
    let first_object;
    let second_object;
    {
        let factory = dev_factory(&root);
        let first = authorize(&factory);
        first_credentials = first.credentials.bytes().to_vec();
        let second = authorize(&factory);
        second_credentials = second.credentials.bytes().to_vec();
        assert_eq!(first.display_identifier.as_str(), "user-1@mock.local");
        assert_eq!(second.display_identifier.as_str(), "user-2@mock.local");

        let first_name = ObjectName::from_bytes(b"one.txt").expect("first name");
        let second_name = ObjectName::from_bytes(b"two.bin").expect("second name");
        let mime = MimeType::from_bytes(b"application/octet-stream").expect("mime");
        let first_vault = common::block_on(first.provider.ensure_location(LocationKind::Vault))
            .expect("first vault");
        let second_vault = common::block_on(second.provider.ensure_location(LocationKind::Vault))
            .expect("second vault");
        let mut first_upload =
            common::block_on(first.provider.begin_upload(&first_vault, &first_name, 3, &mime))
                .expect("first upload");
        let mut second_upload =
            common::block_on(second.provider.begin_upload(&second_vault, &second_name, 5, &mime))
                .expect("second upload");
        let cancel = provider_api::CancelFlag::new();
        common::block_on(first_upload.send_piece(0, b"one", &cancel)).expect("first piece");
        common::block_on(second_upload.send_piece(0, b"two!!", &cancel)).expect("second piece");
        let first_info = common::block_on(first_upload.finish()).expect("finish first");
        let second_info = common::block_on(second_upload.finish()).expect("finish second");
        first_object =
            ProviderObjectId::parse_bytes(&first_info.provider_object_id).expect("first id");
        second_object =
            ProviderObjectId::parse_bytes(&second_info.provider_object_id).expect("second id");
    }

    let rebuilt = dev_factory(&root);
    let restored_first = rebuilt.restore(&first_credentials).expect("first account restored");
    let restored_second = rebuilt.restore(&second_credentials).expect("second account restored");
    let first_info =
        common::block_on(restored_first.stat(&first_object)).expect("first file survives");
    let second_info =
        common::block_on(restored_second.stat(&second_object)).expect("second file survives");
    assert_eq!(first_info.name.as_slice(), b"one.txt");
    assert_eq!(first_info.size, 3);
    assert_eq!(second_info.name.as_slice(), b"two.bin");
    assert_eq!(second_info.size, 5);

    let third = authorize(&rebuilt);
    assert_eq!(third.display_identifier.as_str(), "user-3@mock.local");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_dev_factory_without_saved_state_rejects_restore() {
    let root = common::temp_root("fresh");
    let factory = dev_factory(&root);
    let error =
        factory.restore(&common::fabricated_credentials(1)).err().expect("restore must fail");
    assert_eq!(error.code(), "provider.credentials.rejected");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_corrupt_state_file_starts_an_empty_mock() {
    let root = common::temp_root("corrupt");
    std::fs::write(root.join(STATE_FILE_NAME), b"not a mock state file")
        .expect("seed a corrupt state file");
    let factory = dev_factory(&root);
    let error =
        factory.restore(&common::fabricated_credentials(1)).err().expect("no account restored");
    assert_eq!(error.code(), "provider.credentials.rejected");
    let account = authorize(&factory);
    assert_eq!(account.display_identifier.as_str(), "user-1@mock.local");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn an_unknown_state_version_starts_an_empty_mock() {
    let root = common::temp_root("unknown-version");
    let mut bytes = b"UMCK".to_vec();
    bytes.push(99);
    bytes.extend_from_slice(b"trailing bytes are irrelevant once the version is unknown");
    std::fs::write(root.join(STATE_FILE_NAME), bytes).expect("seed an unknown version");
    let factory = dev_factory(&root);
    let error =
        factory.restore(&common::fabricated_credentials(1)).err().expect("no account restored");
    assert_eq!(error.code(), "provider.credentials.rejected");
    let account = authorize(&factory);
    assert_eq!(account.display_identifier.as_str(), "user-1@mock.local");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn fault_arms_do_not_survive_a_rebuild_but_upload_sessions_do() {
    let root = common::temp_root("transients");
    let credentials;
    let token_bytes;
    {
        let factory = dev_factory(&root);
        let account = authorize(&factory);
        credentials = account.credentials.bytes().to_vec();
        let provider = account.provider.as_ref();
        factory
            .arm_failure(&credentials, "account_info", "provider.rate_limited", None)
            .expect("arm a fault");
        let vault = common::block_on(provider.ensure_location(LocationKind::Vault))
            .expect("vault location");
        let name = ObjectName::from_bytes(b"partial.bin").expect("name");
        let mime = MimeType::from_bytes(b"text/plain").expect("mime");
        let session = common::block_on(provider.begin_upload(&vault, &name, 10, &mime))
            .expect("upload session");
        token_bytes = session.token().bytes().to_vec();
    }

    let rebuilt = dev_factory(&root);
    let provider = rebuilt.restore(&credentials).expect("restored account");
    let summary = common::block_on(provider.account_info())
        .expect("the armed fault did not survive the rebuild");
    assert_eq!(summary.display_identifier.as_str(), "user-1@mock.local");
    let token = UploadToken::from_bytes(&token_bytes).expect("token");
    let resumed = common::block_on(provider.resume_upload(&token))
        .expect("the upload session survives the rebuild");
    assert_eq!(common::block_on(resumed.confirmed_offset()).expect("offset"), 0);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_failing_state_write_is_reported_not_swallowed() {
    let root = common::temp_root("persist-failure");
    std::fs::create_dir_all(root.join(STATE_FILE_NAME))
        .expect("block the state file path with a directory");
    let factory = dev_factory(&root);
    let read_failure = factory.persist_error().expect("read failure is retained");
    assert!(read_failure.contains("could not be read"), "{read_failure}");

    let account = authorize(&factory);
    assert_eq!(account.display_identifier.as_str(), "user-1@mock.local");
    let failure = factory.persist_error().expect("persist failure is reported");
    assert!(failure.contains("could not be persisted"), "failure names the write: {failure}");
    assert!(failure.contains(STATE_FILE_NAME), "failure names the state file: {failure}");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_state_read_error_is_reported_instead_of_looking_like_an_empty_mock() {
    let root = common::temp_root("read-error");
    std::fs::create_dir_all(root.join(STATE_FILE_NAME))
        .expect("block the state file path with a directory");
    let reporter = Arc::new(RecordingReporter::default());
    let factory =
        dev_factory_with_reporter(&root, Arc::clone(&reporter) as Arc<dyn PersistReporter>);
    let messages = reporter.messages();
    assert!(messages.iter().any(|message| message.contains("could not be read")), "{messages:?}");
    assert!(factory.persist_error().is_some());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_runtime_persist_failure_reaches_the_registered_reporter() {
    let root = common::temp_root("runtime-reporter");
    {
        let factory = dev_factory(&root);
        let _ = authorize(&factory);
    }
    std::fs::remove_file(root.join(STATE_FILE_NAME)).expect("remove saved state");
    std::fs::create_dir_all(root.join(STATE_FILE_NAME))
        .expect("block later writes with a directory");
    let reporter = Arc::new(RecordingReporter::default());
    let factory =
        dev_factory_with_reporter(&root, Arc::clone(&reporter) as Arc<dyn PersistReporter>);
    reporter.clear();

    let _ = authorize(&factory);
    let messages = reporter.messages();
    assert!(
        messages.iter().any(|message| message.contains("could not be persisted")),
        "{messages:?}"
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_later_successful_write_clears_the_persist_failure() {
    let root = common::temp_root("persist-recovery");
    std::fs::create_dir_all(root.join(STATE_FILE_NAME)).expect("block the state file path");
    let factory = dev_factory(&root);
    let _ = authorize(&factory);
    assert!(factory.persist_error().is_some());

    std::fs::remove_dir(root.join(STATE_FILE_NAME)).expect("unblock the state file path");
    let _ = authorize(&factory);
    assert!(factory.persist_error().is_none());
    let _ = std::fs::remove_dir_all(root);
}
