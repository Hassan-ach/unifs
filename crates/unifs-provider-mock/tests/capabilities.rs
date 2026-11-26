#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

//! spec §4.1, §5.1: capabilities are fixed per factory and copied to accounts.

mod common;

use unifs_provider_api::{ProviderChecksumAlg, ProviderFactory};
use unifs_provider_mock::MockFactory;

fn capabilities(factory: &MockFactory) -> unifs_provider_api::Capabilities {
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    account.provider.capabilities().expect("capabilities")
}

#[test]
fn default_capabilities_match_drive_stand_in() {
    let factory = common::default_factory(common::clock(0));
    let caps = capabilities(&factory);
    assert_eq!(caps.piece_alignment, common::DEFAULT_ALIGNMENT);
    assert_eq!(caps.checksum_algorithm, ProviderChecksumAlg::Md5);
    assert!(caps.range_reads);
}

#[test]
fn configured_alignment_and_range_flag_are_copied() {
    let factory = common::factory_with(
        common::clock(0),
        1,
        false,
        unifs_provider_api::QuotaState::Finite {
            total_bytes: common::DEFAULT_TOTAL,
            used_bytes: 0,
        },
    );
    let caps = capabilities(&factory);
    assert_eq!(caps.piece_alignment, 1);
    assert_eq!(caps.checksum_algorithm, ProviderChecksumAlg::Md5);
    assert!(!caps.range_reads);
}

#[test]
fn zero_alignment_is_rejected_at_construction() {
    let result = unifs_provider_mock::build_factory(
        common::clock(0),
        0,
        true,
        unifs_provider_api::QuotaState::Finite {
            total_bytes: common::DEFAULT_TOTAL,
            used_bytes: 0,
        },
    );
    assert_eq!(result.err().map(|error| error.code()), Some("provider.capabilities.alignment"));
}
