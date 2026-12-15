use serde::Serialize;

use protocol::{CoreToUi, UiToCore, WireEnvelope};

pub fn serialize<T: Serialize>(envelope: &WireEnvelope<T>) -> Result<String, serde_json::Error> {
    serde_json::to_string(envelope)
}

pub fn deserialize_ui_to_core(json: &str) -> Result<WireEnvelope<UiToCore>, serde_json::Error> {
    serde_json::from_str(json)
}

pub fn deserialize_core_to_ui(json: &str) -> Result<WireEnvelope<CoreToUi>, serde_json::Error> {
    serde_json::from_str(json)
}

#[cfg(test)]
mod tests;
