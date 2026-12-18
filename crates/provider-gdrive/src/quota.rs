use provider_api::QuotaState;

#[must_use]
pub fn map_quota(storage_quota: Option<&serde_json::Value>) -> QuotaState {
    let Some(quota) = storage_quota.filter(|value| !value.is_null()) else {
        return QuotaState::Unknown { used_bytes: None };
    };
    if !quota.is_object() {
        return QuotaState::Unknown { used_bytes: None };
    }
    let used_bytes = quota.get("usage").and_then(parse_u64);
    match quota.get("limit") {
        Some(value) if !value.is_null() => match (parse_u64(value), used_bytes) {
            (Some(total_bytes), Some(used_bytes)) => QuotaState::Finite { total_bytes, used_bytes },
            (Some(_), None) => QuotaState::Unknown { used_bytes: None },
            (None, used_bytes) => QuotaState::Unknown { used_bytes },
        },
        _ => match used_bytes {
            Some(used_bytes) => QuotaState::Unlimited { used_bytes },
            None => QuotaState::Unknown { used_bytes: None },
        },
    }
}

fn parse_u64(value: &serde_json::Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_str().and_then(|text| text.parse::<u64>().ok()))
}
