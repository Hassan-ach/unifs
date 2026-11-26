#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

//! spec §5.4, §6.4: ensure picks the earliest same-named folder and keeps losers.

mod common;

use unifs_provider_api::{
    CancelFlag, LocationKind, MimeType, ObjectName, ProviderFactory, ProviderObjectId,
};

fn id(text: &str) -> ProviderObjectId {
    ProviderObjectId::new(text.to_owned()).expect("valid object id")
}

#[test]
fn ensure_creates_root_and_kind_then_returns_the_same_id() {
    let factory = common::default_factory(common::clock(0));
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");

    let first = common::block_on(account.provider.ensure_location(LocationKind::Vault))
        .expect("first ensure");
    let second = common::block_on(account.provider.ensure_location(LocationKind::Vault))
        .expect("second ensure");
    assert_eq!(first, second);

    let info = common::block_on(account.provider.stat(&first)).expect("folder info");
    assert_eq!(info.name, b"vault");
    assert_eq!(info.created_at.original_string, "1970-01-01T00:00:00.000Z");
}

#[test]
fn earlier_inserted_duplicate_wins_without_removing_the_loser() {
    let factory = common::default_factory(common::clock(0));
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let credentials = account.credentials.bytes().to_vec();

    let original = common::block_on(account.provider.ensure_location(LocationKind::Data))
        .expect("original folder");
    let inserted = factory
        .insert_folder(
            &credentials,
            None,
            &ObjectName::from_bytes(b"data").expect("name"),
            "1969-12-31T23:59:59.000Z",
        )
        .expect("inserted folder");

    let winner =
        common::block_on(account.provider.ensure_location(LocationKind::Data)).expect("winner");
    assert_eq!(winner, inserted);

    let inserted_info = common::block_on(account.provider.stat(&inserted)).expect("inserted info");
    assert_eq!(inserted_info.created_at.original_string, "1969-12-31T23:59:59.000Z");
    let loser_info = common::block_on(account.provider.stat(&original)).expect("loser info");
    assert_eq!(loser_info.name, b"data");
}

#[test]
fn inserted_folder_rejects_unknown_parent_and_long_timestamp() {
    let factory = common::default_factory(common::clock(0));
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let credentials = account.credentials.bytes().to_vec();
    let name = ObjectName::from_bytes(b"data").expect("name");

    assert_eq!(
        factory
            .insert_folder(&credentials, Some(&id("missing")), &name, "1969-12-31T23:59:59.000Z")
            .err()
            .map(|error| error.code()),
        Some("provider.stat.not_found")
    );
    let long_stamp = "x".repeat(65);
    assert_eq!(
        factory.insert_folder(&credentials, None, &name, &long_stamp).err().map(|e| e.code()),
        Some("provider.object_info.timestamp")
    );
}

#[test]
fn inserted_folder_rejects_a_file_parent() {
    let factory = common::default_factory(common::clock(0));
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let credentials = account.credentials.bytes().to_vec();
    let provider = account.provider.as_ref();
    let vault = common::block_on(provider.ensure_location(LocationKind::Vault)).expect("vault");
    let name = ObjectName::from_bytes(b"file.bin").expect("name");
    let mime = MimeType::from_bytes(b"application/octet-stream").expect("mime");
    let mut session =
        common::block_on(provider.begin_upload(&vault, &name, 3, &mime)).expect("session");
    common::block_on(session.send_piece(0, b"abc", &CancelFlag::new())).expect("send");
    let info = common::block_on(session.finish()).expect("finish");
    let file = ProviderObjectId::parse_bytes(&info.provider_object_id).expect("id");

    assert_eq!(
        factory
            .insert_folder(
                &credentials,
                Some(&file),
                &ObjectName::from_bytes(b"child").expect("name"),
                "1970-01-01T00:00:00.000Z",
            )
            .err()
            .map(|error| error.code()),
        Some("provider.stat.not_found")
    );
}

#[test]
fn ensure_checks_revoke_and_the_arm_before_the_clock() {
    let factory = common::default_factory(common::failing_clock());
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let credentials = account.credentials.bytes().to_vec();

    factory
        .arm_failure(&credentials, "ensure_location", "provider.rate_limited", Some(9))
        .expect("arm");
    let armed = common::block_on(account.provider.ensure_location(LocationKind::Vault))
        .expect_err("armed ensure");
    assert_eq!(armed.code(), "provider.rate_limited");
    assert_eq!(unifs_provider_api::retry_after_ms(&armed), Some(9));

    common::block_on(account.provider.revoke()).expect("revoke");
    assert_eq!(
        common::block_on(account.provider.ensure_location(LocationKind::Vault))
            .err()
            .map(|error| error.code()),
        Some("provider.auth.expired"),
        "a revoked account is refused before the failing clock"
    );
}
