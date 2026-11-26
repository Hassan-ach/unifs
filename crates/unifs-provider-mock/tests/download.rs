#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

//! spec §6.8: open plans a fixed window; reads return its bytes from the current contents.

mod common;

use unifs_provider_api::{
    ByteRange, CancelFlag, LocationKind, MimeType, ObjectName, ProviderFactory,
};

/// Uploads `abc` into the vault and returns the factory, credentials, and object id.
fn uploaded_abc(
    range_reads: bool,
) -> (unifs_provider_mock::MockFactory, Vec<u8>, unifs_provider_api::ProviderObjectId) {
    let factory = common::factory_with(
        common::clock(0),
        common::DEFAULT_ALIGNMENT,
        range_reads,
        unifs_provider_api::QuotaState::Finite {
            total_bytes: common::DEFAULT_TOTAL,
            used_bytes: 0,
        },
    );
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let credentials = account.credentials.bytes().to_vec();
    let vault = common::block_on(account.provider.ensure_location(LocationKind::Vault))
        .expect("vault folder");
    let name = ObjectName::from_bytes(b"abc.bin").expect("name");
    let mime = MimeType::from_bytes(b"application/octet-stream").expect("mime");
    let mut session =
        common::block_on(account.provider.begin_upload(&vault, &name, 3, &mime)).expect("session");
    let cancel = CancelFlag::new();
    common::block_on(session.send_piece(0, b"abc", &cancel)).expect("send");
    let info = common::block_on(session.finish()).expect("finish");
    let id =
        unifs_provider_api::ProviderObjectId::parse_bytes(&info.provider_object_id).expect("id");
    (factory, credentials, id)
}

#[test]
fn no_range_reads_the_whole_object_in_chunks() {
    let (factory, credentials, id) = uploaded_abc(true);
    let provider = factory.restore(&credentials).expect("restore");

    let mut body = common::block_on(provider.open_download(&id, None)).expect("open");
    assert_eq!(common::block_on(body.read_chunk(16, &CancelFlag::new())).expect("read"), b"abc");
    assert_eq!(
        common::block_on(body.read_chunk(16, &CancelFlag::new())).expect("exhausted read"),
        Vec::<u8>::new()
    );

    // A fresh body reads one byte at a time through the window.
    let mut body = common::block_on(provider.open_download(&id, None)).expect("open");
    assert_eq!(common::block_on(body.read_chunk(1, &CancelFlag::new())).expect("a"), b"a");
    assert_eq!(common::block_on(body.read_chunk(16, &CancelFlag::new())).expect("bc"), b"bc");

    // A mid-object window reads only its own bytes.
    let mut body =
        common::block_on(provider.open_download(&id, Some(ByteRange { start: 1, max_len: 2 })))
            .expect("window open");
    assert_eq!(common::block_on(body.read_chunk(16, &CancelFlag::new())).expect("bc"), b"bc");

    // A maximum past the bytes still in the object delivers that remainder (spec §6.8).
    let mut body =
        common::block_on(provider.open_download(&id, Some(ByteRange { start: 0, max_len: 10 })))
            .expect("long window");
    assert_eq!(common::block_on(body.read_chunk(16, &CancelFlag::new())).expect("abc"), b"abc");
    assert_eq!(
        common::block_on(body.read_chunk(16, &CancelFlag::new())).expect("plan delivered"),
        Vec::<u8>::new()
    );
}

#[test]
fn a_start_at_or_beyond_the_size_is_an_empty_success() {
    let (factory, credentials, id) = uploaded_abc(true);
    let provider = factory.restore(&credentials).expect("restore");

    for start in [3u64, 100] {
        let mut body =
            common::block_on(provider.open_download(&id, Some(ByteRange { start, max_len: 10 })))
                .expect("empty plan opens");
        assert_eq!(
            common::block_on(body.read_chunk(16, &CancelFlag::new())).expect("no bytes"),
            Vec::<u8>::new()
        );
    }
}

#[test]
fn maximum_length_0_is_range_empty() {
    let (factory, credentials, id) = uploaded_abc(true);
    let provider = factory.restore(&credentials).expect("restore");
    let error =
        common::block_on(provider.open_download(&id, Some(ByteRange { start: 0, max_len: 0 })))
            .err()
            .expect("rejected plan");
    assert_eq!(error.code(), "provider.download.range_empty");
}

#[test]
fn ranges_disabled_returns_range_unsupported() {
    let (factory, credentials, id) = uploaded_abc(false);
    let provider = factory.restore(&credentials).expect("restore");

    let error =
        common::block_on(provider.open_download(&id, Some(ByteRange { start: 0, max_len: 2 })))
            .err()
            .expect("range rejected");
    assert_eq!(error.code(), "provider.download.range_unsupported");

    // Without ranges the whole object still opens.
    let mut body = common::block_on(provider.open_download(&id, None)).expect("whole open");
    assert_eq!(common::block_on(body.read_chunk(16, &CancelFlag::new())).expect("read"), b"abc");
}

#[test]
fn a_missing_id_is_download_not_found() {
    let (factory, credentials, _) = uploaded_abc(true);
    let provider = factory.restore(&credentials).expect("restore");
    let missing = unifs_provider_api::ProviderObjectId::new("m999".to_owned()).expect("id");
    assert_eq!(
        common::block_on(provider.open_download(&missing, None)).err().map(|error| error.code()),
        Some("provider.download.not_found")
    );
}
