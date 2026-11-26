#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

//! spec §5.2, §6.9, §7.2: page windows over the sorted children of one location.

mod common;

use unifs_provider_api::{
    CancelFlag, Error, ListPage, LocationKind, MimeType, ObjectName, PageRequest, ProviderFactory,
    ProviderObjectId,
};

fn five_objects(provider: &dyn unifs_provider_api::StorageProvider) -> ProviderObjectId {
    let data = common::block_on(provider.ensure_location(LocationKind::Data)).expect("data");
    for name in ["a.bin", "b.bin", "c.bin", "d.bin", "e.bin"] {
        let name = ObjectName::from_bytes(name.as_bytes()).expect("name");
        let mime = MimeType::from_bytes(b"application/octet-stream").expect("mime");
        let mut session =
            common::block_on(provider.begin_upload(&data, &name, 1, &mime)).expect("session");
        common::block_on(session.send_piece(0, b"x", &CancelFlag::new())).expect("send");
        common::block_on(session.finish()).expect("finish");
    }
    data
}

fn page(
    provider: &dyn unifs_provider_api::StorageProvider,
    data: &ProviderObjectId,
    size: u64,
    token: Option<&str>,
    cancel: &CancelFlag,
) -> Result<ListPage, Error> {
    let request = PageRequest { page_size: size, page_token: token.map(str::to_owned) };
    common::block_on(provider.list_page(data, &request, cancel))
}

fn ids(list: &ListPage) -> Vec<Vec<u8>> {
    list.items.iter().map(|info| info.provider_object_id.clone()).collect()
}

#[test]
fn the_callers_page_size_limits_the_page_and_tokens_continue_in_order() {
    let factory = common::default_factory(common::clock(0));
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let provider = account.provider.as_ref();
    let data = five_objects(provider);

    let cancel = CancelFlag::new();
    let first = page(provider, &data, 2, None, &cancel).expect("first page");
    assert_eq!(first.items.len(), 2);
    assert_eq!(
        first.items.iter().map(|info| info.name.as_slice()).collect::<Vec<_>>(),
        vec![b"a.bin".as_slice(), b"b.bin".as_slice()]
    );
    assert_eq!(first.next_token.as_deref(), Some("2"));

    let second = page(provider, &data, 2, Some("2"), &cancel).expect("second page");
    assert_eq!(
        second.items.iter().map(|info| info.name.as_slice()).collect::<Vec<_>>(),
        vec![b"c.bin".as_slice(), b"d.bin".as_slice()]
    );
    assert_eq!(second.next_token.as_deref(), Some("4"));

    let third = page(provider, &data, 2, Some("4"), &cancel).expect("third page");
    assert_eq!(
        third.items.iter().map(|info| info.name.as_slice()).collect::<Vec<_>>(),
        vec![b"e.bin".as_slice()]
    );
    assert_eq!(third.next_token, None, "no children remain");

    // A token that was issued may be reused and skips again (§6.9).
    let again = page(provider, &data, 2, Some("4"), &cancel).expect("reuse");
    assert_eq!(ids(&again).len(), 1);

    // One large page returns everything with no next token.
    let all = page(provider, &data, 10, None, &cancel).expect("all");
    assert_eq!(all.items.len(), 5);
    assert_eq!(all.next_token, None);
}

#[test]
fn unissued_tokens_return_internal_including_zero() {
    let factory = common::default_factory(common::clock(0));
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let provider = account.provider.as_ref();
    let data = five_objects(provider);
    let cancel = CancelFlag::new();

    for token in ["0", "99", "01"] {
        assert_eq!(
            page(provider, &data, 2, Some(token), &cancel).err().map(|error| error.code()),
            Some("provider.internal"),
            "token {token} was never issued"
        );
    }
}

#[test]
fn a_1025_byte_token_uses_page_token_too_long() {
    let factory = common::default_factory(common::clock(0));
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let provider = account.provider.as_ref();
    let data = five_objects(provider);
    let cancel = CancelFlag::new();

    let long = "9".repeat(1025);
    assert_eq!(
        page(provider, &data, 2, Some(&long), &cancel).err().map(|error| error.code()),
        Some("provider.list.page_token.too_long")
    );

    // A page size of 0 is a page-request rejection.
    assert_eq!(
        page(provider, &data, 0, None, &cancel).err().map(|error| error.code()),
        Some("provider.list.page_size")
    );
}

#[test]
fn a_set_cancel_flag_returns_cancelled_and_no_page() {
    let factory = common::default_factory(common::clock(0));
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let provider = account.provider.as_ref();
    let data = five_objects(provider);

    let cancel = CancelFlag::new();
    cancel.set();
    assert_eq!(
        page(provider, &data, 2, None, &cancel).err().map(|error| error.code()),
        Some("provider.cancelled")
    );
}
