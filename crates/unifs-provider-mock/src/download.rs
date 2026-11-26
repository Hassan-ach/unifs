//! The planned download body (spec §6.8).

use unifs_provider_api::{
    validate_chunk_size, CancelFlag, DownloadBody, DownloadPlan, Error, ProviderFuture,
};

use crate::factory::MockFactory;
use crate::support::ready;

/// One planned download window over the current object contents (spec §6.8).
pub(crate) struct MockDownloadBody {
    pub(crate) factory: MockFactory,
    pub(crate) account: u64,
    pub(crate) object_id: String,
    /// Fixed at open; later object growth does not extend it (spec §6.8).
    pub(crate) plan: DownloadPlan,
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
        let result = self.factory.lock().and_then(|state| {
            // Section 6.1 step 1: an already-set flag cancels before any change.
            if cancel.is_cancelled() {
                return Err(Error::cancelled());
            }
            // Once the plan cannot be delivered, no further read succeeds (§6.8).
            if self.short {
                return Err(Error::download_short());
            }
            // Section 6.8: the provider-api chunk-size rule runs first.
            validate_chunk_size(max_len)?;
            let account = state.account(self.account).ok_or_else(Error::internal)?;
            let stored = account
                .objects
                .iter()
                .find(|stored| {
                    stored.info.provider_object_id.as_slice() == self.object_id.as_bytes()
                })
                .ok_or_else(Error::download_not_found)?;

            let DownloadPlan::Window { start, max_len: plan_len } = self.plan else {
                return Ok(Vec::new()); // an empty plan reads succeed with no bytes
            };
            // The object must still contain every byte the plan has to deliver.
            if start.saturating_add(plan_len) > stored.bytes.len() as u64 {
                self.short = true;
                return Err(Error::download_short());
            }

            // Section 6.8: a read starting at or past the attached limit fails once
            // and spends it; later reads continue at the next plan byte.
            if let Some(limit) = self.limit {
                if self.position >= limit {
                    self.limit = None;
                    return Err(Error::transient());
                }
            }
            let window_cap = self.limit.map(|limit| limit.saturating_sub(self.position));

            let remaining = plan_len.saturating_sub(self.position);
            let wanted = max_len.min(remaining).min(window_cap.unwrap_or(u64::MAX));
            let from = start.saturating_add(self.position);
            let end = from.saturating_add(wanted);
            let bytes = &stored.bytes[..];
            let from = from.min(bytes.len() as u64) as usize;
            let end = (end.min(bytes.len() as u64)) as usize;
            let chunk = bytes.get(from..end).map(<[u8]>::to_vec).ok_or_else(Error::internal)?;
            self.position = self.position.saturating_add(chunk.len() as u64);
            Ok(chunk)
        });
        ready(result)
    }
}
