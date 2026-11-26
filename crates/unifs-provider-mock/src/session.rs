//! The resumable upload session (spec §6.6, §6.7).

use unifs_provider_api::{
    confirmed_offset_accepted, piece_accepted, CancelFlag, Error, ObjectInfo, ProviderFuture,
    UploadSession, UploadToken,
};

use crate::clock::stamp_from_clock;
use crate::factory::MockFactory;
use crate::state::md5_checksum;
use crate::support::ready;

/// The greatest D in `start..=cap` that `confirmed_offset_accepted` allows (spec §6.7).
fn fail_after_offset(alignment: u64, total_size: u64, start: u64, cap: u64) -> u64 {
    if alignment == 0 {
        return start;
    }
    let mut best = start;
    let top = cap.min(total_size);
    let aligned = (top / alignment) * alignment;
    if aligned >= start
        && aligned <= cap
        && confirmed_offset_accepted(alignment, total_size, aligned).is_ok()
        && aligned > best
    {
        best = aligned;
    }
    if total_size >= start
        && total_size <= cap
        && confirmed_offset_accepted(alignment, total_size, total_size).is_ok()
        && total_size > best
    {
        best = total_size;
    }
    best
}

/// One live upload session over the factory state (spec §6.6).
pub(crate) struct MockUploadSession {
    pub(crate) factory: MockFactory,
    pub(crate) account: u64,
    pub(crate) token: UploadToken,
}

impl MockUploadSession {
    pub(crate) fn new(factory: MockFactory, account: u64, token: UploadToken) -> Self {
        Self { factory, account, token }
    }
}

impl UploadSession for MockUploadSession {
    fn token(&self) -> &UploadToken {
        &self.token
    }

    fn confirmed_offset(&self) -> ProviderFuture<'_, u64> {
        let result = self.factory.lock().and_then(|mut state| {
            let account = state.account_mut(self.account).ok_or_else(Error::internal)?;
            if account.revoked {
                return Err(Error::auth_expired());
            }
            if let Some(arm) = account.armed.take_if(|arm| arm.operation == "confirmed_offset") {
                return Err(arm.error);
            }
            let session =
                account.session(self.token.bytes()).ok_or_else(Error::upload_session_missing)?;
            Ok(session.confirmed)
        });
        ready(result)
    }

    fn send_piece<'a>(
        &'a mut self,
        offset: u64,
        piece: &'a [u8],
        cancel: &'a CancelFlag,
    ) -> ProviderFuture<'a, u64> {
        let result = self.factory.lock().and_then(|mut state| {
            // Section 6.1 step 1: an already-set flag cancels before any change.
            if cancel.is_cancelled() {
                return Err(Error::cancelled());
            }
            let account = state.account_mut(self.account).ok_or_else(Error::internal)?;
            if account.revoked {
                return Err(Error::auth_expired());
            }
            let alignment = account.alignment;
            let (total_size, confirmed) = {
                let session = account
                    .session(self.token.bytes())
                    .ok_or_else(Error::upload_session_missing)?;
                (session.total_size, session.confirmed)
            };
            // Section 6.1 step 3: provider-api piece rules before any store.
            piece_accepted(alignment, total_size, offset, piece.len() as u64)?;
            // Section 6.1 step 4: only the confirmed offset stores bytes.
            if offset != confirmed {
                return Err(Error::upload_offset_mismatch(confirmed, offset));
            }
            // Section 6.1 step 5: a one-shot arm is spent before quota or fail-after.
            if let Some(arm) = account.armed.take_if(|arm| arm.operation == "send_piece") {
                return Err(arm.error);
            }
            // Section 6.5: the send re-checks the current quota and stores nothing.
            account.quota_allows(total_size)?;
            // Section 6.7: the first send whose accepted end is greater than the
            // limit fails with the greatest accepted offset inside the piece.
            if let Some(limit) = account.fail_after_upload {
                let end = confirmed.saturating_add(piece.len() as u64);
                if end > limit {
                    account.fail_after_upload = None; // the arm is spent by this send
                    let new_offset =
                        fail_after_offset(alignment, total_size, confirmed, limit.min(end));
                    if new_offset > confirmed {
                        let added = usize::try_from(new_offset - confirmed)
                            .map_err(|_| Error::internal())?;
                        let prefix = piece.get(..added).ok_or_else(Error::internal)?;
                        let session = account
                            .session_mut(self.token.bytes())
                            .ok_or_else(Error::upload_session_missing)?;
                        session.buffer.extend_from_slice(prefix);
                        session.confirmed = new_offset;
                    }
                    return Err(Error::transient());
                }
            }
            let session = account
                .session_mut(self.token.bytes())
                .ok_or_else(Error::upload_session_missing)?;
            session.buffer.extend_from_slice(piece);
            session.confirmed = confirmed.saturating_add(piece.len() as u64);
            Ok(session.confirmed)
        });
        ready(result)
    }

    fn finish(self: Box<Self>) -> ProviderFuture<'static, ObjectInfo> {
        ready(self.finish_impl())
    }
}

impl MockUploadSession {
    /// Makes the object visible or leaves the session untouched (spec §6.6).
    fn finish_impl(self) -> Result<ObjectInfo, Error> {
        let mut state = self.factory.lock()?;
        let (index, total_size, location, name, buffer) = {
            let account = state.account_mut(self.account).ok_or_else(Error::internal)?;
            if account.revoked {
                return Err(Error::auth_expired());
            }
            if let Some(arm) = account.armed.take_if(|arm| arm.operation == "finish") {
                return Err(arm.error);
            }
            let index = account
                .sessions
                .iter()
                .position(|session| session.token.as_slice() == self.token.bytes())
                .ok_or_else(Error::upload_session_missing)?;
            let session = account.sessions.get(index).ok_or_else(Error::internal)?;
            if session.confirmed != session.total_size {
                return Err(Error::upload_incomplete(session.confirmed, session.total_size));
            }
            (
                index,
                session.total_size,
                session.location.clone(),
                session.name.clone(),
                session.buffer.clone(),
            )
        };
        // A clock failure while finish is choosing stamps (spec §6.6).
        let stamp = stamp_from_clock(state.clock.as_ref())?;
        let account = state.account_mut(self.account).ok_or_else(Error::internal)?;
        let checksum = md5_checksum(&buffer);
        let info =
            account.create_file(location, &name, total_size, stamp.clone(), checksum, buffer)?;
        account.sessions.remove(index);
        Ok(info)
    }
}
