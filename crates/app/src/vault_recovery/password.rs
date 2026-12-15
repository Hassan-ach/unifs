use crypto::{open_envelope, seal_envelope, PasswordChangeEvent, PasswordChangeJournal};
use protocol::CommandResult;
use types::{EnvelopeRevision, RequestId, VaultRevision};
use vault::EnvelopeObjectName;

use crate::commit::{load_store, now, update_sync_state};
use crate::error::AppError;
use crate::state::CoreState;
use crate::vault_common::{argon2_limits, argon2_policy};

pub(crate) async fn change_password(
    state: &mut CoreState,
    request_id: RequestId,
    current: &[u8],
    new: &[u8],
) -> Result<CommandResult, AppError> {
    state.session_state()?;
    let store = load_store(state).await?;
    let envelopes = store.envelopes().await?;
    let selected = sync::select_envelope(&envelopes).ok_or(AppError::VaultNotFound)?;
    let bytes = store.download(&selected.object).await?;
    match open_envelope(current, &bytes, &argon2_limits(state)) {
        Ok(_) => {}
        Err(crypto::Error::Aead) => return Err(AppError::InvalidPassword),
        Err(error) => return Err(AppError::Crypto(error)),
    }
    state.persist_key_journal(request_id, db::JournalKind::PasswordChange, "started", &[])?;
    let (mut journal, _effect) = PasswordChangeJournal::start();
    for _ in 0..3 {
        let envelopes = store.envelopes().await?;
        let selected = sync::select_envelope(&envelopes).ok_or(AppError::VaultNotFound)?;
        let bytes = store.download(&selected.object).await?;
        let opened = match open_envelope(current, &bytes, &argon2_limits(state)) {
            Ok(opened) => opened,
            Err(crypto::Error::Aead) => return Err(AppError::InvalidPassword),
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
                    db::JournalKind::PasswordChange,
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
                    db::JournalKind::PasswordChange,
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
