//! Recovery-copy inspection and password/recovery-key command flows.

use std::collections::BTreeMap;

use unifs_crypto::{
    derive_recovery_lookup, open_envelope, open_recovery_copy, seal_envelope, seal_recovery_copy,
    ContainerHeader, EnvelopeKeys, KeyPurpose, PasswordChangeEvent, PasswordChangeJournal,
    RecoveryKey, RecoveryReplacementEvent, RecoveryReplacementJournal,
};
use unifs_protocol::{CommandResult, RecoveryKeySet, SecretString};
use unifs_types::{EnvelopeRevision, LookupId, RequestId, VaultId, VaultRevision};
use unifs_vault::{EnvelopeObjectName, VaultObjectName};

use crate::commit::{decode_limits, load_store, now, update_sync_state};
use crate::error::AppError;
use crate::objects::VaultStore;
use crate::state::CoreState;
use crate::vault_common::{argon2_limits, argon2_policy, emit_recovery, store_for};

fn recovery_name(name: &str) -> Option<LookupId> {
    match VaultObjectName::parse(name) {
        Ok(VaultObjectName::RecoveryCopy(lookup)) => Some(lookup),
        _ => None,
    }
}

pub(crate) async fn count_recovery(
    state: &mut CoreState,
    store: &VaultStore,
) -> Result<u8, AppError> {
    let current = state.db.recovery_lookups()?;
    let objects = store.list_recovery().await?;
    let mut lookups = BTreeMap::new();
    for object in objects {
        if let Ok(text) = std::str::from_utf8(&object.name) {
            if let Some(lookup) = recovery_name(text) {
                if current.is_empty() || current.iter().any(|entry| entry == &lookup.to_lower_hex())
                {
                    lookups.insert(lookup, ());
                }
            }
        }
    }
    let count = u8::try_from(lookups.len()).unwrap_or(u8::MAX);
    state.set_recovery_present(count);
    Ok(count)
}

pub(crate) async fn prune_stale_recovery(
    state: &CoreState,
    store: &VaultStore,
) -> Result<(), AppError> {
    let current = state.db.recovery_lookups()?;
    if current.is_empty() {
        return Ok(());
    }
    for object in store.list_recovery().await? {
        if let Ok(text) = std::str::from_utf8(&object.name) {
            if let Some(lookup) = recovery_name(text) {
                if !current.iter().any(|entry| entry == &lookup.to_lower_hex()) {
                    store.delete(&object).await?;
                }
            }
        }
    }
    Ok(())
}

pub(crate) async fn verify_recovery_keys_current(
    state: &mut CoreState,
    store: &VaultStore,
    keys: &EnvelopeKeys,
) -> Result<(), AppError> {
    for (name, object) in store.snapshots().await? {
        let bytes = store.download(&object).await?;
        let header = ContainerHeader::decode(&bytes)?;
        let vault_id = match state.vault_id {
            Some(vault_id) => vault_id,
            None => VaultId::from_uuid(uuid::Uuid::from_bytes(*header.binding_id().as_bytes())),
        };
        let key_version = header.key_version();
        let Ok(key) = keys.key_for_version(KeyPurpose::Vault, key_version) else {
            return Err(AppError::RecoveryCopyStale);
        };
        match unifs_vault::decode_snapshot(&name, key, vault_id, &bytes, &decode_limits(state)) {
            Ok(_) => return Ok(()),
            Err(_) => continue,
        }
    }
    Err(AppError::RecoveryCopyStale)
}

pub(crate) async fn change_password(
    state: &mut CoreState,
    request_id: RequestId,
    current: &[u8],
    new: &[u8],
) -> Result<CommandResult, AppError> {
    state.session_state()?;
    let store = load_store(state).await?;
    let envelopes = store.envelopes().await?;
    let selected = unifs_sync::select_envelope(&envelopes).ok_or(AppError::VaultNotFound)?;
    let bytes = store.download(&selected.object).await?;
    match open_envelope(current, &bytes, &argon2_limits(state)) {
        Ok(_) => {}
        Err(unifs_crypto::Error::Aead) => return Err(AppError::InvalidPassword),
        Err(error) => return Err(AppError::Crypto(error)),
    }
    state.persist_key_journal(request_id, unifs_db::JournalKind::PasswordChange, "started", &[])?;
    let (mut journal, _effect) = PasswordChangeJournal::start();
    for _ in 0..3 {
        let envelopes = store.envelopes().await?;
        let selected = unifs_sync::select_envelope(&envelopes).ok_or(AppError::VaultNotFound)?;
        let bytes = store.download(&selected.object).await?;
        let opened = match open_envelope(current, &bytes, &argon2_limits(state)) {
            Ok(opened) => opened,
            Err(unifs_crypto::Error::Aead) => return Err(AppError::InvalidPassword),
            Err(error) => return Err(AppError::Crypto(error)),
        };
        let revision = EnvelopeRevision(opened.revision().0.saturating_add(1));
        let keys = opened.into_keys();
        let envelope = seal_envelope(
            new,
            revision,
            &keys,
            &argon2_policy(state),
            &argon2_limits(state),
            &mut state.rng,
        )?;
        match store
            .publish_envelope(&EnvelopeObjectName::new(revision).to_string(), &envelope)
            .await
        {
            Ok(_) => {
                journal.apply(PasswordChangeEvent::EnvelopeUploaded)?;
                state.persist_key_journal(
                    request_id,
                    unifs_db::JournalKind::PasswordChange,
                    "new_envelope_uploaded",
                    &[],
                )?;
                journal.apply(PasswordChangeEvent::Finish)?;
                store.delete_envelopes_except(revision).await?;
                if let Some(session) = state.session.as_mut() {
                    session.envelope_revision = revision;
                }
                state.save_keys(&keys)?;
                update_sync_state(
                    state,
                    state
                        .session
                        .as_ref()
                        .map(|session| session.state.revision())
                        .unwrap_or(VaultRevision(0)),
                    now(state)?,
                )?;
                state.finish_key_journal(
                    request_id,
                    unifs_db::JournalKind::PasswordChange,
                    "done",
                    &[],
                )?;
                return Ok(CommandResult::PasswordChanged { envelope_revision: revision });
            }
            Err(AppError::EnvelopeConflict) => {
                journal.apply(PasswordChangeEvent::EnvelopeRevisionConflict)?;
            }
            Err(error) => return Err(error),
        }
    }
    Err(AppError::EnvelopeConflict)
}

pub(crate) async fn regenerate_recovery(
    state: &mut CoreState,
    request_id: RequestId,
    password: &[u8],
) -> Result<CommandResult, AppError> {
    state.session_state()?;
    if state.pending_key_journal(unifs_db::JournalKind::RecoverySetReplacement)?.is_some() {
        return Err(AppError::OperationInProgress);
    }
    let store = load_store(state).await?;
    let previous_lookups = state.db.recovery_lookups()?;
    let envelopes = store.envelopes().await?;
    let selected = unifs_sync::select_envelope(&envelopes).ok_or(AppError::VaultNotFound)?;
    let bytes = store.download(&selected.object).await?;
    let opened = match open_envelope(password, &bytes, &argon2_limits(state)) {
        Ok(opened) => opened,
        Err(unifs_crypto::Error::Aead) => return Err(AppError::InvalidPassword),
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
        unifs_db::JournalKind::RecoverySetReplacement,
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
        unifs_db::JournalKind::RecoverySetReplacement,
        "new_copies_uploaded",
        &lookup_texts,
        &previous_lookups,
    )?;
    state.save_keys(&keys)?;
    let _ = crate::backup::mirror(state).await;
    let secrets = recovery_keys.each_ref().map(|key| SecretString::new(key.encode()));
    Ok(CommandResult::RecoveryKeysRegenerated { keys: RecoveryKeySet::new(secrets) })
}

pub(crate) async fn confirm_recovery_keys(
    state: &mut CoreState,
    _request_id: RequestId,
) -> Result<CommandResult, AppError> {
    state.session_state()?;
    let Some((journal_request, journal_state, new_lookups, previous_lookups)) =
        state.pending_key_journal_full(unifs_db::JournalKind::RecoverySetReplacement)?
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
    for lookup in &previous_lookups {
        if let Some(object) = store.find_recovery(lookup).await? {
            store.delete(&object).await?;
        }
    }
    state.db.set_recovery_lookups(&new_lookups)?;
    state.persist_key_journal(
        journal_request,
        unifs_db::JournalKind::RecoverySetReplacement,
        "user_confirmed",
        &new_lookups,
    )?;
    state.persist_key_journal(
        journal_request,
        unifs_db::JournalKind::RecoverySetReplacement,
        "old_copies_deleted",
        &new_lookups,
    )?;
    state.finish_key_journal(
        journal_request,
        unifs_db::JournalKind::RecoverySetReplacement,
        "done",
        &new_lookups,
    )?;
    let count = count_recovery(state, &store).await?;
    emit_recovery(state, count);
    Ok(CommandResult::RecoveryKeysConfirmed)
}

pub(crate) async fn prepare_recovery_unlock(
    state: &mut CoreState,
    request_id: RequestId,
    recovery_text: &str,
    new_password: &[u8],
) -> Result<(VaultStore, EnvelopeKeys, EnvelopeRevision, RecoveryKeySet), AppError> {
    let recovery = RecoveryKey::parse(recovery_text).map_err(|_| AppError::RecoveryInvalidKey)?;
    let lookup = derive_recovery_lookup(&recovery)?;
    let candidates: Vec<unifs_types::AccountId> = if state.vault_id.is_some() {
        vec![state.master_account_id()?]
    } else {
        let mut ids: Vec<_> = state.pending.keys().copied().collect();
        ids.extend(state.accounts.keys().copied());
        ids.sort();
        ids.dedup();
        ids
    };
    let mut store = None;
    let mut objects = Vec::new();
    for account_id in candidates {
        let candidate = store_for(state, account_id).await?;
        let matches = candidate.find_recovery_all(&lookup.to_lower_hex()).await?;
        if !matches.is_empty() {
            store = Some(candidate);
            objects = matches;
            break;
        }
    }
    let store = store.ok_or(AppError::RecoveryCopyMissing)?;
    let previous_lookups = state.db.recovery_lookups()?;
    let mut keys = None;
    for object in &objects {
        let bytes = store.download(object).await?;
        if let Ok(opened) = open_recovery_copy(&bytes, &recovery) {
            keys = Some(opened);
            break;
        }
    }
    let keys = keys.ok_or(AppError::RecoveryInvalidKey)?;
    verify_recovery_keys_current(state, &store, &keys).await?;
    let envelopes = store.envelopes().await?;
    let current = unifs_sync::select_envelope(&envelopes).ok_or(AppError::VaultNotFound)?;
    let revision = EnvelopeRevision(current.name.revision().0.saturating_add(1));
    let envelope = seal_envelope(
        new_password,
        revision,
        &keys,
        &argon2_policy(state),
        &argon2_limits(state),
        &mut state.rng,
    )?;
    store.publish_envelope(&EnvelopeObjectName::new(revision).to_string(), &envelope).await?;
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
        unifs_db::JournalKind::RecoverySetReplacement,
        "generated",
        &lookup_texts,
        &previous_lookups,
    )?;
    for (recovery_key, lookup) in recovery_keys.iter().zip(&lookups) {
        let copy = seal_recovery_copy(&keys, recovery_key, &mut state.rng)?;
        store.upload_recovery_object(&lookup.to_lower_hex(), &copy).await?;
    }
    state.persist_key_journal_with_previous(
        request_id,
        unifs_db::JournalKind::RecoverySetReplacement,
        "new_copies_uploaded",
        &lookup_texts,
        &previous_lookups,
    )?;
    let secrets = recovery_keys.each_ref().map(|key| SecretString::new(key.encode()));
    Ok((store, keys, revision, RecoveryKeySet::new(secrets)))
}
