use std::fmt;
use std::sync::Arc;

use unifs_provider_api::{ProviderFactory, StorageProvider};

use crate::error::Error;

pub const PREFIX_MAX_LEN: usize = 16;

pub const PAGE_CAP_MAX: u64 = 10_000;

pub struct ContractInput {
    pub factory: Arc<dyn ProviderFactory>,

    pub provider: Box<dyn StorageProvider>,

    pub credentials: Vec<u8>,

    pub prefix: Vec<u8>,

    pub page_cap: u64,
}

fn is_prefix_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-')
}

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
        f.debug_struct("ContractInput")
            .field("factory", &"ProviderFactory")
            .field("provider", &"StorageProvider")
            .field("credentials", &"[redacted]")
            .field("prefix", &String::from_utf8_lossy(&self.prefix))
            .field("page_cap", &self.page_cap)
            .finish()
    }
}
