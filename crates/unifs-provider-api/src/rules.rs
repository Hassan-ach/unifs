//! Pure provider rules shared by implementations (specs/unifs-provider-api.md §6).

use crate::values::QuotaState;

/// Maps quota state to the optional account-record fields (spec §6.8).
#[must_use = "vault quota fields are derived from QuotaState"]
pub fn quota_vault_fields(quota: &QuotaState) -> (Option<u64>, Option<u64>) {
    match quota {
        QuotaState::Finite { total_bytes, used_bytes } => (Some(*total_bytes), Some(*used_bytes)),
        QuotaState::Unlimited { used_bytes } => (None, Some(*used_bytes)),
        QuotaState::Unknown { used_bytes } => (None, *used_bytes),
    }
}
