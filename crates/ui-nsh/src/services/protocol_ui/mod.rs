#![cfg_attr(test, allow(clippy::expect_used))]

mod errors;
mod ipc;
mod labels;

pub use errors::{error_kind_hint, structured_error, user_facing_error, StructuredError};
pub use ipc::{await_terminal_command, fetch_session_report, run_query};
pub use labels::{
    global_event_summary, operation_kind_label, operation_state_label, sync_state_label,
};

use types::NodeId;
use uuid::Uuid;

pub fn vault_root_id() -> NodeId {
    NodeId::from_uuid(Uuid::nil())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_id_is_nil_uuid() {
        assert_eq!(vault_root_id(), NodeId::from_uuid(Uuid::nil()));
    }
}
