use unifs_provider_api::{Error, ProviderFuture};

pub(crate) fn ready<T: Send + 'static>(result: Result<T, Error>) -> ProviderFuture<'static, T> {
    Box::pin(std::future::ready(result))
}
