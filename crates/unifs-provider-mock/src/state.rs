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

/// One successful authorize result (spec §3, §6.2).
#[allow(dead_code)] // Fields are read by later micro-features (spec §11 items 3–7).
pub(crate) struct Account {
    pub(crate) number: u64,
    pub(crate) display_identifier: DisplayIdentifier,
    pub(crate) credentials: Vec<u8>,
}

/// Factory-wide mutable state behind one lock (spec §6.1).
#[allow(dead_code)] // Fields are read by later micro-features (spec §11 items 4–7).
pub(crate) struct FactoryState {
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) alignment: u64,
    pub(crate) range_reads: bool,
    pub(crate) initial_quota: QuotaState,
    pub(crate) account_counter: u64,
    pub(crate) accounts: Vec<Account>,
}
