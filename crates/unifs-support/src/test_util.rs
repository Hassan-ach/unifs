use unifs_types::Timestamp;

use crate::clock::{validate_timestamp, Clock};
use crate::error::Error;
use crate::rng::Rng;

#[must_use]
fn splitmix64_step(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

pub struct SteppedClock {
    unix_ms: i64,
}

impl SteppedClock {
    #[must_use]
    pub fn new(unix_ms: i64) -> Self {
        Self { unix_ms }
    }

    pub fn step_now(&mut self) -> Result<Timestamp, Error> {
        let ts = validate_timestamp(self.unix_ms)?;
        self.unix_ms += 1;
        Ok(ts)
    }
}

impl Clock for SteppedClock {
    fn now(&self) -> Result<Timestamp, Error> {
        validate_timestamp(self.unix_ms)
    }
}

pub struct FixedSeedRng {
    state: u64,
}

impl FixedSeedRng {
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Self { state: seed }
    }
}

impl Rng for FixedSeedRng {
    fn fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), Error> {
        if dest.is_empty() {
            return Ok(());
        }
        let mut offset = 0;
        while offset < dest.len() {
            let word = splitmix64_step(&mut self.state).to_be_bytes();
            let take = (dest.len() - offset).min(word.len());
            if let (Some(d), Some(w)) = (dest.get_mut(offset..offset + take), word.get(..take)) {
                d.copy_from_slice(w);
            }
            offset += take;
        }
        Ok(())
    }
}

pub struct FailingRng;

impl Rng for FailingRng {
    fn fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), Error> {
        if dest.is_empty() {
            return Ok(());
        }
        Err(Error::entropy_unavailable())
    }
}
