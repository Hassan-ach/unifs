#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

//! spec §5.4, §6.4: ensure picks the earliest same-named folder and keeps losers.

mod common;

use unifs_provider_api::{LocationKind, ObjectName, ProviderFactory, ProviderObjectId};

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
