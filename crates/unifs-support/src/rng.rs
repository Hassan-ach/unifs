//! Injected randomness port (specs/unifs-support.md §4.2).

use crate::error::Error;

/// Byte source for crypto and jitter; OS adapter lives in `unifs-app`.
pub trait Rng {
    /// Writes `count` bytes into `dest`. Zero length is a successful no-op.
    fn fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), Error>;

    /// Eight big-endian bytes from [`Self::fill_bytes`].
    fn next_u64(&mut self) -> Result<u64, Error> {
        let mut buf = [0u8; 8];
        self.fill_bytes(&mut buf)?;
        Ok(u64::from_be_bytes(buf))
    }
}
