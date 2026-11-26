#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

//! spec §6.10: revoke is idempotent; later trait calls are auth.expired.

mod common;

use unifs_provider_api::{
    CancelFlag, LocationKind, MimeType, ObjectName, ProviderFactory, ProviderObjectId,
    StorageProvider,
};

fn uploaded() -> (
    unifs_provider_mock::MockFactory,
    Vec<u8>,
    unifs_provider_api::ProviderObjectId,
    Box<dyn StorageProvider>,
) {
    let factory = common::default_factory(common::clock(0));
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let credentials = account.credentials.bytes().to_vec();
    let provider = account.provider;
    let vault = common::block_on(provider.ensure_location(LocationKind::Vault)).expect("vault");
    let name = ObjectName::from_bytes(b"kept.bin").expect("name");
    let mime = MimeType::from_bytes(b"application/octet-stream").expect("mime");
    let mut session =
        common::block_on(provider.begin_upload(&vault, &name, 3, &mime)).expect("session");
    common::block_on(session.send_piece(0, b"abc", &CancelFlag::new())).expect("send");
    let info = common::block_on(session.finish()).expect("finish");
    let id = ProviderObjectId::parse_bytes(&info.provider_object_id).expect("id");
    (factory, credentials, id, provider)
}

#[test]
fn the_second_revoke_succeeds_and_later_stat_is_expired() {
    let (factory, credentials, id, provider) = uploaded();

    common::block_on(provider.revoke()).expect("first revoke");
    common::block_on(provider.revoke()).expect("second revoke succeeds");

    assert_eq!(
        common::block_on(provider.stat(&id)).err().map(|error| error.code()),
        Some("provider.auth.expired")
    );
    assert_eq!(
        provider.capabilities().err().map(|error| error.code()),
        Some("provider.auth.expired"),
        "capabilities is refused too"
    );
    assert_eq!(
        common::block_on(provider.account_info()).err().map(|error| error.code()),
        Some("provider.auth.expired")
    );

    // The object remains in the registry: a state fault on its id still works.
    factory
        .set_created_at(&credentials, &id, "2001-09-09T01:46:40.123Z")
        .expect("the object is still registered");
}

#[test]
fn restore_of_the_same_credential_is_already_revoked() {
    let (factory, credentials, id, _) = uploaded();
    common::block_on(factory.restore(&credentials).expect("first provider").revoke())
        .expect("revoke");

    let restored = factory.restore(&credentials).expect("restore still returns a provider");
    assert_eq!(
        common::block_on(restored.stat(&id)).err().map(|error| error.code()),
        Some("provider.auth.expired"),
        "the restored provider is already revoked"
    );
}

#[test]
fn a_session_survives_revoke_but_is_refused() {
    let factory = common::default_factory(common::clock(0));
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let provider = account.provider.as_ref();
    let vault = common::block_on(provider.ensure_location(LocationKind::Vault)).expect("vault");
    let name = ObjectName::from_bytes(b"open.bin").expect("name");
    let mime = MimeType::from_bytes(b"application/octet-stream").expect("mime");
    let mut session =
        common::block_on(provider.begin_upload(&vault, &name, 3, &mime)).expect("session");
    let token = session.token().bytes().to_vec();

    common::block_on(provider.revoke()).expect("revoke");
    let resumed = common::block_on(
        provider.resume_upload(&unifs_provider_api::UploadToken::from_bytes(&token).expect("t")),
    );
    assert_eq!(
        resumed.err().map(|error| error.code()),
        Some("provider.auth.expired"),
        "the session is still registered but refused"
    );
    assert_eq!(
        common::block_on(session.send_piece(0, b"abc", &CancelFlag::new()))
            .err()
            .map(|error| error.code()),
        Some("provider.auth.expired")
    );
    assert_eq!(
        common::block_on(session.confirmed_offset()).err().map(|error| error.code()),
        Some("provider.auth.expired"),
        "confirmed offset refuses a revoked account"
    );
}

#[test]
fn a_read_after_revoke_is_expired() {
    let (_factory, _credentials, id, provider) = uploaded();
    let mut body = common::block_on(provider.open_download(&id, None)).expect("open");
    common::block_on(provider.revoke()).expect("revoke");
    assert_eq!(
        common::block_on(body.read_chunk(16, &CancelFlag::new())).err().map(|error| error.code()),
        Some("provider.auth.expired")
    );
}
