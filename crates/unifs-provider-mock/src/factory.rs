//! Factory construction and the `ProviderFactory` port (spec §4.1, §4.2).

use std::sync::Arc;

use unifs_provider_api::{
    validate_capabilities, AuthHost, Clock, ConnectedAccount, Error, ProviderChecksumAlg,
    ProviderFactory, ProviderFuture, ProviderId, QuotaState, StorageProvider,
};

use crate::support::ready;

/// One in-memory factory. Two factories share no state (spec §1.2, §6.1).
#[derive(Clone)]
pub struct MockFactory;

/// Builds a factory from injected services and configuration (spec §4.1, §5.1).
pub fn build_factory(
    _clock: Arc<dyn Clock>,
    piece_alignment: u64,
    range_reads: bool,
    _initial_quota: QuotaState,
) -> Result<MockFactory, Error> {
    validate_capabilities(piece_alignment, ProviderChecksumAlg::Md5, range_reads)?;
    Ok(MockFactory)
}

impl ProviderFactory for MockFactory {
    fn identify(&self) -> ProviderId {
        ProviderId::Gdrive
    }

    fn authorize<'a>(&'a self, _host: &'a dyn AuthHost) -> ProviderFuture<'a, ConnectedAccount> {
        ready(Err(Error::internal()))
    }

    fn restore(&self, _credentials: &[u8]) -> Result<Box<dyn StorageProvider>, Error> {
        Err(Error::internal())
    }
}
