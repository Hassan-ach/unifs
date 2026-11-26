#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

//! spec §6.7, §6.8: the fail-after limits on send and on download bodies.

mod common;

use proptest::prelude::*;
use unifs_provider_api::{
    confirmed_offset_accepted, CancelFlag, LocationKind, MimeType, ObjectName, ProviderFactory,
    QuotaState, StorageProvider,
};

fn finite(total: u64) -> QuotaState {
    QuotaState::Finite { total_bytes: common::DEFAULT_TOTAL, used_bytes: total }
}

fn factory_with(alignment: u64) -> unifs_provider_mock::MockFactory {
    common::factory_with(common::clock(0), alignment, true, finite(0))
}

fn begin(
    provider: &dyn StorageProvider,
    total: u64,
) -> Box<dyn unifs_provider_api::UploadSession + '_> {
    let name = ObjectName::from_bytes(b"fail.bin").expect("name");
    let mime = MimeType::from_bytes(b"application/octet-stream").expect("mime");
    let vault = common::block_on(provider.ensure_location(LocationKind::Vault)).expect("vault");
    common::block_on(provider.begin_upload(&vault, &name, total, &mime)).expect("session")
}

#[test]
fn the_failing_send_returns_transient_and_stays_inside_the_piece() {
    let factory = factory_with(4);
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let credentials = account.credentials.bytes().to_vec();

    let piece = vec![5u8; 10];
    let mut session = begin(account.provider.as_ref(), 10);
    factory.arm_fail_after_upload(&credentials, 6).expect("arm");

    let error = common::block_on(session.send_piece(0, &piece, &CancelFlag::new()))
        .expect_err("failing send");
    assert_eq!(error.code(), "provider.transient");
    // The greatest multiple of 4 in (0, 6] is 4.
    assert_eq!(common::block_on(session.confirmed_offset()).expect("offset"), 4);

    // The session is open: the remainder completes the object.
    common::block_on(session.send_piece(4, &piece[4..], &CancelFlag::new())).expect("rest");
    let info = common::block_on(session.finish()).expect("finish");
    assert_eq!(info.size, 10);

    let mut body = common::block_on(account.provider.open_download(
        &unifs_provider_api::ProviderObjectId::parse_bytes(&info.provider_object_id).expect("id"),
        None,
    ))
    .expect("open");
    assert_eq!(
        common::block_on(body.read_chunk(64, &CancelFlag::new())).expect("bytes"),
        piece,
        "the stored prefix plus the rest equals the piece"
    );
}

#[test]
fn sends_within_the_limit_succeed_and_the_offset_stays_without_a_step() {
    let factory = factory_with(common::DEFAULT_ALIGNMENT);
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let credentials = account.credentials.bytes().to_vec();
    let alignment = common::DEFAULT_ALIGNMENT;

    let head = vec![0u8; alignment as usize];
    let mut session = begin(account.provider.as_ref(), 2 * alignment);
    factory.arm_fail_after_upload(&credentials, alignment + 100).expect("arm");

    // An end within the limit succeeds and leaves the limit armed.
    assert_eq!(
        common::block_on(session.send_piece(0, &head, &CancelFlag::new())).expect("within limit"),
        alignment
    );

    // end 2A > N: the arm fires, but no accepted offset lies in (A, A + 100].
    let error = common::block_on(session.send_piece(alignment, &head, &CancelFlag::new()))
        .expect_err("failing send");
    assert_eq!(error.code(), "provider.transient");
    assert_eq!(common::block_on(session.confirmed_offset()).expect("offset unchanged"), alignment);

    // A later arm replaces an unspent limit (§4.4).
    factory.arm_fail_after_upload(&credentials, 2 * alignment).expect("re-arm");
    assert_eq!(
        common::block_on(session.send_piece(alignment, &head, &CancelFlag::new()))
            .expect("within new limit"),
        2 * alignment
    );
    common::block_on(Box::new(session).finish()).expect("finish");
}

#[test]
fn a_download_body_returns_at_most_n_then_transient_then_continues() {
    let factory = factory_with(common::DEFAULT_ALIGNMENT);
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let credentials = account.credentials.bytes().to_vec();

    let name = ObjectName::from_bytes(b"abc.bin").expect("name");
    let mime = MimeType::from_bytes(b"application/octet-stream").expect("mime");
    let vault =
        common::block_on(account.provider.ensure_location(LocationKind::Vault)).expect("vault");
    let mut session =
        common::block_on(account.provider.begin_upload(&vault, &name, 3, &mime)).expect("session");
    common::block_on(session.send_piece(0, b"abc", &CancelFlag::new())).expect("send");
    let info = common::block_on(session.finish()).expect("finish");
    let id =
        unifs_provider_api::ProviderObjectId::parse_bytes(&info.provider_object_id).expect("id");

    // The arm attaches to the next body opened and opening spends the assignment.
    factory.arm_fail_after_download(&credentials, 2).expect("arm");
    let mut limited = common::block_on(account.provider.open_download(&id, None)).expect("open");
    let mut unlimited = common::block_on(account.provider.open_download(&id, None)).expect("open");

    assert_eq!(
        common::block_on(unlimited.read_chunk(16, &CancelFlag::new())).expect("no limit"),
        b"abc"
    );
    assert_eq!(
        common::block_on(limited.read_chunk(16, &CancelFlag::new())).expect("at most N"),
        b"ab"
    );
    let error =
        common::block_on(limited.read_chunk(16, &CancelFlag::new())).expect_err("failing read");
    assert_eq!(error.code(), "provider.transient");
    assert_eq!(
        common::block_on(limited.read_chunk(16, &CancelFlag::new())).expect("later read continues"),
        b"c"
    );
    assert_eq!(
        common::block_on(limited.read_chunk(16, &CancelFlag::new())).expect("exhausted"),
        Vec::<u8>::new()
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// spec §6.7: the failing send's offset passes confirmed_offset_accepted,
    /// stays inside the attempted piece, is at most N, and the stored prefix
    /// completes the object with the rest of the piece.
    #[test]
    fn failing_send_stores_a_prefix_that_completes_the_object(
        piece in proptest::collection::vec(any::<u8>(), 1..64),
        limit in 0u64..64,
        alignment in 1u64..17,
    ) {
        prop_assume!(piece.len() as u64 > limit);
        let factory = factory_with(alignment);
        let host = common::TestHost::new(common::clock(0));
        let account = common::block_on(factory.authorize(&host)).expect("account");
        let credentials = account.credentials.bytes().to_vec();

        let total = piece.len() as u64;
        let mut session = begin(account.provider.as_ref(), total);
        factory.arm_fail_after_upload(&credentials, limit).expect("arm");

        let error = common::block_on(session.send_piece(0, &piece, &CancelFlag::new()));
        prop_assert_eq!(
            error.err().map(|e| e.code().to_owned()),
            Some("provider.transient".to_owned())
        );

        let offset = common::block_on(session.confirmed_offset()).expect("offset");
        prop_assert!(offset <= limit, "offset {offset} exceeds the limit {limit}");
        prop_assert!(offset <= total, "offset {offset} leaves the attempted piece");
        prop_assert!(
            confirmed_offset_accepted(alignment, total, offset).is_ok(),
            "offset must be accepted"
        );

        common::block_on(session.send_piece(offset, &piece[offset as usize..], &CancelFlag::new()))
            .expect("rest of the piece is accepted");
        let info = common::block_on(Box::new(session).finish()).expect("finish");
        prop_assert_eq!(info.size, total);

        let id = unifs_provider_api::ProviderObjectId::parse_bytes(&info.provider_object_id)
            .expect("id");
        let mut body =
            common::block_on(account.provider.open_download(&id, None)).expect("open");
        let bytes =
            common::block_on(body.read_chunk(1024, &CancelFlag::new())).expect("read");
        prop_assert_eq!(bytes, piece);
    }
}
