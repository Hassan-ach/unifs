//! Runtime-free helpers shared by the trait implementations.

use unifs_provider_api::{Error, ProviderFuture};

/// Every operation completes as an immediately ready future (spec §4).
pub(crate) fn ready<T: Send + 'static>(result: Result<T, Error>) -> ProviderFuture<'static, T> {
    Box::pin(std::future::ready(result))
}
