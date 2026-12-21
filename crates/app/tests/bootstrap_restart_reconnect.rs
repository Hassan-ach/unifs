#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
#![allow(dead_code, unused_imports)]

mod common;

include!("support/bootstrap_imports.rs");
include!("support/bootstrap_factories.rs");
include!("support/bootstrap_credstores.rs");
include!("support/bootstrap_providers.rs");
include!("support/bootstrap_harness.rs");

#[path = "bootstrap_restart_reconnect/account_id_reconciliation.rs"]
mod account_id_reconciliation;
#[path = "bootstrap_restart_reconnect/locked_vault_repair.rs"]
mod locked_vault_repair;
#[path = "bootstrap_restart_reconnect/restart_restore.rs"]
mod restart_restore;
