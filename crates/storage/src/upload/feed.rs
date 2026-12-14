use super::*;

use std::collections::VecDeque;

use crate::error::Error;
use crate::transform::ObjectEncoder;

pub(super) trait StoredFeed {
    fn fill(&mut self, length: u64, buffer: &mut Vec<u8>) -> Result<(), Error>;

    fn skip(&mut self, length: u64) -> Result<(), Error>;

    fn drain(&mut self) -> Result<(), Error>;
}

pub(super) struct EncodedFeed<'a> {
    source: &'a mut dyn PlaintextSource,
    encoder: Box<dyn ObjectEncoder>,
    pending: VecDeque<u8>,
    finished: bool,
    read_size: usize,
}

impl<'a> EncodedFeed<'a> {
    pub(super) fn new(
        source: &'a mut dyn PlaintextSource,
        encoder: Box<dyn ObjectEncoder>,
        read_size: usize,
    ) -> Self {
        Self {
            source,
            encoder,
            pending: VecDeque::new(),
            finished: false,
            read_size: read_size.max(1),
        }
    }

    fn read_more(&mut self) -> Result<(), Error> {
        if self.finished {
            return Ok(());
        }
        let mut scratch = vec![0u8; self.read_size];
        let read = self.source.read(&mut scratch)?;
        if read == 0 {
            self.finished = true;
            let tail = self.encoder.finish()?;
            self.pending.extend(tail);
        } else {
            let chunk = scratch.get(..read).ok_or(Error::InvalidLayout)?;
            let encoded = self.encoder.push(chunk)?;
            self.pending.extend(encoded);
        }
        Ok(())
    }
}

impl StoredFeed for EncodedFeed<'_> {
    fn fill(&mut self, length: u64, buffer: &mut Vec<u8>) -> Result<(), Error> {
        buffer.clear();
        let target = usize::try_from(length).map_err(|_| Error::InvalidLayout)?;
        while buffer.len() < target {
            if self.pending.is_empty() {
                self.read_more()?;
                if self.pending.is_empty() && self.finished {
                    return Err(Error::InvalidLayout);
                }
            }
            let needed = target - buffer.len();
            let take = needed.min(self.pending.len());
            buffer.extend(self.pending.drain(..take));
        }
        Ok(())
    }

    fn skip(&mut self, length: u64) -> Result<(), Error> {
        let mut discarded = Vec::new();
        let mut remaining = length;
        while remaining > 0 {
            let step = remaining.min(u64::try_from(self.read_size).unwrap_or(u64::MAX));
            self.fill(step, &mut discarded)?;
            remaining -= step;
        }
        Ok(())
    }

    fn drain(&mut self) -> Result<(), Error> {
        // Probe for leftover data with at most one read instead of consuming
        // and encoding the entire remaining source. An oversized upload must
        // fail fast without wasting CPU/disk on the oversized suffix.
        if !self.finished {
            self.read_more()?;
        }
        if self.pending.is_empty() && self.finished {
            Ok(())
        } else {
            Err(Error::InvalidLayout)
        }
    }
}

pub(super) struct SliceFeed<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl<'a> SliceFeed<'a> {
    pub(super) fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, position: 0 }
    }
}

impl StoredFeed for SliceFeed<'_> {
    fn fill(&mut self, length: u64, buffer: &mut Vec<u8>) -> Result<(), Error> {
        buffer.clear();
        let length = usize::try_from(length).map_err(|_| Error::InvalidLayout)?;
        let end = self.position.checked_add(length).ok_or(Error::InvalidLayout)?;
        let slice = self.bytes.get(self.position..end).ok_or(Error::InvalidLayout)?;
        buffer.extend_from_slice(slice);
        self.position = end;
        Ok(())
    }

    fn skip(&mut self, length: u64) -> Result<(), Error> {
        let length = usize::try_from(length).map_err(|_| Error::InvalidLayout)?;
        let end = self.position.checked_add(length).ok_or(Error::InvalidLayout)?;
        if end > self.bytes.len() {
            return Err(Error::InvalidLayout);
        }
        self.position = end;
        Ok(())
    }

    fn drain(&mut self) -> Result<(), Error> {
        Ok(())
    }
}
