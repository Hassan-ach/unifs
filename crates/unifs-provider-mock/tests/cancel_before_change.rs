#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

//! spec §6.1: a flag already set at the start of send or read changes nothing.

mod common;

use unifs_provider_api::{
    CancelFlag, LocationKind, MimeType, ObjectName, ProviderFactory, ProviderObjectId,
};

fn uploaded() -> (unifs_provider_mock::MockFactory, Vec<u8>, unifs_provider_api::ProviderObjectId) {
    let factory = common::default_factory(common::clock(0));
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let credentials = account.credentials.bytes().to_vec();
    let provider = account.provider.as_ref();
    let vault = common::block_on(provider.ensure_location(LocationKind::Vault)).expect("vault");
    let name = ObjectName::from_bytes(b"cancel.bin").expect("name");
    let mime = MimeType::from_bytes(b"application/octet-stream").expect("mime");
    let mut session =
        common::block_on(provider.begin_upload(&vault, &name, 3, &mime)).expect("session");
    common::block_on(session.send_piece(0, b"abc", &CancelFlag::new())).expect("send");
    let info = common::block_on(session.finish()).expect("finish");
    let id = ProviderObjectId::parse_bytes(&info.provider_object_id).expect("id");
    (factory, credentials, id)
}

#[test]
fn a_flag_set_at_the_start_of_send_leaves_the_offset_unchanged() {
    let factory = common::default_factory(common::clock(0));
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let vault =
        common::block_on(account.provider.ensure_location(LocationKind::Vault)).expect("vault");
    let name = ObjectName::from_bytes(b"late.bin").expect("name");
    let mime = MimeType::from_bytes(b"application/octet-stream").expect("mime");
    let mut session = common::block_on(account.provider.begin_upload(&vault, &name, 100, &mime))
        .expect("session");

    let cancel = CancelFlag::new();
    cancel.set();
    assert_eq!(
        common::block_on(session.send_piece(0, &[7u8; 100], &cancel))
            .err()
            .map(|error| error.code()),
        Some("provider.cancelled")
    );
    assert_eq!(
        common::block_on(session.confirmed_offset()).expect("offset unchanged"),
        0,
        "the cancelled send stored nothing"
    );

    // The session continues normally once the flag is clear again.
    common::block_on(session.send_piece(0, &[7u8; 100], &CancelFlag::new()))
        .expect("send after cancel");
    assert_eq!(common::block_on(session.confirmed_offset()).expect("full piece"), 100);
}

#[test]
fn a_flag_set_at_the_start_of_read_adds_no_bytes() {
    let (factory, credentials, id) = uploaded();
    let provider = factory.restore(&credentials).expect("restore");
    let mut body = common::block_on(provider.open_download(&id, None)).expect("open");
    assert_eq!(common::block_on(body.read_chunk(2, &CancelFlag::new())).expect("first"), b"ab");

    let cancel = CancelFlag::new();
    cancel.set();
    assert_eq!(
        common::block_on(body.read_chunk(16, &cancel)).err().map(|error| error.code()),
        Some("provider.cancelled")
    );

    // The cancelled read added no bytes: the plan continues where it was.
    assert_eq!(common::block_on(body.read_chunk(16, &CancelFlag::new())).expect("continues"), b"c");
}
