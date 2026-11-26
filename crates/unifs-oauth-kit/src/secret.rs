//! Secret values (specs/unifs-oauth-kit.md §5.1, §9).
//!
//! The verifier, the state, the authorization code and the request bytes
//! travel as one wrapper: the bytes are wiped on drop and on explicit
//! request, `Debug` renders as `[redacted]`, and no `Display` implementation
//! exists so the text can never be formatted into a message.

use std::fmt;

use subtle::ConstantTimeEq;
use zeroize::{Zeroize, Zeroizing};

/// Bytes that are wiped on drop and on explicit request. No `Display`.
#[derive(Clone)]
pub struct SecretValue(Zeroizing<Vec<u8>>);

impl SecretValue {
    /// Takes ownership of the bytes; they are wiped when the value drops.
    #[must_use]
    pub fn from_bytes(bytes: Vec<u8>) -> Self {
        Self(Zeroizing::new(bytes))
    }

    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        self.0.as_slice()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Replaces the bytes with zeroes without changing the length.
    pub fn wipe(&mut self) {
        for byte in self.0.iter_mut() {
            byte.zeroize();
        }
    }

    /// Constant-time equality of two secrets of equal length (§4.2, §9).
    ///
    /// A length difference returns false; the fixed-length success path of
    /// the protocol reveals nothing secret through that check.
    #[must_use]
    pub fn ct_eq(&self, other: &Self) -> bool {
        self.0.len() == other.0.len() && bool::from(self.0.as_slice().ct_eq(other.0.as_slice()))
    }
}

impl PartialEq for SecretValue {
    fn eq(&self, other: &Self) -> bool {
        self.ct_eq(other)
    }
}

impl Eq for SecretValue {}

impl fmt::Debug for SecretValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}
