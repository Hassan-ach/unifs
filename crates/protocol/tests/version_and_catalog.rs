#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::collections::HashSet;

use common::{decoded, round_trip};
use protocol::{ProtocolVersion, MESSAGE_CATALOG, PROTOCOL_VERSION};

const CATALOG_FIXTURE: &str = include_str!("fixtures/message_catalog.txt");
const VERSION_FIXTURE: &str = include_str!("fixtures/protocol_version.txt");

#[test]
fn protocol_version_is_frozen_at_one() {
    assert_eq!(PROTOCOL_VERSION, ProtocolVersion(1));
    assert_eq!(PROTOCOL_VERSION.0, 1);
}

#[test]
fn protocol_version_fixture_matches_the_constant() {
    let fixture: u16 = VERSION_FIXTURE.trim().parse().unwrap();
    assert_eq!(ProtocolVersion(fixture), PROTOCOL_VERSION);
}

#[test]
fn protocol_version_round_trips_as_a_transparent_integer() {
    round_trip(&PROTOCOL_VERSION);
    let restored: ProtocolVersion = decoded(&PROTOCOL_VERSION);
    assert_eq!(restored, PROTOCOL_VERSION);
}

#[test]
fn message_catalog_matches_the_fixture_line_for_line() {
    assert_eq!(CATALOG_FIXTURE.trim_end(), MESSAGE_CATALOG.join("\n"));
}

#[test]
fn message_catalog_names_are_unique() {
    let mut seen = HashSet::new();
    for name in MESSAGE_CATALOG {
        assert!(seen.insert(*name), "duplicate catalog name {name}");
    }
}

#[test]
fn message_catalog_covers_each_message_family() {
    let families = [
        "envelope.",
        "command.",
        "command_result.",
        "query.",
        "query_result.",
        "request_event.",
        "global_event.",
        "protocol.",
    ];
    for family in families {
        assert!(
            MESSAGE_CATALOG.iter().any(|name| name.starts_with(family)),
            "missing family {family}"
        );
    }
    assert_eq!(MESSAGE_CATALOG.iter().filter(|name| name.starts_with("command.")).count(), 19);
    assert_eq!(
        MESSAGE_CATALOG.iter().filter(|name| name.starts_with("command_result.")).count(),
        18
    );
    assert_eq!(MESSAGE_CATALOG.iter().filter(|name| name.starts_with("query.")).count(), 11);
    assert_eq!(
        MESSAGE_CATALOG.iter().filter(|name| name.starts_with("query_result.")).count(), 11
    );
    assert_eq!(MESSAGE_CATALOG.iter().filter(|name| name.starts_with("request_event.")).count(), 4);
    assert_eq!(MESSAGE_CATALOG.iter().filter(|name| name.starts_with("global_event.")).count(), 7);
}
