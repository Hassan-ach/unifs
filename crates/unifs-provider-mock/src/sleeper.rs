use unifs_provider_api::ProviderFuture;

pub const AUTHORIZE_CANCEL_POLL_MS: u64 = 1_000;

pub trait Sleeper: Send + Sync {
    fn sleep(&self, millis: u64) -> ProviderFuture<'static, ()>;
}
