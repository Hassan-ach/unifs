//! Credential-rebind helpers shared by vault creation and rebuild.

mod common;
mod key_state;
mod pending;
mod session;
mod skipped;

#[cfg(test)]
pub(crate) use common::restore_target_credentials;
pub(crate) use common::{
    active_provider, empty_account_record, ordered_pending_ids, quota_fields, store_account_id,
};
pub(crate) use session::RebindSession;
#[cfg(test)]
pub(crate) use skipped::restore_skipped_secondary;
pub(crate) use skipped::{clear_bootstrap_metadata, PreparedRebind};
