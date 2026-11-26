//! The planned download body (spec §6.8).

use unifs_provider_api::{
    validate_chunk_size, CancelFlag, DownloadBody, DownloadPlan, Error, ProviderFuture,
};

use crate::factory::MockFactory;
use crate::state::{Account, FactoryState};
use crate::support::ready;

/// One planned download window over the current object contents (spec §6.8).
pub(crate) struct MockDownloadBody {
    pub(crate) factory: MockFactory,
    pub(crate) account: u64,
    pub(crate) object_id: String,
    /// Fixed at open; later object growth does not extend it (spec §6.8).
    pub(crate) plan: DownloadPlan,
    /// Object size used to build `plan`. The owed length is at most the bytes then remaining.
    pub(crate) object_size: u64,
    /// Bytes of the window already returned.
    pub(crate) position: u64,
    /// The fail-after limit attached at open; spent by one transient read (spec §6.8).
    pub(crate) limit: Option<u64>,
    /// Set when the plan can no longer be delivered; every later read fails (spec §6.8).
    pub(crate) short: bool,
}

impl DownloadBody for MockDownloadBody {
    fn read_chunk<'a>(
        &'a mut self,
        max_len: u64,
        cancel: &'a CancelFlag,
    ) -> ProviderFuture<'a, Vec<u8>> {
        let factory = self.factory.clone();
        let result =
            factory.lock().and_then(|mut state| self.read_locked(&mut state, max_len, cancel));
        ready(result)
    }
}

impl MockDownloadBody {
    /// Spec §6.1 order: cancel, revoked, chunk size, armed fault, then the body.
    fn read_locked(
        &mut self,
        state: &mut FactoryState,
        max_len: u64,
        cancel: &CancelFlag,
    ) -> Result<Vec<u8>, Error> {
        if cancel.is_cancelled() {
            return Err(Error::cancelled());
        }
        let account = state.account_mut(self.account).ok_or_else(Error::internal)?;
        if account.revoked {
            return Err(Error::auth_expired());
        }
        validate_chunk_size(max_len)?;
        if let Some(arm) = account.armed.take_if(|arm| arm.operation == "read_chunk") {
            return Err(arm.error);
        }
        if self.short {
            return Err(Error::download_short());
        }
        let DownloadPlan::Window { start, max_len: plan_len } = self.plan else {
            return Ok(Vec::new());
        };
        self.read_window(account, start, plan_len, max_len)
    }

    /// Delivers the next slice of the length fixed at open (spec §6.8).
    fn read_window(
        &mut self,
        account: &Account,
        start: u64,
        plan_len: u64,
        max_len: u64,
    ) -> Result<Vec<u8>, Error> {
        let owed = plan_len.min(self.object_size.saturating_sub(start));
        if self.position >= owed {
            return Ok(Vec::new());
        }
        let stored = account
            .objects
            .iter()
            .find(|stored| stored.info.provider_object_id.as_slice() == self.object_id.as_bytes());
        let Some(stored) = stored else {
            self.short = true;
            return Err(Error::download_short());
        };
        let need = start.saturating_add(owed);
        if (stored.bytes.len() as u64) < need {
            self.short = true;
            return Err(Error::download_short());
        }
        self.take_limited(stored.bytes.as_slice(), start, owed, max_len)
    }

    /// Applies the fail-after cap, then copies the next bytes of the owed window.
    fn take_limited(
        &mut self,
        bytes: &[u8],
        start: u64,
        owed: u64,
        max_len: u64,
    ) -> Result<Vec<u8>, Error> {
        if let Some(limit) = self.limit {
            if self.position >= limit {
                self.limit = None;
                return Err(Error::transient());
            }
        }
        let window_cap = self.limit.map(|limit| limit.saturating_sub(self.position));
        let remaining = owed.saturating_sub(self.position);
        let wanted = max_len.min(remaining).min(window_cap.unwrap_or(u64::MAX));
        let from = start.saturating_add(self.position);
        let end = from.saturating_add(wanted);
        let from = usize::try_from(from).map_err(|_| Error::internal())?;
        let end = usize::try_from(end).map_err(|_| Error::internal())?;
        let chunk = bytes.get(from..end).map(<[u8]>::to_vec).ok_or_else(Error::internal)?;
        self.position = self.position.saturating_add(chunk.len() as u64);
        Ok(chunk)
    }
}
