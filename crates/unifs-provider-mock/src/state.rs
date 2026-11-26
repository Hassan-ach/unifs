//! In-memory state owned by one factory (spec §3, §5.2, §5.5).

use std::sync::Arc;

use unifs_provider_api::{Clock, DisplayIdentifier, QuotaState};

/// 9 bytes: version and account counter (spec §5.2).
pub(crate) fn credential_bytes(number: u64) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(9);
    bytes.push(1);
    bytes.extend_from_slice(&number.to_be_bytes());
    bytes
}

/// Parses a version-1 credential into its account counter (spec §5.6).
pub(crate) fn parse_credential(bytes: &[u8]) -> Option<u64> {
    let (version, counter) = bytes.split_first()?;
    if *version != 1 || counter.len() != 8 {
        return None;
    }
    let mut array = [0u8; 8];
    array.copy_from_slice(counter);
    Some(u64::from_be_bytes(array))
}

/// One successful authorize result (spec §3, §6.2).
#[allow(dead_code)] // `number` and `display_identifier` are read by later micro-features.
pub(crate) struct Account {
    pub(crate) number: u64,
    pub(crate) display_identifier: DisplayIdentifier,
    pub(crate) credentials: Vec<u8>,
}

impl Account {
    pub(crate) fn matches_credentials(&self, bytes: &[u8]) -> bool {
        self.credentials.as_slice() == bytes
    }
}

/// Factory-wide mutable state behind one lock (spec §6.1).
#[allow(dead_code)] // `clock` and `initial_quota` are read by later micro-features.
pub(crate) struct FactoryState {
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) alignment: u64,
    pub(crate) range_reads: bool,
    pub(crate) initial_quota: QuotaState,
    pub(crate) account_counter: u64,
    pub(crate) accounts: Vec<Account>,
}

impl FactoryState {
    pub(crate) fn account(&self, number: u64) -> Option<&Account> {
        self.accounts.iter().find(|account| account.number == number)
    }
}
