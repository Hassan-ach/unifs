#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

//! spec §6.3: restore of one factory's credential reaches the same store.
//!
//! The same-store behavior belongs to §6.3, introduced (and red-verified) with
//! §11 item 3; this item adds the end-to-end verification after a finished upload.
//! Byte identity is checked through the stat checksum until download exists (§11 item 14).

mod common;

use unifs_provider_api::{CancelFlag, LocationKind, MimeType, ObjectName, ProviderFactory};

#[test]
fn restore_of_finished_upload_stats_the_same_object() {
    let factory = common::default_factory(common::clock(0));
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let credentials = account.credentials.bytes().to_vec();
    let vault = common::block_on(account.provider.ensure_location(LocationKind::Vault))
        .expect("vault folder");

    let name = ObjectName::from_bytes(b"kept.bin").expect("name");
    let mime = MimeType::from_bytes(b"application/octet-stream").expect("mime");
    let mut session =
        common::block_on(account.provider.begin_upload(&vault, &name, 3, &mime)).expect("session");
    let cancel = CancelFlag::new();
    common::block_on(session.send_piece(0, b"abc", &cancel)).expect("send");
    let info = common::block_on(session.finish()).expect("finish");

    let restored = factory.restore(&credentials).expect("restore");
    let object_id =
        unifs_provider_api::ProviderObjectId::parse_bytes(&info.provider_object_id).expect("id");
    let stat = common::block_on(restored.stat(&object_id)).expect("stat after restore");
    assert_eq!(stat, info);

    // The same bytes are still rejected by another factory (§6.3).
    let second = common::default_factory(common::clock(0));
    assert_eq!(
        second.restore(&credentials).err().map(|error| error.code()),
        Some("provider.credentials.rejected")
    );
}
