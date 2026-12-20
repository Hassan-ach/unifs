use provider_api::{
    confirmed_offset_accepted, piece_accepted, CancelFlag, Error, ObjectInfo, ProviderFuture,
    UploadSession, UploadToken,
};

use crate::clock::stamp_from_clock;
use crate::factory::MockFactory;
use crate::state::md5_checksum;
use crate::support::ready;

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
            let store = state.store.clone();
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

            piece_accepted(alignment, total_size, offset, piece.len() as u64)?;

            if offset != confirmed {
                return Err(Error::upload_offset_mismatch(confirmed, offset));
            }

            if let Some(arm) = account.armed.take_if(|arm| arm.operation == "send_piece") {
                return Err(arm.error);
            }

            account.quota_allows(total_size)?;

            if let Some(limit) = account.fail_after_upload {
                let end = confirmed.saturating_add(piece.len() as u64);
                if end > limit {
                    account.fail_after_upload = None;
                    let new_offset =
                        fail_after_offset(alignment, total_size, confirmed, limit.min(end));
                    if new_offset > confirmed {
                        let added = usize::try_from(new_offset - confirmed)
                            .map_err(|_| Error::internal())?;
                        let prefix = piece.get(..added).ok_or_else(Error::internal)?;
                        let (token, mut buffer) = {
                            let session = account
                                .session(self.token.bytes())
                                .ok_or_else(Error::upload_session_missing)?;
                            let mut buffer = session.buffer.clone();
                            buffer.extend_from_slice(prefix);
                            (session.token.clone(), buffer)
                        };
                        if let Some(store) = store.as_ref() {
                            store.write_staging(&token, &buffer)?;
                        }
                        let session = account
                            .session_mut(self.token.bytes())
                            .ok_or_else(Error::upload_session_missing)?;
                        session.buffer = core::mem::take(&mut buffer);
                        session.confirmed = new_offset;
                    }
                    return Err(Error::transient());
                }
            }
            let (token, mut buffer, new_confirmed) = {
                let session = account
                    .session(self.token.bytes())
                    .ok_or_else(Error::upload_session_missing)?;
                let mut buffer = session.buffer.clone();
                buffer.extend_from_slice(piece);
                (session.token.clone(), buffer, confirmed.saturating_add(piece.len() as u64))
            };
            if let Some(store) = store.as_ref() {
                store.write_staging(&token, &buffer)?;
            }
            let session = account
                .session_mut(self.token.bytes())
                .ok_or_else(Error::upload_session_missing)?;
            session.buffer = core::mem::take(&mut buffer);
            session.confirmed = new_confirmed;
            Ok(new_confirmed)
        });
        ready(result)
    }

    fn finish(self: Box<Self>) -> ProviderFuture<'static, ObjectInfo> {
        ready(self.finish_impl())
    }

    fn abort(self: Box<Self>) -> ProviderFuture<'static, ()> {
        ready(self.abort_impl())
    }
}

impl MockUploadSession {
    fn abort_impl(self) -> Result<(), Error> {
        let mut state = self.factory.lock()?;
        let store = state.store.clone();
        let account = state.account_mut(self.account).ok_or_else(Error::internal)?;
        if let Some(index) = account
            .sessions
            .iter()
            .position(|session| session.token.as_slice() == self.token.bytes())
        {
            account.sessions.remove(index);
        }
        match store.as_ref() {
            Some(store) => store.remove_staging(self.token.bytes()),
            None => Ok(()),
        }
    }

    fn finish_impl(self) -> Result<ObjectInfo, Error> {
        let mut state = self.factory.lock()?;
        let store = state.store.clone();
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

        let stamp = stamp_from_clock(state.clock.as_ref())?;
        let checksum = md5_checksum(&buffer);
        let info = state.account_mut(self.account).ok_or_else(Error::internal)?.create_file(
            location,
            &name,
            total_size,
            stamp,
            checksum,
            buffer.clone(),
        )?;
        if state.store.is_some() {
            let object_id = provider_api::ProviderObjectId::parse_bytes(&info.provider_object_id)
                .map_err(|_| Error::internal())?;
            let store = store.as_ref().ok_or_else(Error::internal)?;
            store.promote_staging(self.token.bytes(), &object_id)?;
            let account = state.account_mut(self.account).ok_or_else(Error::internal)?;
            let stored = account
                .objects
                .iter_mut()
                .find(|stored| stored.info.provider_object_id == info.provider_object_id)
                .ok_or_else(Error::internal)?;
            stored.bytes.clear();
        }
        state.account_mut(self.account).ok_or_else(Error::internal)?.sessions.remove(index);
        Ok(info)
    }
}
