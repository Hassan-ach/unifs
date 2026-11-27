use unifs_provider_api::QuotaState;

#[must_use]
pub fn map_quota(storage_quota: Option<&serde_json::Value>) -> QuotaState {
    let Some(quota) = storage_quota.filter(|value| !value.is_null()) else {
        return QuotaState::Unknown { used_bytes: None };
    };
    if !quota.is_object() {
        return QuotaState::Unknown { used_bytes: None };
    }
    let used_bytes = quota.get("usage").and_then(parse_u64).unwrap_or(0);
    match quota.get("limit") {
        Some(value) if !value.is_null() => match parse_u64(value) {
            Some(total_bytes) => QuotaState::Finite { total_bytes, used_bytes },
            None => QuotaState::Unknown { used_bytes: Some(used_bytes) },
        },
        _ => QuotaState::Unlimited { used_bytes },
    }
}

fn parse_u64(value: &serde_json::Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_str().and_then(|text| text.parse::<u64>().ok()))
}
