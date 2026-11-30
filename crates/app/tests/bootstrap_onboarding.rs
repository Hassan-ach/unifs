#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
#![allow(dead_code, unused_imports)]

mod common;

include!("support/bootstrap_imports.rs");
include!("support/bootstrap_factories.rs");
include!("support/bootstrap_credstores.rs");
include!("support/bootstrap_providers.rs");
include!("support/bootstrap_harness.rs");

#[path = "bootstrap_onboarding/creation_atomicity.rs"]
mod creation_atomicity;
#[path = "bootstrap_onboarding/credential_rotation.rs"]
mod credential_rotation;
#[path = "bootstrap_onboarding/fault_repair.rs"]
mod fault_repair;
