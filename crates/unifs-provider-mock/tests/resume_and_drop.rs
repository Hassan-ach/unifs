#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

//! spec §4.3, §6.6: resume reopens the live session; lost tokens are session_missing.

mod common;

use unifs_provider_api::{
    CancelFlag, LocationKind, MimeType, ObjectName, ProviderFactory, StorageProvider, UploadToken,
};

fn forged_token(session: u64) -> UploadToken {
    let mut bytes = Vec::with_capacity(17);
    bytes.push(1);
    bytes.extend_from_slice(&1u64.to_be_bytes());
    bytes.extend_from_slice(&session.to_be_bytes());
    UploadToken::from_bytes(&bytes).expect("valid token layout")
}

fn vault_of(provider: &dyn StorageProvider) -> unifs_provider_api::ProviderObjectId {
    common::block_on(provider.ensure_location(LocationKind::Vault)).expect("vault folder")
}

#[test]
fn resume_continues_at_the_confirmed_offset() {
    let factory = common::default_factory(common::clock(0));
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let vault = vault_of(account.provider.as_ref());

    let name = ObjectName::from_bytes(b"resume.bin").expect("name");
    let mime = MimeType::from_bytes(b"application/octet-stream").expect("mime");
    let total = 2 * common::DEFAULT_ALIGNMENT;
    let mut session = common::block_on(account.provider.begin_upload(&vault, &name, total, &mime))
        .expect("session");
    let token = session.token().bytes().to_vec();

    let cancel = CancelFlag::new();
    let head = vec![3u8; common::DEFAULT_ALIGNMENT as usize];
    assert_eq!(
        common::block_on(session.send_piece(0, &head, &cancel)).expect("aligned send"),
        common::DEFAULT_ALIGNMENT
    );

    let mut resumed = common::block_on(
        account.provider.resume_upload(&UploadToken::from_bytes(&token).expect("token")),
    )
    .expect("resume");
    assert_eq!(
        common::block_on(resumed.confirmed_offset()).expect("durable offset"),
        common::DEFAULT_ALIGNMENT
    );

    let tail = vec![3u8; common::DEFAULT_ALIGNMENT as usize];
    assert_eq!(
        common::block_on(resumed.send_piece(common::DEFAULT_ALIGNMENT, &tail, &cancel))
            .expect("send after resume"),
        total
    );
    let info = common::block_on(resumed.finish()).expect("finish after resume");
    assert_eq!(info.size, total);
}

#[test]
fn unknown_dropped_and_finished_tokens_return_session_missing() {
    let factory = common::default_factory(common::clock(0));
    let host = common::TestHost::new(common::clock(0));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let vault = vault_of(account.provider.as_ref());
    let credentials = account.credentials.bytes().to_vec();

    // A well-formed 17-byte token this account never issued.
    assert_eq!(
        common::block_on(account.provider.resume_upload(&forged_token(99)))
            .err()
            .map(|error| error.code()),
        Some("provider.upload.session_missing")
    );

    // A dropped session: the old handle and resume both lose the token.
    let name = ObjectName::from_bytes(b"dropped.bin").expect("name");
    let mime = MimeType::from_bytes(b"application/octet-stream").expect("mime");
    let session =
        common::block_on(account.provider.begin_upload(&vault, &name, 0, &mime)).expect("session");
    let token = session.token().bytes().to_vec();
    factory.drop_session(&credentials, &token).expect("drop");
    assert_eq!(
        common::block_on(session.confirmed_offset()).err().map(|error| error.code()),
        Some("provider.upload.session_missing")
    );
    assert_eq!(
        common::block_on(account.provider.resume_upload(&forged_token(1)))
            .err()
            .map(|error| error.code()),
        Some("provider.upload.session_missing")
    );

    // Unknown credential bytes change nothing.
    assert_eq!(
        factory
            .drop_session(&common::fabricated_credentials(42), &token)
            .err()
            .map(|error| error.code()),
        Some("provider.credentials.rejected")
    );

    // A token whose finish already succeeded is gone.
    let name = ObjectName::from_bytes(b"done.bin").expect("name");
    let mime = MimeType::from_bytes(b"application/octet-stream").expect("mime");
    let session =
        common::block_on(account.provider.begin_upload(&vault, &name, 0, &mime)).expect("session");
    let token = session.token().bytes().to_vec();
    common::block_on(session.finish()).expect("finish");
    assert_eq!(
        common::block_on(
            account.provider.resume_upload(&UploadToken::from_bytes(&token).expect("t"))
        )
        .err()
        .map(|error| error.code()),
        Some("provider.upload.session_missing")
    );
}
