use std::sync::{Arc, Mutex};

use reqwest::Client;
use unifs_provider_api::{
    AuthHost, ConnectedAccount, Error, ProviderFactory, ProviderFuture, ProviderId, StorageProvider,
};
use unifs_support::{Clock, Rng};
use zeroize::Zeroizing;

use crate::auth::Auth;
use crate::config::GDriveConfig;
use crate::credential_blob::CredentialBlob;
use crate::provider::GDriveProvider;

#[allow(dead_code)]
pub struct GDriveFactory {
    config: GDriveConfig,
    http: Client,
    clock: Arc<dyn Clock>,
    rng: Mutex<Box<dyn Rng + Send>>,
}

impl GDriveFactory {
    #[must_use]
    pub fn new(
        config: GDriveConfig,
        http: Client,
        clock: Arc<dyn Clock>,
        rng: Box<dyn Rng + Send>,
    ) -> Self {
        Self { config, http, clock, rng: Mutex::new(rng) }
    }
}

impl ProviderFactory for GDriveFactory {
    fn identify(&self) -> ProviderId {
        ProviderId::Gdrive
    }

    fn authorize<'a>(&'a self, _host: &'a dyn AuthHost) -> ProviderFuture<'a, ConnectedAccount> {
        Box::pin(async { Err(Error::internal()) })
    }

    fn restore(&self, credentials: &[u8]) -> Result<Box<dyn StorageProvider>, Error> {
        let blob = CredentialBlob::decode(credentials)?;
        let refresh_token = blob.refresh_token()?;
        let auth = Arc::new(Auth::new(
            Zeroizing::new(refresh_token.to_string()),
            self.config.client_id.clone(),
            self.config.client_secret.clone(),
            self.config.token_url(),
            self.http.clone(),
            Arc::clone(&self.clock),
        ));
        Ok(Box::new(GDriveProvider::new(auth)))
    }
}
