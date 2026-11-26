#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

//! spec §5.5, §6.5: account info reports the quota copied at authorize.

mod common;

use unifs_provider_api::{ProviderFactory, QuotaState};

fn quota(quota: QuotaState) -> QuotaState {
    let factory = common::factory_with(common::clock(0), common::DEFAULT_ALIGNMENT, true, quota);
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let info = common::block_on(account.provider.account_info()).expect("account info");
    info.quota
}

#[test]
fn default_quota_is_finite_drive_stand_in() {
    assert_eq!(
        quota(QuotaState::Finite { total_bytes: common::DEFAULT_TOTAL, used_bytes: 0 }),
        QuotaState::Finite { total_bytes: common::DEFAULT_TOTAL, used_bytes: 0 }
    );
}

#[test]
fn unlimited_and_unknown_quotas_are_reported_unchanged() {
    assert_eq!(
        quota(QuotaState::Unlimited { used_bytes: 7 }),
        QuotaState::Unlimited { used_bytes: 7 }
    );
    assert_eq!(
        quota(QuotaState::Unknown { used_bytes: Some(9) }),
        QuotaState::Unknown { used_bytes: Some(9) }
    );
    assert_eq!(
        quota(QuotaState::Unknown { used_bytes: None }),
        QuotaState::Unknown { used_bytes: None }
    );
}
