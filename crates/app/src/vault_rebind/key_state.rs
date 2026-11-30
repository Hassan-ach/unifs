//! Credential-rebind helpers shared by vault creation and rebuild.
use credstore::{CredentialSlot, SecretBytes};
use types::VaultId;

use crate::state::CoreState;
fn clone_key_blob(blob: &crypto::SecretBytes) -> crypto::SecretBytes {
    crypto::SecretBytes::from_vec(blob.expose().to_vec())
}

pub(crate) struct PreviousKeyState {
    vault_id: Option<VaultId>,
    slot: CredentialSlot,
    blob: Option<crypto::SecretBytes>,
    blob_for_store: Option<SecretBytes>,
    available: bool,
}

pub(crate) fn capture_key_state(state: &CoreState) -> PreviousKeyState {
    PreviousKeyState {
        vault_id: state.vault_id,
        slot: state.key_slot(),
        blob: state.key_blob.as_ref().map(clone_key_blob),
        blob_for_store: state
            .key_blob
            .as_ref()
            .map(|blob| SecretBytes::new(blob.expose().to_vec())),
        available: state.credstore_available,
    }
}

pub(crate) fn restore_key_state(
    state: &mut CoreState,
    previous: PreviousKeyState,
    attempted_vault_id: VaultId,
) {
    state.vault_id = previous.vault_id;
    if !state.settings.password_at_launch {
        let attempted_slot = CredentialSlot::vault_keys(attempted_vault_id);
        if let Err(error) = state.credstore.delete(&attempted_slot) {
            tracing::warn!(
                slot = ?attempted_slot,
                code = error.code(),
                "a key blob from a failed vault initialization could not be removed"
            );
        }
        if let Some(blob) = previous.blob_for_store {
            if let Err(error) = state.credstore.store(&previous.slot, &blob) {
                tracing::warn!(
                    slot = ?previous.slot,
                    code = error.code(),
                    "the previous key blob could not be restored"
                );
            }
        }
    }
    state.key_blob = previous.blob;
    state.credstore_available = previous.available;
}
