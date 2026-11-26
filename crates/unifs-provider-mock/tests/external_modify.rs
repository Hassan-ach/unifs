#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

//! spec §6.8, §6.11: external modify, external delete, and the short-read rule.

mod common;

use md5::{Digest, Md5};
use unifs_provider_api::{
    CancelFlag, LocationKind, MimeType, ObjectName, ProviderFactory, ProviderObjectId, QuotaState,
};

struct Setup {
    factory: unifs_provider_mock::MockFactory,
    credentials: Vec<u8>,
    id: ProviderObjectId,
}

fn uploaded_with(clock: std::sync::Arc<dyn unifs_provider_api::Clock>) -> Setup {
    let factory = common::factory_with(
        clock,
        common::DEFAULT_ALIGNMENT,
        true,
        QuotaState::Finite { total_bytes: common::DEFAULT_TOTAL, used_bytes: 0 },
    );
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let credentials = account.credentials.bytes().to_vec();
    let provider = account.provider.as_ref();
    let vault = common::block_on(provider.ensure_location(LocationKind::Vault)).expect("vault");
    let name = ObjectName::from_bytes(b"edit.bin").expect("name");
    let mime = MimeType::from_bytes(b"application/octet-stream").expect("mime");
    let mut session =
        common::block_on(provider.begin_upload(&vault, &name, 8, &mime)).expect("session");
    common::block_on(session.send_piece(0, b"abcdefgh", &CancelFlag::new())).expect("send");
    let info = common::block_on(session.finish()).expect("finish");
    let id = ProviderObjectId::parse_bytes(&info.provider_object_id).expect("id");
    Setup { factory, credentials, id }
}

fn uploaded() -> Setup {
    uploaded_with(common::clock(0))
}

#[test]
fn modify_replaces_bytes_size_md5_and_modified_time_only() {
    let setup = uploaded();

    // Move the creation stamp away from the factory clock reading.
    setup
        .factory
        .set_created_at(&setup.credentials, &setup.id, "2001-09-09T01:46:40.123Z")
        .expect("set");

    setup.factory.modify_object(&setup.credentials, &setup.id, b"xyzw").expect("modify");

    let provider = setup.factory.restore(&setup.credentials).expect("restore");
    let stat = common::block_on(provider.stat(&setup.id)).expect("stat");
    assert_eq!(stat.size, 4);
    let mut hasher = Md5::new();
    hasher.update(b"xyzw");
    let expected: Vec<u8> = hasher.finalize().to_vec();
    assert_eq!(stat.checksum.as_ref().expect("checksum").digest, expected);
    assert_eq!(
        stat.modified_at.original_string, "1970-01-01T00:00:00.000Z",
        "modified from the clock"
    );
    assert_eq!(stat.created_at.original_string, "2001-09-09T01:46:40.123Z", "creation stays");
    assert_eq!(stat.provider_object_id, setup.id.as_str().as_bytes(), "id stays");
    assert_eq!(stat.name, b"edit.bin", "name stays");
}

#[test]
fn an_unknown_id_and_unknown_credentials_change_nothing() {
    let setup = uploaded();
    let bogus = ProviderObjectId::new("m999".to_owned()).expect("id");

    assert_eq!(
        setup.factory.modify_object(&setup.credentials, &bogus, b"x").err().map(|e| e.code()),
        Some("provider.stat.not_found")
    );
    assert_eq!(
        setup.factory.delete_external(&setup.credentials, &bogus).err().map(|e| e.code()),
        Some("provider.stat.not_found")
    );
    assert_eq!(
        setup
            .factory
            .modify_object(&common::fabricated_credentials(42), &setup.id, b"x")
            .err()
            .map(|e| e.code()),
        Some("provider.credentials.rejected")
    );
}

#[test]
fn external_delete_makes_stat_and_trait_delete_miss() {
    let setup = uploaded();
    setup.factory.delete_external(&setup.credentials, &setup.id).expect("external delete");

    let provider = setup.factory.restore(&setup.credentials).expect("restore");
    assert_eq!(
        common::block_on(provider.stat(&setup.id)).err().map(|error| error.code()),
        Some("provider.stat.not_found")
    );
    assert_eq!(
        common::block_on(provider.delete_object(&setup.id)).err().map(|error| error.code()),
        Some("provider.delete.not_found")
    );
    // The external delete subtracts the size at deletion (spec §6.5).
    let quota = common::block_on(provider.account_info()).expect("account info").quota;
    assert_eq!(quota, QuotaState::Finite { total_bytes: common::DEFAULT_TOTAL, used_bytes: 0 });
}

#[test]
fn a_shrink_after_open_makes_the_next_read_short() {
    let setup = uploaded();
    let provider = setup.factory.restore(&setup.credentials).expect("restore");
    let mut body = common::block_on(provider.open_download(&setup.id, None)).expect("open");
    assert_eq!(common::block_on(body.read_chunk(4, &CancelFlag::new())).expect("first"), b"abcd");

    setup.factory.modify_object(&setup.credentials, &setup.id, b"xy").expect("shrink");

    assert_eq!(
        common::block_on(body.read_chunk(4, &CancelFlag::new())).err().map(|error| error.code()),
        Some("provider.download.short")
    );
    assert_eq!(
        common::block_on(body.read_chunk(4, &CancelFlag::new())).err().map(|error| error.code()),
        Some("provider.download.short"),
        "no further read of that body succeeds"
    );

    // A new body plans against the new size.
    let mut fresh = common::block_on(provider.open_download(&setup.id, None)).expect("reopen");
    assert_eq!(
        common::block_on(fresh.read_chunk(16, &CancelFlag::new())).expect("new plan"),
        b"xy"
    );
}

#[test]
fn a_delete_after_open_makes_the_read_short() {
    let setup = uploaded();
    let provider = setup.factory.restore(&setup.credentials).expect("restore");
    let mut body = common::block_on(provider.open_download(&setup.id, None)).expect("open");
    setup.factory.delete_external(&setup.credentials, &setup.id).expect("external delete");
    assert_eq!(
        common::block_on(body.read_chunk(4, &CancelFlag::new())).err().map(|error| error.code()),
        Some("provider.download.short")
    );
    assert_eq!(
        common::block_on(body.read_chunk(4, &CancelFlag::new())).err().map(|error| error.code()),
        Some("provider.download.short")
    );
}

#[test]
fn modify_of_a_missing_id_reports_not_found_when_the_clock_fails() {
    let clock = common::TestClock::new(0);
    let setup = uploaded_with(clock.shared());
    clock.fail();
    let missing = ProviderObjectId::new("m999".to_owned()).expect("id");
    assert_eq!(
        setup
            .factory
            .modify_object(&setup.credentials, &missing, b"nope")
            .err()
            .map(|error| error.code()),
        Some("provider.stat.not_found")
    );
}
