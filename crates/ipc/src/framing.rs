//! JSON wire framing for IPC messages.
//!
//! Provides serialization and deserialization for [`WireEnvelope`] payloads
//! exchanged between the UI and the daemon over WebSocket.

use serde::Serialize;

use protocol::{CoreToUi, UiToCore, WireEnvelope};

/// Serialize a [`WireEnvelope`] into a JSON string.
pub fn serialize<T: Serialize>(envelope: &WireEnvelope<T>) -> Result<String, serde_json::Error> {
    serde_json::to_string(envelope)
}

/// Deserialize a JSON string into a [`WireEnvelope<UiToCore>`].
pub fn deserialize_ui_to_core(json: &str) -> Result<WireEnvelope<UiToCore>, serde_json::Error> {
    serde_json::from_str(json)
}

/// Deserialize a JSON string into a [`WireEnvelope<CoreToUi>`].
pub fn deserialize_core_to_ui(json: &str) -> Result<WireEnvelope<CoreToUi>, serde_json::Error> {
    serde_json::from_str(json)
}

#[cfg(test)]
mod tests {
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
}
