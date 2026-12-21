use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use provider_api::{CredentialUpdate, Error};
use reqwest::{Client, RequestBuilder, Response};
use support::Clock;
use tokio::sync::Mutex;
use zeroize::Zeroizing;

use crate::body::read_text;
use crate::error_map::{map_network_error, map_token_exchange_error, DriveOperation};
use crate::token::TokenResponse;

const PROACTIVE_REFRESH_WINDOW_MS: i64 = 60_000;

#[derive(Clone)]
pub(crate) struct AccessToken {
    value: Zeroizing<String>,
    expires_at_ms: i64,
}

impl AccessToken {
    pub(crate) fn new(value: Zeroizing<String>, expires_at_ms: i64) -> Self {
        Self { value, expires_at_ms }
    }

    fn is_fresh(&self, now_ms: i64) -> bool {
        self.expires_at_ms.saturating_sub(now_ms) > PROACTIVE_REFRESH_WINDOW_MS
    }
}

#[derive(Default)]
struct TokenState {
    access: Option<AccessToken>,
    refresh_token: Zeroizing<String>,
}

pub(crate) struct Auth {
    client_id: String,
    client_secret: String,
    token_url: String,
    revocation_url: String,
    http: Client,
    clock: Arc<dyn Clock>,
    state: Mutex<TokenState>,
    credential_update: Option<Arc<dyn CredentialUpdate>>,
    revoked: AtomicBool,
}

pub(crate) struct AuthConfig {
    pub(crate) refresh_token: Zeroizing<String>,
    pub(crate) client_id: String,
    pub(crate) client_secret: String,
    pub(crate) token_url: String,
    pub(crate) revocation_url: String,
    pub(crate) http: Client,
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) initial_access: Option<AccessToken>,
    pub(crate) credential_update: Option<Arc<dyn CredentialUpdate>>,
}

impl Auth {
    pub(crate) fn new(config: AuthConfig) -> Self {
        Self {
            client_id: config.client_id,
            client_secret: config.client_secret,
            token_url: config.token_url,
            revocation_url: config.revocation_url,
            http: config.http,
            clock: config.clock,
            state: Mutex::new(TokenState {
                access: config.initial_access,
                refresh_token: config.refresh_token,
            }),
            credential_update: config.credential_update,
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

    pub(crate) async fn revoke(&self) -> Result<(), Error> {
        if self.is_revoked() {
            return Ok(());
        }
        let refresh_token = self.state.lock().await.refresh_token.clone();
        let form = [("token", refresh_token.as_str())];
        let response = self
            .http
            .post(&self.revocation_url)
            .form(&form)
            .send()
            .await
            .map_err(|_| map_network_error(DriveOperation::Other))?;
        let status = response.status().as_u16();
        if status == 429 {
            return Err(Error::rate_limited(None));
        }
        if !(200..300).contains(&status) {
            return Err(Error::transient());
        }
        self.revoked.store(true, Ordering::SeqCst);
        Ok(())
    }

    pub(crate) async fn execute<F>(&self, build: F) -> Result<Response, Error>
    where
        F: Fn(&str) -> RequestBuilder,
    {
        let token = self.access_token().await?;
        let response = build(token.as_str())
            .send()
            .await
            .map_err(|_| map_network_error(DriveOperation::Other))?;
        if response.status().as_u16() != 401 {
            return Ok(response);
        }

        let refreshed = self.refresh_after_unauthorized(token.as_str()).await?;
        tracing::debug!("drive.request_retried_after_token_refresh");
        let retried = build(refreshed.as_str())
            .send()
            .await
            .map_err(|_| map_network_error(DriveOperation::Other))?;
        if retried.status().as_u16() == 401 {
            return Err(Error::auth_expired());
        }
        Ok(retried)
    }

    pub(crate) async fn access_token(&self) -> Result<Zeroizing<String>, Error> {
        self.require_access()?;
        let now_ms = self.now_ms()?;
        let mut state = self.state.lock().await;
        if let Some(access) = &state.access {
            if access.is_fresh(now_ms) {
                return Ok(access.value.clone());
            }
        }
        self.refresh_in_state(&mut state, now_ms).await
    }

    pub(crate) async fn refresh_after_unauthorized(
        &self,
        stale: &str,
    ) -> Result<Zeroizing<String>, Error> {
        self.require_access()?;
        let now_ms = self.now_ms()?;
        let mut state = self.state.lock().await;
        if let Some(access) = &state.access {
            if access.value.as_str() != stale && access.is_fresh(now_ms) {
                return Ok(access.value.clone());
            }
        }
        self.refresh_in_state(&mut state, now_ms).await
    }

    async fn refresh_in_state(
        &self,
        state: &mut TokenState,
        now_ms: i64,
    ) -> Result<Zeroizing<String>, Error> {
        let response = {
            let form = [
                ("grant_type", "refresh_token"),
                ("refresh_token", state.refresh_token.as_str()),
                ("client_id", self.client_id.as_str()),
                ("client_secret", self.client_secret.as_str()),
            ];
            self.http
                .post(&self.token_url)
                .form(&form)
                .send()
                .await
                .map_err(|_| map_network_error(DriveOperation::Other))?
        };
        let status = response.status().as_u16();
        let body = Zeroizing::new(read_text(response).await?);
        if !(200..300).contains(&status) {
            return Err(map_token_exchange_error(body.as_str()));
        }
        let (access, expires_in_seconds, rotated) =
            TokenResponse::parse(body.as_str())?.into_access()?;
        if let Some(rotated) = rotated {
            let blob =
                crate::credential_blob::CredentialBlob::encode_refresh_token(rotated.as_str())
                    .map_err(|_| Error::internal())?;
            if let Some(update) = &self.credential_update {
                update.update(blob.bytes()).map_err(|_| Error::transient())?;
            }
            state.refresh_token = rotated;
        }
        let expires_at_ms = expiry_instant(now_ms, expires_in_seconds)?;
        let access = AccessToken::new(access, expires_at_ms);
        let value = access.value.clone();
        state.access = Some(access);
        Ok(value)
    }

    fn now_ms(&self) -> Result<i64, Error> {
        Ok(self.clock.now().map_err(|_| Error::internal())?.unix_ms)
    }
}

pub(crate) fn expiry_instant(now_ms: i64, expires_in_seconds: u64) -> Result<i64, Error> {
    let millis = i64::try_from(expires_in_seconds)
        .ok()
        .and_then(|seconds| seconds.checked_mul(1_000))
        .ok_or_else(Error::internal)?;
    now_ms.checked_add(millis).ok_or_else(Error::internal)
}
