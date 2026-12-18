use provider_api::{validate_chunk_size, CancelFlag, DownloadBody, Error, ProviderFuture};
use reqwest::Response;

trait ChunkSource: Send {
    fn next_chunk(&mut self) -> ProviderFuture<'_, Option<Vec<u8>>>;
}

impl ChunkSource for Response {
    fn next_chunk(&mut self) -> ProviderFuture<'_, Option<Vec<u8>>> {
        Box::pin(async move {
            match self.chunk().await {
                Ok(Some(chunk)) => Ok(Some(chunk.to_vec())),
                Ok(None) => Ok(None),
                Err(_) => Err(Error::transient()),
            }
        })
    }
}

pub(crate) struct GDriveDownloadBody {
    source: Option<Box<dyn ChunkSource>>,
    skip: u64,
    remaining: u64,
    buffer: Vec<u8>,
    failed: bool,
}

impl GDriveDownloadBody {
    pub(crate) fn new(response: Response, skip: u64, remaining: u64) -> Self {
        Self {
            source: Some(Box::new(response)),
            skip,
            remaining,
            buffer: Vec::new(),
            failed: false,
        }
    }

    pub(crate) fn empty() -> Self {
        Self { source: None, skip: 0, remaining: 0, buffer: Vec::new(), failed: false }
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
            if self.remaining == 0 {
                return Ok(Vec::new());
            }
            let want = self.remaining.min(max_len);
            let mut out = Vec::new();
            if !self.buffer.is_empty() {
                let room = usize::try_from(want).unwrap_or(usize::MAX);
                let take = room.min(self.buffer.len());
                out.extend(self.buffer.drain(..take));
            }
            while u64::try_from(out.len()).unwrap_or(u64::MAX) < want {
                if cancel.is_cancelled() {
                    self.buffer.splice(0..0, std::mem::take(&mut out));
                    return Err(Error::cancelled());
                }
                if self.failed {
                    if out.is_empty() {
                        return Err(Error::download_short());
                    }
                    break;
                }
                let Some(source) = self.source.as_mut() else {
                    if out.is_empty() {
                        return Err(Error::download_short());
                    }
                    break;
                };
                let chunk = match source.next_chunk().await {
                    Ok(chunk) => chunk,
                    Err(error) => {
                        self.buffer.splice(0..0, std::mem::take(&mut out));
                        return Err(error);
                    }
                };
                let Some(chunk) = chunk else {
                    self.failed = true;
                    return Err(Error::download_short());
                };
                let mut data = chunk.as_slice();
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

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::{ChunkSource, GDriveDownloadBody};
    use provider_api::{CancelFlag, DownloadBody, Error, ProviderFuture};

    struct FakeSource {
        chunks: VecDeque<Result<Option<Vec<u8>>, Error>>,
    }

    impl ChunkSource for FakeSource {
        fn next_chunk(&mut self) -> ProviderFuture<'_, Option<Vec<u8>>> {
            Box::pin(async move { self.chunks.pop_front().unwrap_or(Ok(None)) })
        }
    }

    fn body_with(chunks: Vec<Result<Option<Vec<u8>>, Error>>) -> GDriveDownloadBody {
        GDriveDownloadBody {
            source: Some(Box::new(FakeSource { chunks: chunks.into() })),
            skip: 0,
            remaining: 1024,
            buffer: Vec::new(),
            failed: false,
        }
    }

    #[tokio::test]
    async fn a_source_error_keeps_the_prefix_readable_on_the_next_call() {
        let payload = vec![7u8; 32];
        let mut body = body_with(vec![Ok(Some(payload.clone())), Err(Error::transient())]);
        let cancel = CancelFlag::new();
        assert!(body.read_chunk(64, &cancel).await.is_err());
        let recovered = body.read_chunk(32, &cancel).await;
        assert_eq!(recovered.ok(), Some(payload));
    }
}
