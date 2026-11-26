#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

//! spec §6.1, §6.6: piece rules, offset matching, and the open-session finish rule.

mod common;

use unifs_provider_api::{
    CancelFlag, LocationKind, MimeType, ObjectName, ProviderFactory, ProviderObjectId,
    StorageProvider, UploadSession,
};

struct Setup {
    provider: Box<dyn StorageProvider>,
    vault: ProviderObjectId,
    cancel: CancelFlag,
}

fn setup() -> Setup {
    let factory = common::default_factory(common::clock(0));
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let vault = common::block_on(account.provider.ensure_location(LocationKind::Vault))
        .expect("vault folder");
    Setup { provider: account.provider, vault, cancel: CancelFlag::new() }
}

impl Setup {
    fn begin(&self, name: &[u8], total: u64) -> Box<dyn UploadSession + '_> {
        let name = ObjectName::from_bytes(name).expect("name");
        let mime = MimeType::from_bytes(b"application/octet-stream").expect("mime");
        common::block_on(self.provider.begin_upload(&self.vault, &name, total, &mime))
            .expect("session")
    }
}

#[test]
fn empty_misaligned_and_past_end_pieces_store_nothing() {
    let setup = setup();
    let mut session = setup.begin(b"rules.bin", 2 * common::DEFAULT_ALIGNMENT);

    let empty = common::block_on(session.send_piece(0, &[], &setup.cancel)).err();
    assert_eq!(
        empty.map(|error| (error.code(), error.detail())),
        Some(("provider.upload.piece_rule", "empty_piece"))
    );

    let misaligned = common::block_on(session.send_piece(0, b"short", &setup.cancel)).err();
    assert_eq!(
        misaligned.map(|error| (error.code(), error.detail())),
        Some(("provider.upload.piece_rule", "misaligned"))
    );

    let past_end = common::block_on(session.send_piece(
        0,
        &vec![0u8; 2 * common::DEFAULT_ALIGNMENT as usize + 1],
        &setup.cancel,
    ))
    .err();
    assert_eq!(
        past_end.map(|error| (error.code(), error.detail())),
        Some(("provider.upload.piece_rule", "past_end"))
    );

    assert_eq!(common::block_on(session.confirmed_offset()).expect("offset"), 0);
}

#[test]
fn a_mismatched_offset_stores_nothing_and_piece_rules_come_first() {
    let setup = setup();
    let mut session = setup.begin(b"offset.bin", 2 * common::DEFAULT_ALIGNMENT);

    let aligned = vec![0u8; common::DEFAULT_ALIGNMENT as usize];
    let mismatch =
        common::block_on(session.send_piece(common::DEFAULT_ALIGNMENT, &aligned, &setup.cancel))
            .err();
    assert_eq!(mismatch.map(|error| error.code()), Some("provider.upload.offset_mismatch"));
    assert_eq!(common::block_on(session.confirmed_offset()).expect("offset"), 0);

    // Section 6.1 step 3 runs before step 4: an empty piece at a wrong offset
    // reports the piece rule, not the offset mismatch.
    let rule_first = common::block_on(session.send_piece(999, &[], &setup.cancel)).err();
    assert_eq!(rule_first.map(|error| error.code()), Some("provider.upload.piece_rule"));
}

#[test]
fn finish_before_declared_size_returns_incomplete_and_makes_nothing_visible() {
    let setup = setup();
    let mut session = setup.begin(b"partial.bin", 2 * common::DEFAULT_ALIGNMENT);

    let head = vec![7u8; common::DEFAULT_ALIGNMENT as usize];
    assert_eq!(
        common::block_on(session.send_piece(0, &head, &setup.cancel)).expect("aligned send"),
        common::DEFAULT_ALIGNMENT
    );

    // Finish consumes the session handle; the provider-side session staying open
    // is proven by the resume cases of §11 item 10.
    let early = common::block_on(session.finish()).err();
    assert_eq!(early.map(|error| error.code()), Some("provider.upload.incomplete"));

    let future = ProviderObjectId::new("m3".to_owned()).expect("id");
    assert_eq!(
        common::block_on(setup.provider.stat(&future)).err().map(|error| error.code()),
        Some("provider.stat.not_found"),
        "an unfinished upload is not visible"
    );
}
