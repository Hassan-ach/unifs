#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

mod common;

use std::path::Path;
use std::sync::Arc;

use provider_api::{
    CancelFlag, LocationKind, MimeType, ObjectName, ProviderFactory, QuotaState, UploadToken,
};
use provider_local::{build_dev_factory, MockFactory, STATE_FILE_NAME};

fn dev_factory(root: &Path) -> MockFactory {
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
    .expect("dev factory")
}

fn interrupted_upload(root: &Path) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let factory = dev_factory(root);
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let credentials = account.credentials.bytes().to_vec();
    let vault = common::block_on(account.provider.ensure_location(LocationKind::Vault))
        .expect("vault folder");
    let name = ObjectName::from_bytes(b"resume.bin").expect("name");
    let mime = MimeType::from_bytes(b"application/octet-stream").expect("mime");
    let total = 2 * common::DEFAULT_ALIGNMENT;
    let mut session = common::block_on(account.provider.begin_upload(&vault, &name, total, &mime))
        .expect("session");
    let token = session.token().bytes().to_vec();
    let head = vec![7u8; common::DEFAULT_ALIGNMENT as usize];
    assert_eq!(
        common::block_on(session.send_piece(0, &head, &CancelFlag::new())).expect("first piece"),
        head.len() as u64
    );
    (credentials, token, head)
}

fn staging_blobs(root: &Path) -> Vec<std::path::PathBuf> {
    std::fs::read_dir(root.join("objects").join(".staging"))
        .expect("staging directory")
        .map(|entry| entry.expect("entry").path())
        .collect()
}

#[test]
fn an_interrupted_upload_survives_a_factory_rebuild() {
    let root = common::temp_root("durable-resume");
    let (credentials, token, head) = interrupted_upload(&root);

    let rebuilt = dev_factory(&root);
    let provider = rebuilt.restore(&credentials).expect("restored account");
    let token = UploadToken::from_bytes(&token).expect("token");
    let mut resumed = common::block_on(provider.resume_upload(&token)).expect("resume");
    assert_eq!(
        common::block_on(resumed.confirmed_offset()).expect("durable offset"),
        head.len() as u64
    );
    let tail = vec![7u8; head.len()];
    assert_eq!(
        common::block_on(resumed.send_piece(head.len() as u64, &tail, &CancelFlag::new()))
            .expect("tail"),
        (head.len() + tail.len()) as u64
    );
    let info = common::block_on(resumed.finish()).expect("finish");
    assert_eq!(info.size, (head.len() + tail.len()) as u64);

    let mut body = common::block_on(provider.open_download(
        &provider_api::ProviderObjectId::parse_bytes(&info.provider_object_id).expect("id"),
        None,
    ))
    .expect("download");
    let mut assembled = Vec::new();
    loop {
        let chunk =
            common::block_on(body.read_chunk(64 * 1024, &CancelFlag::new())).expect("chunk");
        if chunk.is_empty() {
            break;
        }
        assembled.extend_from_slice(&chunk);
    }
    assert_eq!(assembled, [head, tail].concat());

    assert!(staging_blobs(&root).is_empty(), "promotion removes the staging blob");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn staging_bytes_are_encrypted_and_absent_from_the_state_file() {
    let root = common::temp_root("durable-staging");
    let (_, _, head) = interrupted_upload(&root);

    let state = std::fs::read(root.join(STATE_FILE_NAME)).expect("state");
    assert!(state.windows(head.len()).all(|window| window != head));
    let staged = staging_blobs(&root);
    assert_eq!(staged.len(), 1);
    let blob = std::fs::read(&staged[0]).expect("staging blob");
    assert!(blob.windows(head.len()).all(|window| window != head));

    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_missing_staging_blob_skips_only_that_session() {
    let root = common::temp_root("missing-staging");
    let (_, _, _) = interrupted_upload(&root);
    let staged = staging_blobs(&root).into_iter().next().expect("staging blob");
    std::fs::remove_file(staged).expect("remove staging blob");

    let rebuilt = dev_factory(&root);
    assert_eq!(rebuilt.account_count(), 1, "the account must survive a missing session blob");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_dev_factory_accepted_prefix_survives_a_transient_upload_failure() {
    let root = common::temp_root("dev-upload-limit");
    let factory = dev_factory(&root);
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let credentials = account.credentials.bytes().to_vec();
    let vault = common::block_on(account.provider.ensure_location(LocationKind::Vault))
        .expect("vault folder");
    factory.arm_fail_after_upload(&credentials, common::DEFAULT_ALIGNMENT).expect("arm");

    let name = ObjectName::from_bytes(b"limited.bin").expect("name");
    let mime = MimeType::from_bytes(b"application/octet-stream").expect("mime");
    let total = 2 * common::DEFAULT_ALIGNMENT;
    let mut session = common::block_on(account.provider.begin_upload(&vault, &name, total, &mime))
        .expect("session");
    let token = session.token().bytes().to_vec();
    let piece = vec![5u8; total as usize];
    assert_eq!(
        common::block_on(session.send_piece(0, &piece, &CancelFlag::new()))
            .err()
            .map(|error| error.code()),
        Some("provider.transient")
    );

    let rebuilt = dev_factory(&root);
    let provider = rebuilt.restore(&credentials).expect("restored account");
    let resumed =
        common::block_on(provider.resume_upload(&UploadToken::from_bytes(&token).expect("token")))
            .expect("resume after rebuild");
    let offset = common::block_on(resumed.confirmed_offset()).expect("durable offset");
    assert_eq!(offset, common::DEFAULT_ALIGNMENT);
    assert_eq!(staging_blobs(&root).len(), 1);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn dropping_a_session_removes_its_staging_blob() {
    let root = common::temp_root("durable-drop");
    let (credentials, token, _) = interrupted_upload(&root);
    let factory = dev_factory(&root);
    factory.drop_session(&credentials, &token).expect("drop session");

    assert!(staging_blobs(&root).is_empty());
    let _ = std::fs::remove_dir_all(root);
}
