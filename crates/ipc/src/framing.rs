use serde::{de::DeserializeOwned, Serialize};

use protocol::{CoreToUi, UiToCore, WireEnvelope, WIRE_VERSION};

pub fn serialize<T: Serialize>(envelope: &WireEnvelope<T>) -> Result<String, serde_json::Error> {
    serde_json::to_string(envelope)
}

fn deserialize<T: DeserializeOwned>(json: &str) -> Result<WireEnvelope<T>, serde_json::Error> {
    let envelope: WireEnvelope<T> = serde_json::from_str(json)?;
    if envelope.version != WIRE_VERSION {
        return Err(serde::de::Error::custom(format!(
            "unsupported wire version {} (expected {WIRE_VERSION})",
            envelope.version
        )));
    }
    Ok(envelope)
}

pub fn deserialize_ui_to_core(json: &str) -> Result<WireEnvelope<UiToCore>, serde_json::Error> {
    deserialize(json)
}

pub fn deserialize_core_to_ui(json: &str) -> Result<WireEnvelope<CoreToUi>, serde_json::Error> {
    deserialize(json)
}

#[cfg(test)]
mod tests;
