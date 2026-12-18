use std::time::Duration;

use protocol::{CommandResult, RequestEvent, UnlockMethod};

use crate::backend;

use super::harness::{
    build_daemon_core, connect_and_unlock, next_test_dir, wait_for_command_terminal,
};

#[test]
fn recovery_key_commands_round_trip() {
    let data_dir = next_test_dir();
    let core = build_daemon_core(data_dir);
    connect_and_unlock(&core, "test-password-123");

    let handle =
        backend::submit_regenerate_recovery_keys(&core.core, "test-password-123".to_owned())
            .expect("regenerate submit");
    let event =
        wait_for_command_terminal(&handle, Duration::from_secs(120)).expect("regenerate event");
    let keys = match event {
        RequestEvent::Completed(CommandResult::RecoveryKeysRegenerated { keys }) => keys,
        other => panic!("regenerate failed: {other:?}"),
    };

    let handle = backend::submit_confirm_recovery_keys(&core.core).expect("confirm submit");
    let event = wait_for_command_terminal(&handle, Duration::from_secs(60)).expect("confirm event");
    assert!(
        matches!(event, RequestEvent::Completed(CommandResult::RecoveryKeysConfirmed)),
        "confirm failed: {event:?}"
    );

    let handle = backend::submit_acknowledge_recovery_keys(&core.core).expect("acknowledge submit");
    let event =
        wait_for_command_terminal(&handle, Duration::from_secs(60)).expect("acknowledge event");
    assert!(
        matches!(event, RequestEvent::Completed(CommandResult::RecoveryKeysAcknowledged)),
        "acknowledge failed: {event:?}"
    );

    let recovery_key = keys.keys()[0].expose_secret().to_owned();
    let handle = backend::submit_unlock_with_recovery_key(
        &core.core,
        recovery_key,
        "recovered-password".to_owned(),
    )
    .expect("recovery unlock submit");
    let event = wait_for_command_terminal(&handle, Duration::from_secs(120))
        .expect("recovery unlock event");
    assert!(
        matches!(
            event,
            RequestEvent::Completed(CommandResult::VaultUnlocked {
                method: UnlockMethod::RecoveryKey,
                ..
            })
        ),
        "recovery unlock failed: {event:?}"
    );

    let handle = backend::submit_rotate_vault_key(&core.core, "recovered-password".to_owned())
        .expect("rotate submit");
    let event = wait_for_command_terminal(&handle, Duration::from_secs(180)).expect("rotate event");
    assert!(
        matches!(event, RequestEvent::Completed(CommandResult::VaultKeyRotated { .. })),
        "rotate failed: {event:?}"
    );
}
