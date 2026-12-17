use crypto::{open_envelope, seal_envelope, Argon2Limits, Argon2Policy, EnvelopeKeys};
use protocol::CommandResult;
use types::{EnvelopeRevision, RequestId, VaultRevision};
use vault::EnvelopeObjectName;

use crate::commit::{load_store, now, update_sync_state};
use crate::error::AppError;
use crate::objects::VaultStore;
use crate::ports::AppRng;
use crate::state::{CoreState, KeyJournal};
use crate::vault_common::{argon2_limits, argon2_policy};

pub(crate) struct PasswordChangeStart {
    request_id: RequestId,
    store: VaultStore,
    current: Vec<u8>,
    new: Vec<u8>,
    envelope_revision: EnvelopeRevision,
    key_version: u32,
    limits: Argon2Limits,
    policy: Argon2Policy,
    rng: AppRng,
    journal: KeyJournal,
}

pub(crate) struct PasswordChangePublished {
    revision: EnvelopeRevision,
    keys: EnvelopeKeys,
    object_id: Vec<u8>,
}

fn session_generation(state: &CoreState) -> Result<(EnvelopeRevision, u32), AppError> {
    let session = state.session.as_ref().ok_or(AppError::VaultLocked)?;
    let key_version =
        state.load_keys()?.vault_keys().iter().map(|key| key.version().0).max().unwrap_or(0);
    Ok((session.envelope_revision, key_version))
}

pub(crate) async fn change_password_start(
    state: &mut CoreState,
    request_id: RequestId,
    current: &[u8],
    new: &[u8],
) -> Result<PasswordChangeStart, AppError> {
    state.session_state()?;
    let store = load_store(state).await?;
    let (envelope_revision, key_version) = session_generation(state)?;
    Ok(PasswordChangeStart {
        request_id,
        store,
        current: current.to_vec(),
        new: new.to_vec(),
        envelope_revision,
        key_version,
        limits: argon2_limits(state),
        policy: argon2_policy(state),
        rng: state.rng.clone(),
        journal: state.key_journal(),
    })
}

pub(crate) async fn change_password_publish(
    start: &PasswordChangeStart,
) -> Result<PasswordChangePublished, AppError> {
    for _ in 0..3 {
        let envelopes = start.store.envelopes().await?;
        let selected = sync::select_envelope(&envelopes).ok_or(AppError::VaultNotFound)?;
        let bytes = start.store.download(&selected.object).await?;
        let opened = match open_envelope(&start.current, &bytes, &start.limits) {
            Ok(opened) => opened,
            Err(crypto::Error::Aead) => return Err(AppError::InvalidPassword),
            Err(error) => return Err(AppError::Crypto(error)),
        };
        let revision = EnvelopeRevision(opened.revision().0.saturating_add(1));
        let keys = opened.into_keys();
        start.journal.persist(
            start.request_id,
            db::JournalKind::PasswordChange,
            "started",
            &[],
            &[],
        )?;
        let mut rng = start.rng.clone();
        let envelope =
            seal_envelope(&start.new, revision, &keys, &start.policy, &start.limits, &mut rng)?;
        match start
            .store
            .publish_envelope(&EnvelopeObjectName::new(revision).to_string(), &envelope)
            .await
        {
            Ok(object_id) => return Ok(PasswordChangePublished { revision, keys, object_id }),
            Err(AppError::EnvelopeConflict) => {}
            Err(error) => return Err(error),
        }
    }
    Err(AppError::EnvelopeConflict)
}

pub(crate) async fn change_password_finish(
    state: &mut CoreState,
    start: PasswordChangeStart,
    published: PasswordChangePublished,
) -> Result<CommandResult, AppError> {
    let (envelope_revision, key_version) = session_generation(state)?;
    if envelope_revision != start.envelope_revision || key_version != start.key_version {
        start.store.discard_uploaded(&published.object_id).await;
        return Err(AppError::EnvelopeConflict);
    }
    state.persist_key_journal(
        start.request_id,
        db::JournalKind::PasswordChange,
        "new_envelope_uploaded",
        &[],
    )?;
    start.store.delete_envelopes_except(published.revision).await?;
    if let Some(session) = state.session.as_mut() {
        session.envelope_revision = published.revision;
    }
    state.save_keys(&published.keys)?;
    update_sync_state(
        state,
        state.session.as_ref().map(|session| session.state.revision()).unwrap_or(VaultRevision(0)),
        now(state)?,
    )?;
    state.finish_key_journal(start.request_id, db::JournalKind::PasswordChange, "done", &[])?;
    Ok(CommandResult::PasswordChanged { envelope_revision: published.revision })
}
