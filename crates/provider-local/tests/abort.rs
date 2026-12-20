#![allow(clippy::expect_used)]

mod common;

use std::path::Path;
use std::sync::Arc;

use provider_api::{
    CancelFlag, LocationKind, MimeType, ObjectName, ProviderFactory, QuotaState, StorageProvider,
    UploadSession, UploadToken,
};
use provider_local::{build_dev_factory, MockFactory};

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

fn staging_blobs(root: &Path) -> Vec<std::path::PathBuf> {
    std::fs::read_dir(root.join("objects").join(".staging"))
        .expect("staging directory")
        .map(|entry| entry.expect("entry").path())
        .collect()
}

fn started_upload(root: &Path) -> (Box<dyn StorageProvider>, Box<dyn UploadSession>, UploadToken) {
    let factory = dev_factory(root);
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let vault = common::block_on(account.provider.ensure_location(LocationKind::Vault))
        .expect("vault folder");
    let name = ObjectName::from_bytes(b"abort.bin").expect("name");
    let mime = MimeType::from_bytes(b"application/octet-stream").expect("mime");
    let total = 2 * common::DEFAULT_ALIGNMENT;
    let mut session = common::block_on(account.provider.begin_upload(&vault, &name, total, &mime))
        .expect("session");
    let token = UploadToken::from_bytes(session.token().bytes()).expect("token");
    let piece = vec![7u8; common::DEFAULT_ALIGNMENT as usize];
    common::block_on(session.send_piece(0, &piece, &CancelFlag::new())).expect("first piece");
    (account.provider, session, token)
}

fn resume_code(provider: &dyn StorageProvider, token: &UploadToken) -> Option<String> {
    common::block_on(provider.resume_upload(token)).err().map(|error| error.code().to_owned())
}

#[test]
fn abort_discards_the_session_and_its_staging_blob() {
    let root = common::temp_root("abort");
    let (provider, session, token) = started_upload(&root);
    assert_eq!(staging_blobs(&root).len(), 1);

    common::block_on(session.abort()).expect("abort succeeds");

    assert!(staging_blobs(&root).is_empty(), "abort removes the staging blob");
    assert_eq!(
        resume_code(provider.as_ref(), &token),
        Some("provider.upload.session_missing".to_owned())
    );
    assert_eq!(
        resume_code(provider.as_ref(), &token),
        Some("provider.upload.session_missing".to_owned())
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn abort_succeeds_when_the_staging_blob_is_already_gone() {
    let root = common::temp_root("abort-missing-staging");
    let (provider, session, token) = started_upload(&root);
    let staged = staging_blobs(&root).into_iter().next().expect("staging blob");
    std::fs::remove_file(staged).expect("remove staging blob");

    common::block_on(session.abort()).expect("a missing staging blob is not an error");

    assert_eq!(
        resume_code(provider.as_ref(), &token),
        Some("provider.upload.session_missing".to_owned())
    );
    let _ = std::fs::remove_dir_all(root);
}
