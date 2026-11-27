use reqwest::Response;
use unifs_provider_api::{validate_chunk_size, CancelFlag, DownloadBody, Error, ProviderFuture};

pub(crate) struct GDriveDownloadBody {
    response: Option<Response>,
    skip: u64,
    remaining: u64,
    buffer: Vec<u8>,
    failed: bool,
}

impl GDriveDownloadBody {
    pub(crate) fn new(response: Response, skip: u64, remaining: u64) -> Self {
        Self { response: Some(response), skip, remaining, buffer: Vec::new(), failed: false }
    }

    pub(crate) fn empty() -> Self {
        Self { response: None, skip: 0, remaining: 0, buffer: Vec::new(), failed: false }
    }
}

impl DownloadBody for GDriveDownloadBody {
    fn read_chunk<'a>(
        &'a mut self,
        max_len: u64,
        cancel: &'a CancelFlag,
    ) -> ProviderFuture<'a, Vec<u8>> {
        Box::pin(async move {
            if cancel.is_cancelled() {
                return Err(Error::cancelled());
            }
            validate_chunk_size(max_len)?;
            if self.failed {
                return Err(Error::download_short());
            }
            if self.remaining == 0 {
                return Ok(Vec::new());
            }
            let Some(response) = self.response.as_mut() else {
                return Err(Error::download_short());
            };
            let want = self.remaining.min(max_len);
            let mut out = Vec::new();
            if !self.buffer.is_empty() {
                let room = usize::try_from(want).unwrap_or(usize::MAX);
                let take = room.min(self.buffer.len());
                out.extend(self.buffer.drain(..take));
            }
            while u64::try_from(out.len()).unwrap_or(u64::MAX) < want {
                if cancel.is_cancelled() {
                    let prefix = std::mem::take(&mut out);
                    self.buffer.splice(0..0, prefix);
                    return Err(Error::cancelled());
                }
                let chunk = response.chunk().await.map_err(|_| Error::transient())?;
                let Some(chunk) = chunk else {
                    self.failed = true;
                    return Err(Error::download_short());
                };
                let mut data = chunk.as_ref();
                if self.skip > 0 {
                    let skip = usize::try_from(self.skip).unwrap_or(usize::MAX);
                    if data.len() <= skip {
                        self.skip -= u64::try_from(data.len()).unwrap_or(u64::MAX);
                        continue;
                    }
                    let Some(rest) = data.get(skip..) else {
                        continue;
                    };
                    data = rest;
                    self.skip = 0;
                }
                let room = usize::try_from(want - u64::try_from(out.len()).unwrap_or(0))
                    .unwrap_or(usize::MAX);
                let take = room.min(data.len());
                let Some(head) = data.get(..take) else {
                    continue;
                };
                out.extend_from_slice(head);
                if let Some(tail) = data.get(take..) {
                    self.buffer.extend_from_slice(tail);
                }
            }
            self.remaining -= u64::try_from(out.len()).unwrap_or(0);
            Ok(out)
        })
    }
}
