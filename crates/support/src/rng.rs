use crate::error::Error;

pub trait Rng {
    fn fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), Error>;

    fn next_u64(&mut self) -> Result<u64, Error> {
        let mut buf = [0u8; 8];
        self.fill_bytes(&mut buf)?;
        Ok(u64::from_be_bytes(buf))
    }
}
