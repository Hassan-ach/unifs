#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

//! spec §5.4, §6.6: uploads stay hidden until finish and carry the MD5 of their bytes.

mod common;

use unifs_provider_api::{
    CancelFlag, LocationKind, MimeType, ObjectName, ProviderChecksumAlg, ProviderFactory,
    ProviderHash, ProviderObjectId, StorageProvider,
};

/// Reads one `<input-hex>;<digest-hex>` vector per non-comment line (spec §12).
fn md5_fixture() -> Vec<(Vec<u8>, String)> {
    let text = std::include_str!("fixtures/md5_vectors.txt");
    text.lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| {
            let (input, digest) = line.split_once(';').expect("vector separator");
            (hex_decode(input), digest.to_owned())
        })
        .collect()
}

fn hex_decode(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|index| u8::from_str_radix(&text[index..index + 2], 16).expect("hex byte"))
        .collect()
}

fn digest_hex(hash: &ProviderHash) -> String {
    hash.digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn vault_location(provider: &dyn StorageProvider) -> ProviderObjectId {
    common::block_on(provider.ensure_location(LocationKind::Vault)).expect("vault folder")
}

#[test]
fn upload_is_hidden_until_finish_then_visible_with_the_fixture_md5() {
    let fixture = md5_fixture();
    let abc = &fixture[1];
    assert_eq!(abc.0, b"abc");

    let factory = common::default_factory(common::clock(0));
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let vault = vault_location(account.provider.as_ref());

    let name = ObjectName::from_bytes(b"hello.txt").expect("name");
    let mime = MimeType::from_bytes(b"text/plain").expect("mime");
    let mut session =
        common::block_on(account.provider.begin_upload(&vault, &name, 3, &mime)).expect("session");

    // Token layout of section 5.2: version 1, account 1, session 1, big-endian.
    let token = session.token();
    assert_eq!(token.len(), 17);
    assert_eq!(token.bytes()[0], 1);
    assert_eq!(&token.bytes()[1..9], &1u64.to_be_bytes());
    assert_eq!(&token.bytes()[9..17], &1u64.to_be_bytes());

    // The future object id is not visible while the session is open (spec §6.6).
    let future = ProviderObjectId::new("m3".to_owned()).expect("id");
    assert_eq!(
        common::block_on(account.provider.stat(&future)).err().map(|error| error.code()),
        Some("provider.stat.not_found")
    );

    assert_eq!(common::block_on(session.confirmed_offset()).expect("offset"), 0);
    let cancel = CancelFlag::new();
    assert_eq!(common::block_on(session.send_piece(0, b"abc", &cancel)).expect("send"), 3);
    assert_eq!(common::block_on(session.confirmed_offset()).expect("offset"), 3);

    let info = common::block_on(session.finish()).expect("finish");
    assert_eq!(info.provider_object_id, b"m3");
    assert_eq!(info.name, b"hello.txt");
    assert_eq!(info.size, 3);
    assert_eq!(info.checksum.as_ref().map(digest_hex).as_deref(), Some(abc.1.as_str()));
    assert_eq!(info.checksum.as_ref().map(|hash| hash.algorithm), Some(ProviderChecksumAlg::Md5));

    let stored = common::block_on(account.provider.stat(&future)).expect("visible now");
    assert_eq!(stored, info);
}

#[test]
fn zero_byte_object_carries_the_empty_md5() {
    let fixture = md5_fixture();
    let empty = &fixture[0];
    assert!(empty.0.is_empty());

    let factory = common::default_factory(common::clock(0));
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let vault = vault_location(account.provider.as_ref());

    let name = ObjectName::from_bytes(b"empty.bin").expect("name");
    let mime = MimeType::from_bytes(b"application/octet-stream").expect("mime");
    let session =
        common::block_on(account.provider.begin_upload(&vault, &name, 0, &mime)).expect("session");
    let info = common::block_on(session.finish()).expect("zero-byte finish");
    assert_eq!(info.size, 0);
    assert_eq!(info.checksum.as_ref().map(digest_hex).as_deref(), Some(empty.1.as_str()));
}

#[test]
fn a_short_final_piece_finishes_without_alignment() {
    let factory = common::default_factory(common::clock(0));
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let vault = vault_location(account.provider.as_ref());

    let name = ObjectName::from_bytes(b"final.bin").expect("name");
    let mime = MimeType::from_bytes(b"application/octet-stream").expect("mime");
    let total = common::DEFAULT_ALIGNMENT + 3;
    let mut session = common::block_on(account.provider.begin_upload(&vault, &name, total, &mime))
        .expect("session");
    let cancel = CancelFlag::new();
    let head = vec![0u8; common::DEFAULT_ALIGNMENT as usize];
    assert_eq!(
        common::block_on(session.send_piece(0, &head, &cancel)).expect("aligned send"),
        head.len() as u64
    );
    assert_eq!(
        common::block_on(session.send_piece(head.len() as u64, b"abc", &cancel)).expect("final"),
        total
    );
    let info = common::block_on(Box::new(session).finish()).expect("finish");
    assert_eq!(info.size, total);
}
