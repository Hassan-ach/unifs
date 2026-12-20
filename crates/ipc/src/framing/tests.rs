use super::*;
use protocol::Query;

#[test]
fn serialize_ui_to_core_ping() {
    let envelope = WireEnvelope::new(UiToCore::Ping);
    let json = serialize(&envelope).expect("serialize");
    let deserialized = deserialize_ui_to_core(&json).expect("deserialize");
    assert!(matches!(deserialized.body, UiToCore::Ping));
}

#[test]
fn serialize_ui_to_core_query() {
    let envelope =
        WireEnvelope::new(UiToCore::Query { correlation: 42, query: Query::GetSessionState });
    let json = serialize(&envelope).expect("serialize");
    let deserialized = deserialize_ui_to_core(&json).expect("deserialize");
    match deserialized.body {
        UiToCore::Query { correlation, query } => {
            assert_eq!(correlation, 42);
            assert!(matches!(query, Query::GetSessionState));
        }
        _ => panic!("unexpected variant"),
    }
}

#[test]
fn deserialize_core_to_ui_pong() {
    let json = r#"{"version":1,"body":{"message":"Pong"}}"#;
    let deserialized = deserialize_core_to_ui(json).expect("deserialize");
    assert!(matches!(deserialized.body, CoreToUi::Pong));
}

#[test]
fn deserialize_core_to_ui_query_reply() {
    let json = r#"{"version":1,"body":{"message":"QueryReply","payload":{"correlation":7,"reply":{"Ok":{"reply":"SessionState","payload":{"state":"Locked"}}}}}}"#;
    let deserialized = deserialize_core_to_ui(json).expect("deserialize");
    match deserialized.body {
        CoreToUi::QueryReply { correlation, reply } => {
            assert_eq!(correlation, 7);
            assert!(matches!(reply, protocol::QueryReply::Ok(_)));
        }
        _ => panic!("unexpected variant"),
    }
}

#[test]
fn current_version_round_trips_in_both_directions() {
    let ui = WireEnvelope::new(UiToCore::Ping);
    let deserialized = deserialize_ui_to_core(&serialize(&ui).expect("serialize")).expect("ui");
    assert_eq!(deserialized.version, WIRE_VERSION);
    assert!(matches!(deserialized.body, UiToCore::Ping));

    let core = WireEnvelope::new(CoreToUi::Pong);
    let deserialized = deserialize_core_to_ui(&serialize(&core).expect("serialize")).expect("core");
    assert_eq!(deserialized.version, WIRE_VERSION);
    assert!(matches!(deserialized.body, CoreToUi::Pong));
}

#[test]
fn rejects_unsupported_version_ui_to_core() {
    for version in [0, 99] {
        let json = serialize(&WireEnvelope { version, body: UiToCore::Ping }).expect("serialize");
        let error = deserialize_ui_to_core(&json).expect_err("unsupported version must fail");
        assert_eq!(
            error.to_string(),
            format!("unsupported wire version {version} (expected {WIRE_VERSION})")
        );
    }
}

#[test]
fn rejects_unsupported_version_core_to_ui() {
    for version in [0, 99] {
        let json = serialize(&WireEnvelope { version, body: CoreToUi::Pong }).expect("serialize");
        let error = deserialize_core_to_ui(&json).expect_err("unsupported version must fail");
        assert_eq!(
            error.to_string(),
            format!("unsupported wire version {version} (expected {WIRE_VERSION})")
        );
    }
}
