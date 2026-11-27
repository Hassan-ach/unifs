use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use reqwest::Client;
use unifs_provider_api::Error;
use unifs_support::Clock;
use zeroize::Zeroizing;

#[allow(dead_code)]
pub(crate) struct Auth {
    pub(crate) refresh_token: Zeroizing<String>,
    pub(crate) client_id: String,
    pub(crate) client_secret: String,
    pub(crate) token_url: String,
    pub(crate) http: Client,
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) revoked: AtomicBool,
}

impl Auth {
    pub(crate) fn new(
        refresh_token: Zeroizing<String>,
        client_id: String,
        client_secret: String,
        token_url: String,
        http: Client,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            refresh_token,
            client_id,
            client_secret,
            token_url,
            http,
            clock,
            revoked: AtomicBool::new(false),
        }
    }

    pub(crate) fn is_revoked(&self) -> bool {
        self.revoked.load(Ordering::SeqCst)
    }

    pub(crate) fn require_access(&self) -> Result<(), Error> {
        if self.is_revoked() {
            Err(Error::auth_expired())
        } else {
            Ok(())
        }
    }
}
