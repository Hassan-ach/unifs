use std::sync::Arc;

use credstore::{CredentialSlot, SecretBytes};
use protocol::{AccountStatusChanged, AccountSummary, GlobalEvent};
use provider_api::{
    AuthHost, CancelFlag, ConnectedAccount, Credentials, QuotaState, StorageProvider,
};
use support::Clock;
use types::{normalize_nfc, AccountId, AccountRecord};

use crate::error::AppError;
use crate::ports::Browser;
use crate::state::{CoreState, LocationIds};

mod connect;
mod removal;

pub(crate) use connect::connect;
pub(crate) use removal::{disconnect, finish_removal, remove};

pub(crate) struct ConnectHost {
    browser: Arc<dyn Browser>,
    cancel: CancelFlag,
    clock: Arc<dyn Clock>,
}

impl ConnectHost {
    pub(crate) fn new(
        browser: Arc<dyn Browser>,
        cancel: CancelFlag,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self { browser, cancel, clock }
    }
}

impl AuthHost for ConnectHost {
    fn open_url(&self, url: &[u8]) -> Result<(), provider_api::Error> {
        let text =
            std::str::from_utf8(url).map_err(|_| provider_api::Error::authorize_url_invalid())?;
        self.browser.open(text).map_err(|_| provider_api::Error::authorize_browser_failed())
    }

    fn cancel_flag(&self) -> &CancelFlag {
        &self.cancel
    }

    fn clock(&self) -> &dyn Clock {
        self.clock.as_ref()
    }
}

fn same_display_identifier(left: &str, right: &str) -> bool {
    let left = normalize_nfc(&normalize_nfc(left).to_lowercase());
    let right = normalize_nfc(&normalize_nfc(right).to_lowercase());
    left == right
}

fn bootstrap_credential_slot(
    state: &CoreState,
    account_id: AccountId,
) -> Result<Option<CredentialSlot>, AppError> {
    let Some(bootstrap) = state.db.bootstrap_vault_id()? else {
        return Ok(None);
    };
    Ok(Some(CredentialSlot::oauth_account(bootstrap, account_id)))
}

fn restore_credential(state: &CoreState, slot: &CredentialSlot, previous: Option<SecretBytes>) {
    let restored = match previous {
        Some(secret) => state.credstore.store(slot, &secret),
        None => state.credstore.delete(slot),
    };
    if let Err(error) = restored {
        tracing::warn!(
            slot = ?slot,
            code = error.code(),
            "a removed account credential could not be restored"
        );
    }
}

fn best_effort_delete_credential(state: &CoreState, slot: &CredentialSlot) {
    if let Err(error) = state.credstore.delete(slot) {
        tracing::warn!(
            slot = ?slot,
            code = error.code(),
            "a removed account credential could not be cleaned up"
        );
    }
}

fn quota_fields(quota: QuotaState) -> (Option<u64>, Option<u64>) {
    match quota {
        QuotaState::Finite { total_bytes, used_bytes } => (Some(total_bytes), Some(used_bytes)),
        QuotaState::Unlimited { used_bytes } => (None, Some(used_bytes)),
        QuotaState::Unknown { used_bytes } => (None, used_bytes),
    }
}

pub(crate) fn account_summary(record: &AccountRecord) -> AccountSummary {
    AccountSummary {
        account_id: record.account_id,
        provider: record.provider,
        display_identifier: record.display_identifier.clone(),
        status: record.status,
        role: record.role,
        total_capacity_bytes: record.total_capacity_bytes,
        used_capacity_bytes: record.used_capacity_bytes,
    }
}

fn emit_status(state: &CoreState, record: &AccountRecord) {
    let _ = state.global.try_broadcast(GlobalEvent::AccountStatusChanged(AccountStatusChanged {
        account_id: record.account_id,
        status: record.status,
        role: record.role,
    }));
}

fn connected(account: ConnectedAccount) -> (String, Credentials, Arc<dyn StorageProvider>) {
    let display = account.display_identifier.as_str().to_owned();
    let credentials = account.credentials;
    let provider: Arc<dyn StorageProvider> = Arc::from(account.provider);
    (display, credentials, provider)
}

fn rollback_new_credential(state: &CoreState, slot: &CredentialSlot) {
    if let Err(error) = state.credstore.delete(slot) {
        tracing::warn!(
            slot = ?slot,
            code = %error.code(),
            kind = ?error.kind(),
            "could not remove an OAuth credential left by a failed connect"
        );
    }
}

fn rollback_reconnect_credential(
    state: &CoreState,
    slot: &CredentialSlot,
    previous: Option<credstore::SecretBytes>,
) {
    let restored = match previous {
        Some(secret) => state.credstore.store(slot, &secret),
        None => state.credstore.delete(slot),
    };
    if let Err(error) = restored {
        tracing::warn!(
            slot = ?slot,
            code = %error.code(),
            kind = ?error.kind(),
            "could not restore the OAuth credential after a failed reconnect"
        );
    }
}

type RuntimeSnapshot = (Option<Arc<dyn StorageProvider>>, LocationIds, Option<AccountRecord>);

fn snapshot_runtime(state: &CoreState, account_id: AccountId) -> Option<RuntimeSnapshot> {
    state.accounts.get(&account_id).map(|runtime| {
        (runtime.provider.clone(), runtime.locations.clone(), Some(runtime.record.clone()))
    })
}

fn rollback_reconnect_runtime(
    state: &mut CoreState,
    account_id: AccountId,
    previous: Option<RuntimeSnapshot>,
) {
    if let Some(runtime) = state.accounts.get_mut(&account_id) {
        let (provider, locations, record) =
            previous.unwrap_or((None, LocationIds::default(), None));
        runtime.provider = provider;
        runtime.locations = locations;
        if let Some(record) = record {
            runtime.record = record;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::same_display_identifier;

    #[test]
    fn display_identifiers_compare_by_nfc_and_unicode_case() {
        assert!(same_display_identifier("Cafe\u{301}@Example.com", "Café@example.com"));
        assert!(same_display_identifier("Ä@example.com", "ä@example.com"));
        assert!(!same_display_identifier("a@example.com", "b@example.com"));
    }
}
