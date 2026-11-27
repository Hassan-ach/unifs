use core::fmt;

use unifs_support::Rng;
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::error::Error;
use crate::secret::constant_time_eq;

pub const RECOVERY_PAYLOAD_LEN: usize = 35;
pub const RECOVERY_SYMBOL_COUNT: usize = 56;
pub const RECOVERY_TEXT_LEN: usize = 69;

const PAYLOAD_VERSION: u8 = 1;
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

#[derive(Zeroize, ZeroizeOnDrop)]
pub struct RecoveryKey {
    payload: [u8; RECOVERY_PAYLOAD_LEN],
}

impl RecoveryKey {
    pub fn generate(rng: &mut impl Rng) -> Result<Self, Error> {
        let mut secret = [0u8; 32];
        rng.fill_bytes(&mut secret)?;
        Ok(Self::from_secret_bytes(secret))
    }

    #[must_use]
    pub fn from_secret_bytes(secret: [u8; 32]) -> Self {
        let mut prefix = [0u8; 33];
        let (version, body) = prefix.split_at_mut(1);
        version.copy_from_slice(&[PAYLOAD_VERSION]);
        body.copy_from_slice(&secret);
        let checksum = recovery_checksum(&prefix);
        let mut payload = [0u8; RECOVERY_PAYLOAD_LEN];
        let (head, tail) = payload.split_at_mut(33);
        head.copy_from_slice(&prefix);
        tail.copy_from_slice(&checksum);
        Self { payload }
    }

    pub fn from_payload(payload: [u8; RECOVERY_PAYLOAD_LEN]) -> Result<Self, Error> {
        let version = payload.first().copied().ok_or(Error::RecoveryVersion)?;
        if version != PAYLOAD_VERSION {
            return Err(Error::RecoveryVersion);
        }
        let body = payload.get(..33).ok_or(Error::RecoveryChecksum)?;
        let stored = payload.get(33..).ok_or(Error::RecoveryChecksum)?;
        let expected = recovery_checksum(body.try_into().map_err(|_| Error::RecoveryChecksum)?);
        if !constant_time_eq(&expected, stored) {
            return Err(Error::RecoveryChecksum);
        }
        Ok(Self { payload })
    }

    pub fn parse(text: &str) -> Result<Self, Error> {
        let symbols = normalize_symbols(text)?;
        let payload = decode_symbols(&symbols)?;
        Self::from_payload(payload)
    }

    #[must_use]
    pub fn encode(&self) -> String {
        let symbols = encode_symbols(&self.payload);
        let mut text = String::with_capacity(RECOVERY_TEXT_LEN);
        for (index, symbol) in symbols.iter().enumerate() {
            if index > 0 && index % 4 == 0 {
                text.push('-');
            }
            text.push(char::from(*symbol));
        }
        text
    }

    #[must_use]
    pub fn expose_payload(&self) -> &[u8; RECOVERY_PAYLOAD_LEN] {
        &self.payload
    }

    #[must_use]
    pub fn secret(&self) -> &[u8] {
        self.payload.get(1..33).unwrap_or(&[])
    }

    #[must_use]
    pub fn ct_eq(&self, other: &Self) -> bool {
        constant_time_eq(&self.payload, &other.payload)
    }
}

impl fmt::Debug for RecoveryKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RecoveryKey([redacted])")
    }
}

#[must_use]
pub fn recovery_checksum(prefix: &[u8; 33]) -> [u8; 2] {
    let digest = blake3::hash(prefix);
    let bytes = digest.as_bytes();
    let mut checksum = [0u8; 2];
    if let Some(source) = bytes.get(..2) {
        checksum.copy_from_slice(source);
    }
    checksum
}

fn normalize_symbols(text: &str) -> Result<[u8; RECOVERY_SYMBOL_COUNT], Error> {
    let mut symbols = [0u8; RECOVERY_SYMBOL_COUNT];
    let mut count = 0usize;
    for character in text.chars() {
        if character == '-' || character.is_ascii_whitespace() {
            continue;
        }
        let mapped = match character.to_ascii_uppercase() {
            '0' | 'O' => '0',
            '1' | 'I' | 'L' => '1',
            other => other,
        };
        let value = decode_alphabet(mapped).ok_or(Error::RecoveryInvalidChar)?;
        let slot = symbols.get_mut(count).ok_or(Error::RecoveryInvalidLength)?;
        *slot = value;
        count += 1;
    }
    if count != RECOVERY_SYMBOL_COUNT {
        return Err(Error::RecoveryInvalidLength);
    }
    Ok(symbols)
}

fn decode_alphabet(character: char) -> Option<u8> {
    ALPHABET
        .iter()
        .position(|candidate| char::from(*candidate) == character)
        .and_then(|index| u8::try_from(index).ok())
}

fn decode_symbols(
    symbols: &[u8; RECOVERY_SYMBOL_COUNT],
) -> Result<[u8; RECOVERY_PAYLOAD_LEN], Error> {
    let mut payload = [0u8; RECOVERY_PAYLOAD_LEN];
    let mut accumulator: u32 = 0;
    let mut bits: u32 = 0;
    let mut written = 0usize;
    for symbol in symbols {
        accumulator = accumulator
            .checked_shl(5)
            .and_then(|value| value.checked_add(u32::from(*symbol)))
            .ok_or(Error::RecoveryInvalidChar)?;
        bits += 5;
        while bits >= 8 {
            bits -= 8;
            let byte = ((accumulator >> bits) & 0xff) as u8;
            let slot = payload.get_mut(written).ok_or(Error::RecoveryInvalidLength)?;
            *slot = byte;
            written += 1;
        }
    }
    if written != RECOVERY_PAYLOAD_LEN || bits != 0 {
        return Err(Error::RecoveryInvalidLength);
    }
    Ok(payload)
}

fn encode_symbols(payload: &[u8; RECOVERY_PAYLOAD_LEN]) -> [u8; RECOVERY_SYMBOL_COUNT] {
    let mut symbols = [b'0'; RECOVERY_SYMBOL_COUNT];
    let mut accumulator: u32 = 0;
    let mut bits: u32 = 0;
    let mut written = 0usize;
    for byte in payload {
        accumulator = (accumulator << 8) | u32::from(*byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            let index = ((accumulator >> bits) & 0x1f) as usize;
            if let (Some(slot), Some(symbol)) = (symbols.get_mut(written), ALPHABET.get(index)) {
                *slot = *symbol;
            }
            written += 1;
        }
    }
    symbols
}
