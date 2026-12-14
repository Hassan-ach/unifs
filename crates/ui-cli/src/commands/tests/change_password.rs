use std::time::Duration;

use protocol::{CommandResult, RequestEvent};

use crate::backend;

use super::harness::{
    build_daemon_core, connect_and_unlock, next_test_dir, wait_for_command_terminal,
};

#[test]
fn change_password() {
    let data_dir = next_test_dir();
    let core = build_daemon_core(data_dir.clone());
    connect_and_unlock(&core, "test-password-123");

    let handle = backend::submit_change_password(
        &core.core,
        "test-password-123".to_owned(),
        "new-test-password-456".to_owned(),
    )
    .expect("change password submit");
    let event =
        wait_for_command_terminal(&handle, Duration::from_secs(10)).expect("change password event");
    assert!(
        matches!(event, RequestEvent::Completed(CommandResult::PasswordChanged { .. })),
        "change password failed: {event:?}"
    );
}
