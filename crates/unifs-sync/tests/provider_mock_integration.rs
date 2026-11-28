#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod support;

use std::sync::Arc;

use unifs_provider_api::{
    validate_object_name, AuthHost, CancelFlag, Clock, ConnectedAccount, LocationKind, MimeType,
    ObjectName, ProviderFactory, ProviderFuture, ProviderObjectId, QuotaState,
};
use unifs_provider_mock::build_factory;
use unifs_sync::{change_record_candidate, select_revision_winner, upload_object};
use unifs_testkit::{build_manual_clock, poll_once};
use unifs_types::ProviderTimestamp;

use support::{change_name, revision};

struct TestHost {
    clock: Arc<dyn Clock>,
    cancel: CancelFlag,
}

impl AuthHost for TestHost {
    fn open_url(&self, _url: &[u8]) -> Result<(), unifs_provider_api::Error> {
        Ok(())
    }

    fn cancel_flag(&self) -> &CancelFlag {
        &self.cancel
    }

    fn clock(&self) -> &dyn Clock {
        self.clock.as_ref()
    }
}

fn run<T>(future: ProviderFuture<'_, T>) -> Result<T, unifs_provider_api::Error> {
    poll_once(future).unwrap()
}

fn account() -> (unifs_provider_mock::MockFactory, ConnectedAccount) {
    let clock = Arc::new(build_manual_clock(1_700_000_000_000).unwrap());
    let factory = build_factory(
        clock.clone(),
        262_144,
        true,
        QuotaState::Finite { total_bytes: 1_000_000, used_bytes: 0 },
    )
    .unwrap();
    let host = TestHost { clock, cancel: CancelFlag::new() };
    let account = run(factory.authorize(&host)).unwrap();
    (factory, account)
}

fn object_name(text: &str) -> ObjectName {
    validate_object_name(text.as_bytes()).unwrap()
}

#[test]
fn the_upload_port_finishes_a_visible_record_object() {
    let (_factory, account) = account();
    let location = run(account.provider.ensure_location(LocationKind::Vault)).unwrap();
    let name = object_name(&change_name(3, "0a1b2c3d"));
    let mime = MimeType::from_bytes(b"application/octet-stream").unwrap();
    let cancel = CancelFlag::new();
    let bytes = b"change-record-bytes";

    let info =
        run(upload_object(account.provider.as_ref(), &location, &name, bytes, &mime, &cancel))
            .unwrap();
    assert_eq!(info.name, name.as_bytes());
    assert_eq!(info.size, bytes.len() as u64);

    let found = run(account.provider.find_by_name(&location, &name)).unwrap();
    assert_eq!(found.len(), 1);
    let candidate = change_record_candidate(&found[0]).unwrap();
    assert_eq!(candidate.name.suffix_hex(), "0a1b2c3d");
    let winner = select_revision_winner(&[candidate], revision(3)).unwrap();
    assert_eq!(winner.name.revision(), revision(3));
}

#[test]
fn the_upload_port_finishes_a_zero_length_object() {
    let (_factory, account) = account();
    let location = run(account.provider.ensure_location(LocationKind::Vault)).unwrap();
    let name = object_name(&change_name(4, "00000001"));
    let mime = MimeType::from_bytes(b"application/octet-stream").unwrap();
    let cancel = CancelFlag::new();

    let info = run(upload_object(account.provider.as_ref(), &location, &name, &[], &mime, &cancel))
        .unwrap();
    assert_eq!(info.size, 0);
    let found = run(account.provider.find_by_name(&location, &name)).unwrap();
    assert_eq!(found.len(), 1);
}

#[test]
fn duplicate_records_with_controlled_creation_times_pick_the_earliest() {
    let (factory, account) = account();
    let location = run(account.provider.ensure_location(LocationKind::Vault)).unwrap();
    let name = object_name(&change_name(5, "00000001"));
    let mime = MimeType::from_bytes(b"application/octet-stream").unwrap();
    let cancel = CancelFlag::new();

    let first =
        run(upload_object(account.provider.as_ref(), &location, &name, b"first", &mime, &cancel))
            .unwrap();
    let second =
        run(upload_object(account.provider.as_ref(), &location, &name, b"second", &mime, &cancel))
            .unwrap();

    let first_id = ProviderObjectId::parse_bytes(&first.provider_object_id).unwrap();
    let second_id = ProviderObjectId::parse_bytes(&second.provider_object_id).unwrap();
    factory.set_created_at(account.credentials.bytes(), &first_id, "2026-01-01T00:00:02Z").unwrap();
    factory
        .set_created_at(account.credentials.bytes(), &second_id, "2026-01-01T00:00:01Z")
        .unwrap();

    let found = run(account.provider.find_by_name(&location, &name)).unwrap();
    assert_eq!(found.len(), 2);
    let candidates: Vec<_> =
        found.iter().map(|object| change_record_candidate(object).unwrap()).collect();
    let winner = select_revision_winner(&candidates, revision(5)).unwrap();
    assert_eq!(winner.object.provider_object_id, second.provider_object_id);
    let expected = ProviderTimestamp::from_provider_string("2026-01-01T00:00:01Z".to_owned());
    assert_eq!(winner.object.created_at, expected);
}
