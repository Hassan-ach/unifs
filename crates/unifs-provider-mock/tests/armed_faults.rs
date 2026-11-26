#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

//! spec §4.4, §7.3: one-shot armed faults fire once and refuse disallowed codes.

mod common;

use unifs_provider_api::{retry_after_ms, ProviderFactory};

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

    // The arm is spent: the following call succeeds.
    let info = common::block_on(account.provider.account_info()).expect("following call");
    assert_eq!(info.display_identifier.as_str(), "user-1@mock.local");

    // A second arm without a retry-after reports none.
    factory
        .arm_failure(&credentials, "account_info", "provider.rate_limited", None)
        .expect("arm without retry-after");
    let error = common::block_on(account.provider.account_info()).expect_err("armed failure");
    assert_eq!(error.code(), "provider.rate_limited");
    assert_eq!(retry_after_ms(&error), None);
    assert!(common::block_on(account.provider.account_info()).is_ok());
}

#[test]
fn arming_a_code_the_operation_does_not_allow_is_refused() {
    let factory = common::default_factory(common::clock(0));
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let credentials = account.credentials.bytes().to_vec();

    // Section 7.3: capabilities allows only provider.capabilities.alignment.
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

    // An unknown operation name is refused the same way.
    assert_eq!(
        factory
            .arm_failure(&credentials, "not_an_operation", "provider.transient", None)
            .err()
            .map(|error| error.code()),
        Some("provider.internal")
    );

    // A code outside the operation's section 7.3 row is refused.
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
