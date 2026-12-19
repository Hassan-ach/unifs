use crypto::{
    derive_recovery_lookup, open_envelope, seal_recovery_copy, RecoveryKey,
    RecoveryReplacementEvent, RecoveryReplacementJournal,
};
use protocol::{CommandResult, RecoveryKeySet, SecretString};
use types::RequestId;

use crate::commit::load_store;
use crate::error::AppError;
use crate::state::CoreState;
use crate::vault_common::{argon2_limits, emit_recovery};

use super::copies::{count_recovery, prune_stale_recovery, PrunePolicy};

pub(crate) async fn regenerate_recovery(
    state: &mut CoreState,
    request_id: RequestId,
    password: &[u8],
) -> Result<CommandResult, AppError> {
    state.session_state()?;
    if state.pending_key_journal(db::JournalKind::RecoverySetReplacement)?.is_some() {
        return Err(AppError::OperationInProgress);
    }
    let store = load_store(state).await?;
    let previous_lookups = state.db.recovery_lookups()?;
    let envelopes = store.envelopes().await?;
    let selected = sync::select_envelope(&envelopes).ok_or(AppError::VaultNotFound)?;
    let bytes = store.download(&selected.object).await?;
    let opened = match open_envelope(password, &bytes, &argon2_limits(state)) {
        Ok(opened) => opened,
        Err(crypto::Error::Aead) => return Err(AppError::InvalidPassword),
        Err(error) => return Err(AppError::Crypto(error)),
    };
    let keys = opened.into_keys();
    let recovery_keys = [
        RecoveryKey::generate(&mut state.rng)?,
        RecoveryKey::generate(&mut state.rng)?,
        RecoveryKey::generate(&mut state.rng)?,
        RecoveryKey::generate(&mut state.rng)?,
        RecoveryKey::generate(&mut state.rng)?,
    ];
    let lookups = recovery_keys
        .each_ref()
        .map(derive_recovery_lookup)
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?;
    let lookup_texts: Vec<String> = lookups.iter().map(|lookup| lookup.to_lower_hex()).collect();
    state.persist_key_journal_with_previous(
        request_id,
        db::JournalKind::RecoverySetReplacement,
        "generated",
        &lookup_texts,
        &previous_lookups,
    )?;
    let (mut journal, _effect) = RecoveryReplacementJournal::start(lookups.clone())?;
    for (recovery, lookup) in recovery_keys.iter().zip(&lookups) {
        let copy = seal_recovery_copy(&keys, recovery, &mut state.rng)?;
        store.upload_recovery_object(&lookup.to_lower_hex(), &copy).await?;
    }
    journal.apply(RecoveryReplacementEvent::NewCopiesUploaded)?;
    state.persist_key_journal_with_previous(
        request_id,
        db::JournalKind::RecoverySetReplacement,
        "new_copies_uploaded",
        &lookup_texts,
        &previous_lookups,
    )?;
    state.save_keys(&keys)?;
    state.backup_due = true;
    let secrets = recovery_keys.each_ref().map(|key| SecretString::new(key.encode()));
    Ok(CommandResult::RecoveryKeysRegenerated { keys: RecoveryKeySet::new(secrets) })
}

pub(crate) async fn confirm_recovery_keys(
    state: &mut CoreState,
    _request_id: RequestId,
) -> Result<CommandResult, AppError> {
    state.session_state()?;
    let Some((journal_request, journal_state, new_lookups, _)) =
        state.pending_key_journal_full(db::JournalKind::RecoverySetReplacement)?
    else {
        return Err(AppError::OperationNotFound);
    };
    if journal_state != "new_copies_uploaded" {
        return Err(AppError::OperationNotFound);
    }
    let store = load_store(state).await?;
    for lookup in &new_lookups {
        if store.find_recovery(lookup).await?.is_none() {
            return Err(AppError::RecoveryCopyMissing);
        }
    }
    let backup = crate::backup::store(state).await;
    let mut stores = vec![(&store, PrunePolicy::Required)];
    if let Some(backup) = &backup {
        stores.push((backup, PrunePolicy::BestEffort));
    }
    prune_stale_recovery(&new_lookups, &stores).await?;
    state.db.set_recovery_lookups(&new_lookups)?;
    state.persist_key_journal(
        journal_request,
        db::JournalKind::RecoverySetReplacement,
        "user_confirmed",
        &new_lookups,
    )?;
    state.persist_key_journal(
        journal_request,
        db::JournalKind::RecoverySetReplacement,
        "old_copies_deleted",
        &new_lookups,
    )?;
    state.finish_key_journal(
        journal_request,
        db::JournalKind::RecoverySetReplacement,
        "done",
        &new_lookups,
    )?;
    let count = count_recovery(state, &store).await?;
    if let Some(vault_id) = state.context_vault_id() {
        state.db.set_recovery_acknowledged(vault_id, true)?;
    }
    emit_recovery(state, count);
    Ok(CommandResult::RecoveryKeysConfirmed)
}
