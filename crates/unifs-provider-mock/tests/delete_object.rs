#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

//! spec §4.3, §6.5: trait delete removes a visible object and moves used back.

mod common;

use unifs_provider_api::{
    CancelFlag, LocationKind, MimeType, ObjectName, ProviderFactory, ProviderObjectId, QuotaState,
    StorageProvider,
};

#[test]
fn delete_removes_the_object_and_subtracts_its_size() {
    let factory = common::factory_with(
        common::clock(0),
        common::DEFAULT_ALIGNMENT,
        true,
        QuotaState::Finite { total_bytes: common::DEFAULT_TOTAL, used_bytes: 0 },
    );
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let provider = account.provider.as_ref();
    let vault = common::block_on(provider.ensure_location(LocationKind::Vault)).expect("vault");

    let name = ObjectName::from_bytes(b"gone.bin").expect("name");
    let mime = MimeType::from_bytes(b"application/octet-stream").expect("mime");
    let mut session =
        common::block_on(provider.begin_upload(&vault, &name, 3, &mime)).expect("session");
    common::block_on(session.send_piece(0, b"abc", &CancelFlag::new())).expect("send");
    let info = common::block_on(session.finish()).expect("finish");
    let id = ProviderObjectId::parse_bytes(&info.provider_object_id).expect("id");

    let used_after = |provider: &dyn StorageProvider| {
        common::block_on(provider.account_info()).expect("account info").quota
    };
    assert_eq!(
        used_after(provider),
        QuotaState::Finite { total_bytes: common::DEFAULT_TOTAL, used_bytes: 3 }
    );

    common::block_on(provider.delete_object(&id)).expect("delete");
    assert_eq!(
        used_after(provider),
        QuotaState::Finite { total_bytes: common::DEFAULT_TOTAL, used_bytes: 0 },
        "the size at deletion is subtracted"
    );
    assert_eq!(
        common::block_on(provider.stat(&id)).err().map(|error| error.code()),
        Some("provider.stat.not_found")
    );

    // A second delete of the same id is provider.delete.not_found.
    assert_eq!(
        common::block_on(provider.delete_object(&id)).err().map(|error| error.code()),
        Some("provider.delete.not_found")
    );
}
