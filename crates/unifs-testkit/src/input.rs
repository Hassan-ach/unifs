//! The suite's input and its rules (specs/unifs-testkit.md §5.3, §6.2, §9).

use std::fmt;
use std::sync::Arc;

use unifs_provider_api::{ProviderFactory, StorageProvider};

use crate::error::Error;

/// The longest accepted prefix (spec §5.3).
pub const PREFIX_MAX_LEN: usize = 16;

/// The largest accepted page cap (spec §5.3).
pub const PAGE_CAP_MAX: u64 = 10_000;

/// The factory, a connected provider, and the suite's knobs (spec §5.3).
pub struct ContractInput {
    /// The factory that authorized `provider`; `identify` and `restore` use it.
    pub factory: Arc<dyn ProviderFactory>,
    /// A connected storage provider. Authorization has already succeeded.
    pub provider: Box<dyn StorageProvider>,
    /// The credential bytes passed to restore. The suite does not check their length.
    pub credentials: Vec<u8>,
    /// 1 to 16 bytes, each an ASCII letter, digit, `.`, `_`, or `-`.
    pub prefix: Vec<u8>,
    /// Integer from 1 to 10000. The standard input uses 1000.
    pub page_cap: u64,
}

/// Whether one prefix byte is an ASCII letter, digit, `.`, `_`, or `-` (spec §5.3).
fn is_prefix_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-')
}

/// Checks the prefix and the page cap before any provider call (spec §6.2).
pub(crate) fn validate_input(input: &ContractInput) -> Result<(), Error> {
    let prefix_ok = !input.prefix.is_empty()
        && input.prefix.len() <= PREFIX_MAX_LEN
        && input.prefix.iter().all(|byte| is_prefix_byte(*byte));
    if !prefix_ok {
        return Err(Error::InputPrefix);
    }
    if input.page_cap == 0 || input.page_cap > PAGE_CAP_MAX {
        return Err(Error::InputPageCap { page_cap: input.page_cap });
    }
    Ok(())
}

impl fmt::Debug for ContractInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The prefix and the page cap only; the credential bytes are redacted (spec §9).
        f.debug_struct("ContractInput")
            .field("factory", &"ProviderFactory")
            .field("provider", &"StorageProvider")
            .field("credentials", &"[redacted]")
            .field("prefix", &String::from_utf8_lossy(&self.prefix))
            .field("page_cap", &self.page_cap)
            .finish()
    }
}
