use provider_api::{
    validate_chunk_size, CancelFlag, DownloadBody, DownloadPlan, Error, ProviderFuture,
    ProviderObjectId,
};

use crate::factory::MockFactory;
use crate::state::{Account, FactoryState};
use crate::support::ready;

pub(crate) struct MockDownloadBody {
    pub(crate) factory: MockFactory,
    pub(crate) account: u64,
    pub(crate) object_id: String,

    pub(crate) plan: DownloadPlan,

    pub(crate) object_size: u64,

    pub(crate) position: u64,

    pub(crate) limit: Option<u64>,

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
    fn read_locked(
        &mut self,
        state: &mut FactoryState,
        max_len: u64,
        cancel: &CancelFlag,
    ) -> Result<Vec<u8>, Error> {
        if cancel.is_cancelled() {
            return Err(Error::cancelled());
        }
        {
            let account = state.account_mut(self.account).ok_or_else(Error::internal)?;
            if account.revoked {
                return Err(Error::auth_expired());
            }
            validate_chunk_size(max_len)?;
            if let Some(arm) = account.armed.take_if(|arm| arm.operation == "read_chunk") {
                return Err(arm.error);
            }
        }
        if self.short {
            return Err(Error::download_short());
        }
        let DownloadPlan::Window { start, max_len: plan_len } = self.plan else {
            return Ok(Vec::new());
        };
        let account = state
            .accounts
            .iter()
            .find(|account| account.number == self.account)
            .ok_or_else(Error::internal)?;
        self.read_window(state, account, start, plan_len, max_len)
    }

    fn read_window(
        &mut self,
        state: &FactoryState,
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
        if state.store.is_none() && (stored.bytes.len() as u64) < start.saturating_add(owed) {
            self.short = true;
            return Err(Error::download_short());
        }
        let (from, wanted) = self.plan_chunk(start, owed, max_len)?;
        if wanted == 0 {
            return Ok(Vec::new());
        }
        let chunk = match state.store.as_ref() {
            Some(store) => {
                if from.saturating_add(wanted) > stored.info.size {
                    self.short = true;
                    return Err(Error::download_short());
                }
                let id = ProviderObjectId::parse_bytes(&stored.info.provider_object_id)
                    .map_err(|_| Error::internal())?;
                store.read_range(&id, stored.info.size, from, wanted)?
            }
            None => {
                let end = from.saturating_add(wanted);
                let from = usize::try_from(from).map_err(|_| Error::internal())?;
                let end = usize::try_from(end).map_err(|_| Error::internal())?;
                stored.bytes.get(from..end).map(<[u8]>::to_vec).ok_or_else(Error::internal)?
            }
        };
        self.position = self.position.saturating_add(chunk.len() as u64);
        Ok(chunk)
    }

    fn plan_chunk(&mut self, start: u64, owed: u64, max_len: u64) -> Result<(u64, u64), Error> {
        if let Some(limit) = self.limit {
            if self.position >= limit {
                self.limit = None;
                return Err(Error::transient());
            }
        }
        let window_cap = self.limit.map(|limit| limit.saturating_sub(self.position));
        let remaining = owed.saturating_sub(self.position);
        let wanted = max_len.min(remaining).min(window_cap.unwrap_or(u64::MAX));
        Ok((start.saturating_add(self.position), wanted))
    }
}
