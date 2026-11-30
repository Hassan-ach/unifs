#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

mod common;

use std::path::Path;
use std::sync::Arc;

use provider_api::{
    ByteRange, CancelFlag, LocationKind, MimeType, ObjectName, ProviderFactory, ProviderObjectId,
    QuotaState,
};
use provider_local::{build_dev_factory, STATE_FILE_NAME};

const PLAINTEXT: &[u8] = b"local file contents never written in the clear";

fn dev_factory(root: &Path) -> provider_local::MockFactory {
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

fn upload(factory: &provider_local::MockFactory) -> (Vec<u8>, ProviderObjectId) {
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let credentials = account.credentials.bytes().to_vec();
    let vault = common::block_on(account.provider.ensure_location(LocationKind::Vault))
        .expect("vault folder");
    let name = ObjectName::from_bytes(b"secret.txt").expect("name");
    let mime = MimeType::from_bytes(b"text/plain").expect("mime");
    let mut session = common::block_on(account.provider.begin_upload(
        &vault,
        &name,
        PLAINTEXT.len() as u64,
        &mime,
    ))
    .expect("session");
    common::block_on(session.send_piece(0, PLAINTEXT, &CancelFlag::new())).expect("piece");
    let info = common::block_on(session.finish()).expect("finish");
    let id = ProviderObjectId::parse_bytes(&info.provider_object_id).expect("id");
    (credentials, id)
}

fn blobs(root: &Path) -> Vec<std::path::PathBuf> {
    std::fs::read_dir(root.join("objects"))
        .expect("objects directory")
        .map(|entry| entry.expect("entry").path())
        .filter(|path| path.is_file())
        .collect()
}

#[test]
fn file_bytes_are_stored_in_one_encrypted_blob_and_not_in_the_state() {
    let root = common::temp_root("encrypted-blobs");
    let factory = dev_factory(&root);
    let (_, id) = upload(&factory);
    drop(factory);

    let state = std::fs::read(root.join(STATE_FILE_NAME)).expect("state file");
    assert!(state.windows(PLAINTEXT.len()).all(|window| window != PLAINTEXT));

    let stored = blobs(&root);
    assert_eq!(stored.len(), 1, "only the file gets a blob; folders stay metadata-only");
    let blob = std::fs::read(&stored[0]).expect("blob");
    assert_eq!(&blob[..4], crypto::CONTAINER_MAGIC);
    assert!(blob.windows(PLAINTEXT.len()).all(|window| window != PLAINTEXT));

    let rebuilt = dev_factory(&root);
    let provider = rebuilt.restore(&common::fabricated_credentials(1)).expect("restored account");
    let mut body = common::block_on(provider.open_download(&id, None)).expect("download");
    assert_eq!(
        common::block_on(body.read_chunk(PLAINTEXT.len() as u64 + 1, &CancelFlag::new()))
            .expect("read"),
        PLAINTEXT
    );

    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_legacy_state_filename_is_migrated_on_open() {
    let root = common::temp_root("state-filename");
    let factory = dev_factory(&root);
    let (credentials, id) = upload(&factory);
    drop(factory);

    let current = root.join(STATE_FILE_NAME);
    let legacy = root.join("mock-state");
    std::fs::rename(&current, &legacy).expect("rename to legacy filename");
    assert!(!current.exists());

    let rebuilt = dev_factory(&root);
    assert!(current.exists());
    let provider = rebuilt.restore(&credentials).expect("restored after migration");
    let info = common::block_on(provider.stat(&id)).expect("object survives migration");
    assert_eq!(info.name.as_slice(), b"secret.txt");
    let mut body = common::block_on(provider.open_download(&id, None)).expect("download");
    assert_eq!(
        common::block_on(body.read_chunk(PLAINTEXT.len() as u64 + 1, &CancelFlag::new()))
            .expect("bytes survive migration"),
        PLAINTEXT
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_new_state_file_wins_over_a_legacy_one() {
    let root = common::temp_root("state-filename-both");
    let factory = dev_factory(&root);
    let (credentials, _id) = upload(&factory);
    drop(factory);

    let current = root.join(STATE_FILE_NAME);
    let legacy = root.join("mock-state");
    std::fs::rename(&current, &legacy).expect("rename to legacy filename");
    std::fs::write(&current, b"newer state").expect("new state file");

    let rebuilt = dev_factory(&root);
    assert!(rebuilt.restore(&credentials).is_err(), "the newer state file is authoritative");
    assert_eq!(std::fs::read(&current).expect("new state"), b"newer state");
    assert!(legacy.exists(), "the legacy file is left untouched");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn an_old_format_state_is_discarded_with_a_diagnostic() {
    let root = common::temp_root("old-state");
    let mut legacy = b"UMCK\x01".to_vec();
    legacy.extend_from_slice(&[0u8; 16]);
    std::fs::write(root.join(STATE_FILE_NAME), legacy).expect("legacy state");

    let factory = dev_factory(&root);
    assert_eq!(factory.account_count(), 0);
    assert!(factory.persist_error().is_some_and(|message| message.contains("unsupported format")));

    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn trailing_bytes_in_dev_state_are_rejected() {
    let root = common::temp_root("trailing-state");
    let factory = dev_factory(&root);
    let _ = upload(&factory);
    drop(factory);

    let state = root.join(STATE_FILE_NAME);
    let mut bytes = std::fs::read(&state).expect("state");
    bytes.push(0);
    std::fs::write(&state, bytes).expect("append byte");

    let rebuilt = dev_factory(&root);
    assert_eq!(rebuilt.account_count(), 0);
    assert!(rebuilt.persist_error().is_some());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_missing_blob_skips_only_that_object() {
    let root = common::temp_root("missing-blob");
    let factory = dev_factory(&root);
    let (_, id) = upload(&factory);
    drop(factory);

    let blob = blobs(&root).into_iter().next().expect("blob");
    std::fs::remove_file(blob).expect("remove blob");

    let rebuilt = dev_factory(&root);
    assert_eq!(rebuilt.account_count(), 1, "accounts must survive one missing blob");
    let provider = rebuilt.restore(&common::fabricated_credentials(1)).expect("account");
    assert_eq!(
        common::block_on(provider.stat(&id)).err().map(|error| error.code()),
        Some("provider.stat.not_found")
    );
    let key = std::fs::read(root.join("object.key")).expect("key file");
    assert_eq!(key.len(), 32);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_dev_factory_serves_chunked_and_windowed_range_reads_from_blobs() {
    let root = common::temp_root("dev-ranges");
    let factory = dev_factory(&root);
    let (credentials, id) = upload(&factory);
    let provider = factory.restore(&credentials).expect("restored account");

    let mut body = common::block_on(provider.open_download(&id, None)).expect("download");
    let mut assembled = Vec::new();
    loop {
        let chunk = common::block_on(body.read_chunk(7, &CancelFlag::new())).expect("chunk");
        if chunk.is_empty() {
            break;
        }
        assembled.extend_from_slice(&chunk);
    }
    assert_eq!(assembled, PLAINTEXT);

    let start = 9u64;
    let mut body =
        common::block_on(provider.open_download(&id, Some(ByteRange { start, max_len: 20 })))
            .expect("window");
    assert_eq!(
        common::block_on(body.read_chunk(8, &CancelFlag::new())).expect("window chunk"),
        &PLAINTEXT[start as usize..start as usize + 8]
    );
    assert_eq!(
        common::block_on(body.read_chunk(64, &CancelFlag::new())).expect("window rest"),
        &PLAINTEXT[start as usize + 8..start as usize + 20]
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_dev_factory_range_read_crosses_a_container_segment() {
    let root = common::temp_root("dev-cross-segment");
    let factory = dev_factory(&root);
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let credentials = account.credentials.bytes().to_vec();
    let vault = common::block_on(account.provider.ensure_location(LocationKind::Vault))
        .expect("vault folder");
    let name = ObjectName::from_bytes(b"large.bin").expect("name");
    let mime = MimeType::from_bytes(b"application/octet-stream").expect("mime");
    let payload: Vec<u8> = (0..70_000u32).map(|index| (index % 97) as u8).collect();
    let mut session =
        common::block_on(account.provider.begin_upload(&vault, &name, payload.len() as u64, &mime))
            .expect("session");
    common::block_on(session.send_piece(0, &payload, &CancelFlag::new())).expect("piece");
    let info = common::block_on(session.finish()).expect("finish");
    let id = ProviderObjectId::parse_bytes(&info.provider_object_id).expect("id");

    let provider = factory.restore(&credentials).expect("restored account");
    let start = 65_500u64;
    let max_len = 2_000u64;
    let mut body =
        common::block_on(provider.open_download(&id, Some(ByteRange { start, max_len })))
            .expect("window");
    let mut assembled = Vec::new();
    loop {
        let chunk = common::block_on(body.read_chunk(512, &CancelFlag::new())).expect("chunk");
        if chunk.is_empty() {
            break;
        }
        assembled.extend_from_slice(&chunk);
    }
    assert_eq!(assembled, payload[start as usize..(start + max_len) as usize]);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_dev_factory_download_respects_the_injected_failure_limit() {
    let root = common::temp_root("dev-limit");
    let factory = dev_factory(&root);
    let (credentials, id) = upload(&factory);
    let provider = factory.restore(&credentials).expect("restored account");
    factory.arm_fail_after_download(&credentials, 8).expect("arm");

    let mut body = common::block_on(provider.open_download(&id, None)).expect("download");
    assert_eq!(
        common::block_on(body.read_chunk(16, &CancelFlag::new())).expect("at most eight"),
        &PLAINTEXT[..8]
    );
    assert_eq!(
        common::block_on(body.read_chunk(16, &CancelFlag::new())).err().map(|error| error.code()),
        Some("provider.transient")
    );
    assert_eq!(
        common::block_on(body.read_chunk(64, &CancelFlag::new())).expect("continues"),
        &PLAINTEXT[8..]
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_dev_factory_shrink_after_open_keeps_the_short_read_sticky() {
    let root = common::temp_root("dev-shrink");
    let factory = dev_factory(&root);
    let (credentials, id) = upload(&factory);
    let provider = factory.restore(&credentials).expect("restored account");
    let mut body = common::block_on(provider.open_download(&id, None)).expect("download");
    assert_eq!(
        common::block_on(body.read_chunk(4, &CancelFlag::new())).expect("first"),
        &PLAINTEXT[..4]
    );

    factory.modify_object(&credentials, &id, b"xy").expect("shrink");

    for _ in 0..2 {
        assert_eq!(
            common::block_on(body.read_chunk(4, &CancelFlag::new()))
                .err()
                .map(|error| error.code()),
            Some("provider.download.short")
        );
    }
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn external_modify_rewrites_the_encrypted_blob() {
    let root = common::temp_root("external-modify");
    let factory = dev_factory(&root);
    let (credentials, id) = upload(&factory);
    let replacement = b"replaced local content";

    factory.modify_object(&credentials, &id, replacement).expect("modify");
    let provider = factory.restore(&credentials).expect("restored account");
    let mut body = common::block_on(provider.open_download(&id, None)).expect("download");
    assert_eq!(
        common::block_on(body.read_chunk(replacement.len() as u64 + 1, &CancelFlag::new()))
            .expect("read"),
        replacement
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn deleting_an_unknown_object_leaves_blobs_untouched() {
    let root = common::temp_root("delete-missing");
    let factory = dev_factory(&root);
    let (credentials, _) = upload(&factory);
    let provider = factory.restore(&credentials).expect("restored account");
    let missing = ProviderObjectId::new("missing".to_owned()).expect("id");

    assert_eq!(
        common::block_on(provider.delete_object(&missing)).err().map(|error| error.code()),
        Some("provider.delete.not_found")
    );
    assert_eq!(blobs(&root).len(), 1);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn deleting_a_file_removes_its_encrypted_blob() {
    let root = common::temp_root("encrypted-delete");
    let factory = dev_factory(&root);
    let (credentials, id) = upload(&factory);
    assert_eq!(blobs(&root).len(), 1);

    let provider = factory.restore(&credentials).expect("restored account");
    common::block_on(provider.delete_object(&id)).expect("delete");

    assert!(blobs(&root).is_empty(), "the encrypted blob must not survive deletion");
    let _ = std::fs::remove_dir_all(root);
}
