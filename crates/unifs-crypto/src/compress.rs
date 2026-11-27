use std::io::Read;

use crate::error::Error;

const MIN_LEVEL: i32 = 1;
const MAX_LEVEL: i32 = 22;

pub fn compress_vault_object(plaintext: &[u8], level: i32) -> Result<Vec<u8>, Error> {
    if !(MIN_LEVEL..=MAX_LEVEL).contains(&level) {
        return Err(Error::CompressionLevel);
    }
    zstd::bulk::compress(plaintext, level).map_err(|_| Error::Compression)
}

pub fn decompress_vault_object(compressed: &[u8], max_len: usize) -> Result<Vec<u8>, Error> {
    let decoder = zstd::stream::read::Decoder::new(compressed).map_err(|_| Error::Compression)?;
    let limit = u64::try_from(max_len).unwrap_or(u64::MAX).saturating_add(1);
    let mut output = Vec::new();
    decoder.take(limit).read_to_end(&mut output).map_err(|_| Error::Compression)?;
    if output.len() > max_len {
        return Err(Error::CompressionBound);
    }
    Ok(output)
}
