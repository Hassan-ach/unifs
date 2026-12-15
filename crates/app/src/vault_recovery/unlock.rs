use crypto::{
    derive_recovery_lookup, open_recovery_copy, seal_envelope, seal_recovery_copy, EnvelopeKeys,
    RecoveryKey,
};
use protocol::{RecoveryKeySet, SecretString};
use types::{EnvelopeRevision, RequestId};
use vault::EnvelopeObjectName;

use crate::error::AppError;
use crate::objects::VaultStore;
use crate::state::CoreState;
use crate::vault_common::{argon2_limits, argon2_policy, store_for};

use super::copies::verify_recovery_keys_current;

pub(crate) async fn prepare_recovery_unlock(
    state: &mut CoreState,
    request_id: RequestId,
    recovery_text: &str,
    new_password: &[u8],
) -> Result<(VaultStore, EnvelopeKeys, EnvelopeRevision, RecoveryKeySet), AppError> {
    let recovery = RecoveryKey::parse(recovery_text).map_err(|_| AppError::RecoveryInvalidKey)?;
    let lookup = derive_recovery_lookup(&recovery)?;
    let candidates: Vec<types::AccountId> = if state.vault_id.is_some() {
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
    let current = sync::select_envelope(&envelopes).ok_or(AppError::VaultNotFound)?;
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
        db::JournalKind::RecoverySetReplacement,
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
        db::JournalKind::RecoverySetReplacement,
        "new_copies_uploaded",
        &lookup_texts,
        &previous_lookups,
    )?;
    let secrets = recovery_keys.each_ref().map(|key| SecretString::new(key.encode()));
    Ok((store, keys, revision, RecoveryKeySet::new(secrets)))
}
