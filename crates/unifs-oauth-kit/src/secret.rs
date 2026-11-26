//! Secret values (specs/unifs-oauth-kit.md §5.1, §9).
//!
//! The verifier, the state and the authorization code travel as one wrapper:
//! the bytes are wiped on drop and on explicit request, `Debug` renders as
//! `[redacted]`, and no `Display` implementation exists so the text can never
//! be formatted into a message.

use std::fmt;

use zeroize::{Zeroize, Zeroizing};

/// Bytes that are wiped on drop and on explicit request. No `Display`.
#[derive(Clone, PartialEq, Eq)]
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
}

impl fmt::Debug for SecretValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}
