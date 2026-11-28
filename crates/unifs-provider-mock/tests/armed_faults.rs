#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

mod common;

use unifs_provider_api::{
    retry_after_ms, CancelFlag, LocationKind, MimeType, ObjectName, ProviderFactory,
};

#[test]
fn one_shot_rate_limit_on_account_info_fires_once_with_the_armed_retry_after() {
    let factory = common::default_factory(common::clock(0));
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let credentials = account.credentials.bytes().to_vec();

    factory
        .arm_failure(&credentials, "account_info", "provider.rate_limited", Some(500))
        .expect("arm");
    let error = common::block_on(account.provider.account_info()).expect_err("armed failure");
    assert_eq!(error.code(), "provider.rate_limited");
    assert_eq!(retry_after_ms(&error), Some(500), "the armed retry-after is transported");

    let info = common::block_on(account.provider.account_info()).expect("following call");
    assert_eq!(info.display_identifier.as_str(), "user-1@mock.local");

    factory
        .arm_failure(&credentials, "account_info", "provider.rate_limited", None)
        .expect("arm without retry-after");
    let error = common::block_on(account.provider.account_info()).expect_err("armed failure");
    assert_eq!(error.code(), "provider.rate_limited");
    assert_eq!(retry_after_ms(&error), None);
    assert!(common::block_on(account.provider.account_info()).is_ok());
}

#[test]
fn a_staged_arm_skips_then_fails_persistently_on_begin_upload() {
    let factory = common::default_factory(common::clock(0));
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let credentials = account.credentials.bytes().to_vec();

    factory
        .arm_failure_after(&credentials, "begin_upload", "provider.quota_exceeded", Some(1500), 1)
        .expect("arm");
    let location =
        common::block_on(account.provider.ensure_location(LocationKind::Data)).expect("location");
    let name = ObjectName::from_bytes(b"first.bin").expect("name");
    let mime = MimeType::from_bytes(b"application/octet-stream").expect("mime");

    assert!(
        common::block_on(account.provider.begin_upload(&location, &name, 4, &mime)).is_ok(),
        "the skipped call succeeds"
    );
    let second = match common::block_on(account.provider.begin_upload(&location, &name, 4, &mime)) {
        Err(error) => error,
        Ok(_) => panic!("the arm fires after the skip"),
    };
    assert_eq!(second.code(), "provider.quota_exceeded");
    let third = match common::block_on(account.provider.begin_upload(&location, &name, 4, &mime)) {
        Err(error) => error,
        Ok(_) => panic!("the arm persists"),
    };
    assert_eq!(third.code(), "provider.quota_exceeded");
}

#[test]
fn arming_a_code_the_operation_does_not_allow_is_refused() {
    let factory = common::default_factory(common::clock(0));
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let credentials = account.credentials.bytes().to_vec();

    assert_eq!(
        factory
            .arm_failure(&credentials, "capabilities", "provider.rate_limited", None)
            .err()
            .map(|error| error.code()),
        Some("provider.internal")
    );
    assert!(
        account.provider.capabilities().is_ok(),
        "the following capabilities call still succeeds"
    );

    assert_eq!(
        factory
            .arm_failure(&credentials, "not_an_operation", "provider.transient", None)
            .err()
            .map(|error| error.code()),
        Some("provider.internal")
    );

    assert_eq!(
        factory
            .arm_failure(&credentials, "revoke", "provider.cancelled", None)
            .err()
            .map(|error| error.code()),
        Some("provider.internal")
    );
}

#[test]
fn an_armed_code_fires_on_its_operation_and_is_spent() {
    let factory = common::default_factory(common::clock(0));
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let credentials = account.credentials.bytes().to_vec();
    let vault =
        common::block_on(account.provider.ensure_location(unifs_provider_api::LocationKind::Vault))
            .expect("vault");

    factory.arm_failure(&credentials, "stat", "provider.auth.expired", None).expect("arm stat");
    assert_eq!(
        common::block_on(account.provider.stat(&vault)).err().map(|error| error.code()),
        Some("provider.auth.expired"),
        "the armed code fires regardless of the real outcome"
    );
    assert!(
        common::block_on(account.provider.stat(&vault)).is_ok(),
        "the arm is spent after one shot"
    );
}

#[test]
fn send_confirmed_offset_and_read_each_spend_their_own_arm() {
    let factory = common::default_factory(common::clock(0));
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let credentials = account.credentials.bytes().to_vec();
    let provider = account.provider.as_ref();
    let vault = common::block_on(provider.ensure_location(LocationKind::Vault)).expect("vault");
    let name = ObjectName::from_bytes(b"armed.bin").expect("name");
    let mime = MimeType::from_bytes(b"application/octet-stream").expect("mime");
    let mut session =
        common::block_on(provider.begin_upload(&vault, &name, 3, &mime)).expect("session");

    factory
        .arm_failure(&credentials, "send_piece", "provider.rate_limited", Some(25))
        .expect("arm send");
    let send_error = common::block_on(session.send_piece(0, b"abc", &CancelFlag::new()))
        .expect_err("armed send");
    assert_eq!(send_error.code(), "provider.rate_limited");
    assert_eq!(retry_after_ms(&send_error), Some(25));
    assert_eq!(common::block_on(session.confirmed_offset()).expect("offset unchanged"), 0);

    factory
        .arm_failure(&credentials, "confirmed_offset", "provider.transient", None)
        .expect("arm offset");
    assert_eq!(
        common::block_on(session.confirmed_offset()).err().map(|error| error.code()),
        Some("provider.transient")
    );
    assert_eq!(common::block_on(session.confirmed_offset()).expect("arm spent"), 0);

    common::block_on(session.send_piece(0, b"abc", &CancelFlag::new())).expect("send");
    let info = common::block_on(session.finish()).expect("finish");
    let id =
        unifs_provider_api::ProviderObjectId::parse_bytes(&info.provider_object_id).expect("id");
    let mut body = common::block_on(provider.open_download(&id, None)).expect("open");

    factory
        .arm_failure(&credentials, "read_chunk", "provider.rate_limited", None)
        .expect("arm read");
    assert_eq!(
        common::block_on(body.read_chunk(16, &CancelFlag::new())).err().map(|error| error.code()),
        Some("provider.rate_limited")
    );
    assert_eq!(
        common::block_on(body.read_chunk(16, &CancelFlag::new())).expect("arm spent"),
        b"abc"
    );
}

#[test]
fn arming_authorize_requires_credentials_this_factory_issued() {
    let factory = common::default_factory(common::clock(0));
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");

    assert_eq!(
        factory
            .arm_failure(
                &common::fabricated_credentials(9),
                "authorize",
                "provider.transient",
                None,
            )
            .err()
            .map(|error| error.code()),
        Some("provider.credentials.rejected")
    );
    let next = common::block_on(factory.authorize(&host)).expect("unknown bytes armed nothing");
    assert_eq!(next.display_identifier.as_str(), "user-2@mock.local");

    factory
        .arm_failure(account.credentials.bytes(), "authorize", "provider.transient", None)
        .expect("issued credentials may arm the next authorize");
    assert_eq!(
        common::block_on(factory.authorize(&host)).err().map(|error| error.code()),
        Some("provider.transient")
    );
    assert!(common::block_on(factory.authorize(&host)).is_ok(), "the authorize arm is spent");
}
