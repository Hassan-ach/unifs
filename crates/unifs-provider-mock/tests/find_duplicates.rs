#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

//! spec §4.3, §6.9: find returns every visible same-named child in sort-key order.

mod common;

use unifs_provider_api::{
    CancelFlag, LocationKind, MimeType, ObjectName, ProviderFactory, ProviderObjectId,
    StorageProvider,
};

/// Uploads `name` into the vault with `total` bytes and finishes it.
fn upload_into_vault(
    provider: &dyn StorageProvider,
    name: &[u8],
    total: u64,
    payload: &[u8],
) -> unifs_provider_api::ObjectInfo {
    let name = ObjectName::from_bytes(name).expect("name");
    let mime = MimeType::from_bytes(b"application/octet-stream").expect("mime");
    let vault = common::block_on(provider.ensure_location(LocationKind::Vault)).expect("vault");
    let mut session =
        common::block_on(provider.begin_upload(&vault, &name, total, &mime)).expect("session");
    let cancel = CancelFlag::new();
    if !payload.is_empty() {
        common::block_on(session.send_piece(0, payload, &cancel)).expect("send");
    }
    common::block_on(session.finish()).expect("finish")
}

#[test]
fn two_finished_objects_are_returned_in_sort_key_order() {
    let factory = common::default_factory(common::clock(0));
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let credentials = account.credentials.bytes().to_vec();
    let provider = account.provider;

    let first = upload_into_vault(provider.as_ref(), b"dup.bin", 3, b"aaa");
    let second = upload_into_vault(provider.as_ref(), b"dup.bin", 3, b"bbb");

    let vault = common::block_on(provider.ensure_location(LocationKind::Vault)).expect("vault");
    let found = common::block_on(
        provider.find_by_name(&vault, &ObjectName::from_bytes(b"dup.bin").expect("n")),
    )
    .expect("find");
    assert_eq!(found, vec![first.clone(), second.clone()], "id order at equal stamps");

    // The sort key starts with creation time: moving the first object later
    // flips the result order.
    factory
        .set_created_at(
            &credentials,
            &ProviderObjectId::parse_bytes(&first.provider_object_id).expect("id"),
            "2001-09-09T01:46:40.123Z",
        )
        .expect("set_created_at");
    let found = common::block_on(
        provider.find_by_name(&vault, &ObjectName::from_bytes(b"dup.bin").expect("n")),
    )
    .expect("find after restamp");
    let found_ids: Vec<Vec<u8>> =
        found.iter().map(|info| info.provider_object_id.clone()).collect();
    assert_eq!(
        found_ids,
        vec![second.provider_object_id.clone(), first.provider_object_id.clone()],
        "creation time leads the sort key"
    );
    assert_eq!(found[1].created_at.original_string, "2001-09-09T01:46:40.123Z");
}

#[test]
fn the_other_location_does_not_contain_them() {
    let factory = common::default_factory(common::clock(0));
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let provider = account.provider;

    upload_into_vault(provider.as_ref(), b"dup.bin", 3, b"aaa");
    let data = common::block_on(provider.ensure_location(LocationKind::Data)).expect("data");
    let found = common::block_on(
        provider.find_by_name(&data, &ObjectName::from_bytes(b"dup.bin").expect("n")),
    )
    .expect("find");
    assert!(found.is_empty(), "the vault object lives in the vault only");
}

#[test]
fn an_unfinished_upload_is_absent() {
    let factory = common::default_factory(common::clock(0));
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let provider = account.provider;

    let finished = upload_into_vault(provider.as_ref(), b"dup.bin", 3, b"aaa");
    // Same name, never finished: invisible to find (spec §6.6).
    let name = ObjectName::from_bytes(b"dup.bin").expect("name");
    let mime = MimeType::from_bytes(b"application/octet-stream").expect("mime");
    let vault = common::block_on(provider.ensure_location(LocationKind::Vault)).expect("vault");
    let _open_session =
        common::block_on(provider.begin_upload(&vault, &name, 3, &mime)).expect("session");

    let found = common::block_on(
        provider.find_by_name(&vault, &ObjectName::from_bytes(b"dup.bin").expect("n")),
    )
    .expect("find");
    assert_eq!(found, vec![finished]);

    // A location id that ensure did not return is provider.location.not_found.
    let bogus = ProviderObjectId::new("m999".to_owned()).expect("id");
    assert_eq!(
        common::block_on(provider.find_by_name(&bogus, &name)).err().map(|error| error.code()),
        Some("provider.location.not_found")
    );
}
