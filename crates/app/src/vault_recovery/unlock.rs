use crypto::{
    derive_recovery_lookup, open_recovery_copy, seal_envelope, seal_recovery_copy, EnvelopeKeys,
    RecoveryKey,
};
use protocol::{RecoveryKeySet, SecretString};
use types::{EnvelopeRevision, LookupId, RequestId, VaultId};
use vault::EnvelopeObjectName;

use crate::commit::decode_limits;
use crate::error::AppError;
use crate::objects::VaultStore;
use crate::ports::AppRng;
use crate::state::CoreState;
use crate::vault_common::{argon2_limits, argon2_policy, store_for};

use super::copies::verify_recovery_keys_current;

pub(crate) struct RecoverySearch {
    recovery: RecoveryKey,
    lookup: LookupId,
    stores: Vec<VaultStore>,
    previous_lookups: Vec<String>,
    limits: crypto::Argon2Limits,
    policy: crypto::Argon2Policy,
    rng: AppRng,
    vault_id: Option<VaultId>,
    decode_limits: vault::DecodeLimits,
}

pub(crate) struct RecoveryPublished {
    store: VaultStore,
    keys: EnvelopeKeys,
    revision: EnvelopeRevision,
    object_id: Vec<u8>,
    set: RecoveryKeySet,
    lookup_texts: Vec<String>,
    previous_lookups: Vec<String>,
    copies: Vec<Vec<u8>>,
}

pub(crate) async fn prepare_recovery_unlock(
    state: &mut CoreState,
    recovery_text: &str,
) -> Result<RecoverySearch, AppError> {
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
    let mut stores = Vec::with_capacity(candidates.len());
    for account_id in candidates {
        stores.push(store_for(state, account_id).await?);
    }
    Ok(RecoverySearch {
        recovery,
        lookup,
        stores,
        previous_lookups: state.db.recovery_lookups()?,
        limits: argon2_limits(state),
        policy: argon2_policy(state),
        rng: state.rng.clone(),
        vault_id: state.vault_id,
        decode_limits: decode_limits(state),
    })
}

pub(crate) async fn publish_recovery_unlock(
    search: RecoverySearch,
    new_password: &[u8],
) -> Result<RecoveryPublished, AppError> {
    let RecoverySearch {
        recovery,
        lookup,
        stores,
        previous_lookups,
        limits,
        policy,
        rng,
        vault_id,
        decode_limits,
    } = search;
    let mut found = None;
    for store in &stores {
        let matches = store.find_recovery_all(&lookup.to_lower_hex()).await?;
        if !matches.is_empty() {
            found = Some((store.clone(), matches));
            break;
        }
    }
    let (store, objects) = found.ok_or(AppError::RecoveryCopyMissing)?;
    let mut keys = None;
    for object in &objects {
        let bytes = store.download(object).await?;
        if let Ok(opened) = open_recovery_copy(&bytes, &recovery) {
            keys = Some(opened);
            break;
        }
    }
    let keys = keys.ok_or(AppError::RecoveryInvalidKey)?;
    verify_recovery_keys_current(vault_id, &decode_limits, &store, &keys).await?;
    let envelopes = store.envelopes().await?;
    let current = sync::select_envelope(&envelopes).ok_or(AppError::VaultNotFound)?;
    let revision = EnvelopeRevision(current.name.revision().0.saturating_add(1));
    let mut rng = rng;
    let envelope = seal_envelope(new_password, revision, &keys, &policy, &limits, &mut rng)?;
    let object_id =
        store.publish_envelope(&EnvelopeObjectName::new(revision).to_string(), &envelope).await?;
    let recovery_keys = [
        RecoveryKey::generate(&mut rng)?,
        RecoveryKey::generate(&mut rng)?,
        RecoveryKey::generate(&mut rng)?,
        RecoveryKey::generate(&mut rng)?,
        RecoveryKey::generate(&mut rng)?,
    ];
    let lookups = recovery_keys
        .each_ref()
        .map(derive_recovery_lookup)
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?;
    let lookup_texts: Vec<String> = lookups.iter().map(|lookup| lookup.to_lower_hex()).collect();
    let copies = recovery_keys
        .iter()
        .map(|recovery_key| seal_recovery_copy(&keys, recovery_key, &mut rng))
        .collect::<Result<Vec<_>, _>>()?;
    let secrets = recovery_keys.each_ref().map(|key| SecretString::new(key.encode()));
    Ok(RecoveryPublished {
        store,
        keys,
        revision,
        object_id,
        set: RecoveryKeySet::new(secrets),
        lookup_texts,
        previous_lookups,
        copies,
    })
}

pub(crate) async fn start_recovery_unlock(
    state: &mut CoreState,
    request_id: RequestId,
    published: RecoveryPublished,
) -> Result<(VaultStore, EnvelopeKeys, EnvelopeRevision, RecoveryKeySet), AppError> {
    let RecoveryPublished {
        store,
        keys,
        revision,
        object_id,
        set,
        lookup_texts,
        previous_lookups,
        copies,
    } = published;
    if let Some(session) = state.session.as_ref() {
        if session.envelope_revision >= revision {
            store.discard_uploaded(&object_id).await;
            return Err(AppError::EnvelopeConflict);
        }
    }
    state.persist_key_journal_with_previous(
        request_id,
        db::JournalKind::RecoverySetReplacement,
        "generated",
        &lookup_texts,
        &previous_lookups,
    )?;
    for (lookup, copy) in lookup_texts.iter().zip(&copies) {
        store.upload_recovery_object(lookup, copy).await?;
    }
    state.persist_key_journal_with_previous(
        request_id,
        db::JournalKind::RecoverySetReplacement,
        "new_copies_uploaded",
        &lookup_texts,
        &previous_lookups,
    )?;
    Ok((store, keys, revision, set))
}
