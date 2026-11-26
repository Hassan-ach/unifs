#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

//! spec §5.3, §6.6, §6.11: object stamps from the factory clock and the creation-time fault.

mod common;

use unifs_provider_api::{LocationKind, MimeType, ObjectName, ProviderFactory, ProviderObjectId};

/// Reads one `<millis> <stamp-text>` vector per non-comment line (spec §12).
fn clock_fixture() -> Vec<(i64, &'static str)> {
    std::include_str!("fixtures/clock_stamps.txt")
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| {
            let (millis, stamp) = line.split_once(' ').expect("vector separator");
            (millis.parse().expect("millisecond count"), stamp)
        })
        .collect()
}

fn upload_zero_byte(
    millis: i64,
) -> (
    unifs_provider_mock::MockFactory,
    unifs_provider_api::ObjectInfo,
    Vec<u8>,
    unifs_provider_api::ProviderObjectId,
) {
    let factory = common::default_factory(common::clock(millis));
    let host = common::TestHost::new(common::clock(millis));
    let account = common::block_on(factory.authorize(&host)).expect("account");
    let credentials = account.credentials.bytes().to_vec();
    let vault = common::block_on(account.provider.ensure_location(LocationKind::Vault))
        .expect("vault folder");
    let name = ObjectName::from_bytes(b"stamped.bin").expect("name");
    let mime = MimeType::from_bytes(b"application/octet-stream").expect("mime");
    let session =
        common::block_on(account.provider.begin_upload(&vault, &name, 0, &mime)).expect("session");
    let info = common::block_on(session.finish()).expect("finish");
    let id = ProviderObjectId::parse_bytes(&info.provider_object_id).expect("id");
    (factory, info, credentials, id)
}

#[test]
fn finished_object_stamps_are_the_formatted_clock_counts() {
    for (millis, stamp) in clock_fixture() {
        let (_, info, _, _) = upload_zero_byte(millis);
        assert_eq!(info.created_at.original_string, stamp, "created at {millis}ms");
        assert_eq!(info.modified_at.original_string, stamp, "modified at {millis}ms");
        assert_eq!(info.created_at.parsed_unix_ms, Some(millis));
    }
}

#[test]
fn a_creation_time_fault_changes_creation_only() {
    let (factory, info, credentials, id) = upload_zero_byte(0);
    factory.set_created_at(&credentials, &id, "2001-09-09T01:46:40.123Z").expect("set_created_at");

    let mut expected = info.clone();
    expected.created_at = unifs_provider_api::ProviderTimestamp::from_provider_string(
        "2001-09-09T01:46:40.123Z".to_owned(),
    );
    let stat =
        common::block_on(factory.restore(&credentials).expect("restore").stat(&id)).expect("stat");
    assert_eq!(stat, expected, "creation changed; everything else stayed");
    assert_eq!(stat.modified_at, info.modified_at);
}

#[test]
fn a_65_byte_creation_string_is_rejected_and_changes_nothing() {
    let (factory, info, credentials, id) = upload_zero_byte(0);
    let long = "x".repeat(65);
    assert_eq!(
        factory.set_created_at(&credentials, &id, &long).err().map(|error| error.code()),
        Some("provider.object_info.timestamp")
    );
    let stat =
        common::block_on(factory.restore(&credentials).expect("restore").stat(&id)).expect("stat");
    assert_eq!(stat, info, "the object is unchanged");
}
