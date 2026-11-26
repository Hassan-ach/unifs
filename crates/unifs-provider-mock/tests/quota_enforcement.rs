#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

//! spec §5.5, §6.5: quota pins, reported used movement, and finite-total rejection.

mod common;

use unifs_provider_api::{
    CancelFlag, LocationKind, MimeType, ObjectName, ProviderFactory, QuotaState, StorageProvider,
};

fn finite(total: u64, used: u64) -> QuotaState {
    QuotaState::Finite { total_bytes: total, used_bytes: used }
}

fn begin_session<'a>(
    provider: &'a dyn StorageProvider,
    vault: &unifs_provider_api::ProviderObjectId,
    total: u64,
) -> Box<dyn unifs_provider_api::UploadSession + 'a> {
    let name = ObjectName::from_bytes(b"quota.bin").expect("name");
    let mime = MimeType::from_bytes(b"application/octet-stream").expect("mime");
    common::block_on(provider.begin_upload(vault, &name, total, &mime)).expect("session")
}

#[test]
fn a_pin_followed_by_a_finished_upload_moves_used() {
    let factory = common::factory_with(
        common::clock(0),
        common::DEFAULT_ALIGNMENT,
        true,
        finite(common::DEFAULT_TOTAL, 100),
    );
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let vault = common::block_on(account.provider.ensure_location(LocationKind::Vault))
        .expect("vault folder");

    let mut session = begin_session(account.provider.as_ref(), &vault, 3);
    let cancel = CancelFlag::new();
    common::block_on(session.send_piece(0, b"abc", &cancel)).expect("send");
    common::block_on(session.finish()).expect("finish");

    assert_eq!(
        common::block_on(account.provider.account_info()).expect("account info").quota,
        finite(common::DEFAULT_TOTAL, 103)
    );
}

#[test]
fn begin_past_a_finite_total_is_rejected_and_creates_no_session() {
    let factory =
        common::factory_with(common::clock(0), common::DEFAULT_ALIGNMENT, true, finite(1000, 0));
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let vault = common::block_on(account.provider.ensure_location(LocationKind::Vault))
        .expect("vault folder");

    let name = ObjectName::from_bytes(b"big.bin").expect("name");
    let mime = MimeType::from_bytes(b"application/octet-stream").expect("mime");
    let error = common::block_on(account.provider.begin_upload(&vault, &name, 1001, &mime))
        .err()
        .expect("begin rejected");
    assert_eq!(error.code(), "provider.quota_exceeded");
    assert_eq!(
        unifs_provider_api::retry_after_ms(&error),
        None,
        "no retry-after on a plain quota rejection"
    );

    // The rejected begin allocated no session: the next token is session 1 (§5.2).
    let mut session = begin_session(account.provider.as_ref(), &vault, 500);
    assert_eq!(&session.token().bytes()[9..17], &1u64.to_be_bytes());

    // Send re-checks the current quota, so a shrunken total rejects the send.
    // The piece passes the piece rules (it is the final piece), then §6.5 rejects it.
    factory.set_quota(account.credentials.bytes(), finite(100, 0)).expect("set quota");
    let cancel = CancelFlag::new();
    let piece = vec![0u8; 500];
    let send_error =
        common::block_on(session.send_piece(0, &piece, &cancel)).expect_err("send rejected");
    assert_eq!(send_error.code(), "provider.quota_exceeded");
    assert_eq!(common::block_on(session.confirmed_offset()).expect("offset"), 0);

    // Used already past the total rejects any new object, including zero bytes.
    factory.set_quota(account.credentials.bytes(), finite(10, 20)).expect("set quota");
    let error = common::block_on(account.provider.begin_upload(&vault, &name, 0, &mime))
        .err()
        .expect("zero-byte begin rejected");
    assert_eq!(error.code(), "provider.quota_exceeded");
}

#[test]
fn a_delete_after_the_pin_reduces_reported_used_below_the_pin() {
    let factory = common::default_factory(common::clock(0));
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let credentials = account.credentials.bytes().to_vec();
    let provider = account.provider.as_ref();
    let vault = common::block_on(provider.ensure_location(LocationKind::Vault)).expect("vault");
    let mut session = begin_session(provider, &vault, 100);
    let bytes = vec![1u8; 100];
    common::block_on(session.send_piece(0, &bytes, &CancelFlag::new())).expect("send");
    let info = common::block_on(session.finish()).expect("finish");
    let id =
        unifs_provider_api::ProviderObjectId::parse_bytes(&info.provider_object_id).expect("id");

    // Pin used at 80 while the object sum is 100. Deleting the object makes the
    // sum 0, so reported used is 80 + 0 - 100 (spec §5.5).
    factory.set_quota(credentials.as_slice(), finite(common::DEFAULT_TOTAL, 80)).expect("pin");
    common::block_on(provider.delete_object(&id)).expect("delete");
    assert_eq!(
        common::block_on(provider.account_info()).expect("account info").quota,
        finite(common::DEFAULT_TOTAL, 0)
    );
}

#[test]
fn the_same_declared_size_is_accepted_when_the_quota_is_unlimited() {
    let factory = common::factory_with(
        common::clock(0),
        common::DEFAULT_ALIGNMENT,
        true,
        QuotaState::Unlimited { used_bytes: 0 },
    );
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let vault = common::block_on(account.provider.ensure_location(LocationKind::Vault))
        .expect("vault folder");

    let mut session = begin_session(account.provider.as_ref(), &vault, 1001);
    let cancel = CancelFlag::new();
    let piece = vec![9u8; 1001];
    common::block_on(session.send_piece(0, &piece, &cancel)).expect("send");
    common::block_on(session.finish()).expect("finish");
    assert_eq!(
        common::block_on(account.provider.account_info()).expect("account info").quota,
        QuotaState::Unlimited { used_bytes: 1001 }
    );
}
