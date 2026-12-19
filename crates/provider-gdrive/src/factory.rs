use std::sync::{Arc, Mutex};

use oauth_kit::{
    await_callback, begin_loopback, close_session, default_loopback_port, generate_pkce,
    generate_state, Error as OauthError,
};
use provider_api::{
    validate_browser_url, AuthHost, ConnectedAccount, DisplayIdentifier, Error, ProviderFactory,
    ProviderFuture, ProviderId, StorageProvider,
};
use reqwest::Client;
use support::{Clock, Rng};
use url::Url;
use zeroize::Zeroizing;

use crate::auth::{expiry_instant, AccessToken, Auth, AuthConfig};
use crate::body::read_text;
use crate::config::GDriveConfig;
use crate::credential_blob::CredentialBlob;
use crate::display::pick_display_identifier;
use crate::error_map::{
    map_drive_error_with_retry, map_network_error, map_oauth_error, retry_after_from,
    DriveOperation,
};
use crate::provider::GDriveProvider;
use crate::rate_limit::UploadRateLimiter;
use crate::token::TokenResponse;

pub struct GDriveFactory {
    config: GDriveConfig,
    http: Client,
    clock: Arc<dyn Clock>,
    rng: Mutex<BoxedRng>,
}

struct BoxedRng(Box<dyn Rng + Send>);

impl Rng for BoxedRng {
    fn fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), support::Error> {
        self.0.fill_bytes(dest)
    }
}

impl GDriveFactory {
    #[must_use]
    pub fn new(
        config: GDriveConfig,
        http: Client,
        clock: Arc<dyn Clock>,
        rng: Box<dyn Rng + Send>,
    ) -> Self {
        Self { config, http, clock, rng: Mutex::new(BoxedRng(rng)) }
    }

    fn generate_flow_material(&self) -> Result<FlowMaterial, Error> {
        let mut rng = self.rng.lock().map_err(|_| Error::internal())?;
        let (verifier, challenge) =
            generate_pkce(&mut *rng).map_err(|error| oauth_error(&error))?;
        let state = generate_state(&mut *rng).map_err(|error| oauth_error(&error))?;
        Ok(FlowMaterial { verifier, challenge, state })
    }

    fn consent(&self, host: &dyn AuthHost) -> Result<Consent, Error> {
        let material = self.generate_flow_material()?;
        let verifier = secret_text(&material.verifier)?;
        let challenge = material.challenge.clone();
        let state_text = secret_text(&material.state)?;

        let cancel_flag = host.cancel_flag();
        let mut cancel = || cancel_flag.is_cancelled();

        let port = default_loopback_port(self.config.cancel_poll_interval_ms, host.clock())
            .map_err(|error| oauth_error(&error))?;
        let session = begin_loopback(&self.config.redirect_path, &mut cancel, Box::new(port))
            .map_err(|error| oauth_error(&error))?;
        let redirect_uri = session.redirect_uri();

        let url = self.authorization_url(&redirect_uri, &challenge, &state_text)?;
        if let Err(error) = host.open_url(url.as_str().as_bytes()) {
            close_session(session);
            return Err(error);
        }

        let code = match await_callback(
            session,
            &material.state,
            self.config.consent_timeout_ms,
            &mut cancel,
            host.clock(),
        ) {
            Ok(code) => code,
            Err(error) => return Err(oauth_error(&error)),
        };
        let code = secret_text(&code)?;
        Ok(Consent { code, verifier, redirect_uri })
    }

    fn authorization_url(
        &self,
        redirect_uri: &str,
        challenge: &str,
        state: &str,
    ) -> Result<Url, Error> {
        let mut url = Url::parse(&self.config.authorization_url())
            .map_err(|_| Error::authorize_url_invalid())?;
        url.query_pairs_mut()
            .append_pair("client_id", &self.config.client_id)
            .append_pair("redirect_uri", redirect_uri)
            .append_pair("response_type", "code")
            .append_pair("scope", "https://www.googleapis.com/auth/drive.file")
            .append_pair("access_type", "offline")
            .append_pair("prompt", "consent")
            .append_pair("code_challenge", challenge)
            .append_pair("code_challenge_method", "S256")
            .append_pair("state", state);
        validate_browser_url(url.as_str().as_bytes())?;
        Ok(url)
    }

    async fn exchange_code(
        &self,
        code: &str,
        redirect_uri: &str,
        verifier: &str,
    ) -> Result<crate::token::Tokens, Error> {
        let form = [
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", redirect_uri),
            ("client_id", self.config.client_id.as_str()),
            ("client_secret", self.config.client_secret.as_str()),
            ("code_verifier", verifier),
        ];
        let response = self
            .http
            .post(self.config.token_url())
            .form(&form)
            .send()
            .await
            .map_err(|_| map_network_error(DriveOperation::Other))?;
        let status = response.status().as_u16();
        let body = Zeroizing::new(read_text(response).await?);
        if !(200..300).contains(&status) {
            return Err(crate::error_map::map_token_exchange_error(body.as_str()));
        }
        TokenResponse::parse(body.as_str())?.into_tokens()
    }

    async fn display_identifier(&self, access_token: &str) -> Result<DisplayIdentifier, Error> {
        let url = self
            .config
            .api_url("/drive/v3/about?fields=user(emailAddress,displayName,permissionId)");
        let response = self
            .http
            .get(url)
            .bearer_auth(access_token)
            .send()
            .await
            .map_err(|_| map_network_error(DriveOperation::Other))?;
        let status = response.status().as_u16();
        let retry_after = retry_after_from(&response);
        let body = read_text(response).await?;
        if !(200..300).contains(&status) {
            return Err(map_drive_error_with_retry(
                status,
                retry_after,
                &body,
                DriveOperation::Other,
            ));
        }
        let value: serde_json::Value =
            serde_json::from_str(&body).map_err(|_| Error::internal())?;
        let user = value.get("user").ok_or_else(Error::internal)?;
        pick_display_identifier(user)
    }

    fn build_auth(
        &self,
        refresh_token: Zeroizing<String>,
        initial_access: Option<AccessToken>,
        credential_update: Option<Arc<dyn provider_api::CredentialUpdate>>,
    ) -> Arc<Auth> {
        Arc::new(Auth::new(AuthConfig {
            refresh_token,
            client_id: self.config.client_id.clone(),
            client_secret: self.config.client_secret.clone(),
            token_url: self.config.token_url(),
            revocation_url: self.config.revocation_url(),
            http: self.http.clone(),
            clock: Arc::clone(&self.clock),
            initial_access,
            credential_update,
        }))
    }

    fn build_provider(
        &self,
        refresh_token: Zeroizing<String>,
        initial_access: Option<AccessToken>,
        credential_update: Option<Arc<dyn provider_api::CredentialUpdate>>,
    ) -> Box<dyn StorageProvider> {
        let auth = self.build_auth(refresh_token, initial_access, credential_update);
        let rate_limit = Arc::new(UploadRateLimiter::new(Arc::clone(&self.clock)));
        Box::new(GDriveProvider::new(auth, self.config.clone(), self.http.clone(), rate_limit))
    }

    async fn revoke_grant(&self, refresh_token: Zeroizing<String>) {
        if let Err(error) = self.build_auth(refresh_token, None, None).revoke().await {
            tracing::warn!(code = error.code(), "gdrive.authorize.revoke_after_cancel_failed");
        }
    }
}

impl ProviderFactory for GDriveFactory {
    fn identify(&self) -> ProviderId {
        ProviderId::Gdrive
    }

    fn authorize<'a>(&'a self, host: &'a dyn AuthHost) -> ProviderFuture<'a, ConnectedAccount> {
        Box::pin(async move {
            let consent = self.consent(host)?;
            let tokens =
                self.exchange_code(&consent.code, &consent.redirect_uri, &consent.verifier).await?;
            drop(consent);
            if host.cancel_flag().is_cancelled() {
                self.revoke_grant(tokens.refresh_token).await;
                return Err(Error::cancelled());
            }
            let display = self.display_identifier(tokens.access_token.as_str()).await?;
            if host.cancel_flag().is_cancelled() {
                self.revoke_grant(tokens.refresh_token).await;
                return Err(Error::cancelled());
            }
            let blob = CredentialBlob::encode_refresh_token(tokens.refresh_token.as_str())?;
            let now_ms = self.clock.now().map_err(|_| Error::internal())?.unix_ms;
            let expires_at_ms = expiry_instant(now_ms, tokens.expires_in_seconds)?;

            let provider = self.build_provider(
                tokens.refresh_token,
                Some(AccessToken::new(tokens.access_token, expires_at_ms)),
                None,
            );
            Ok(ConnectedAccount {
                display_identifier: display,
                credentials: provider_api::Credentials::from_bytes(blob.bytes())?,
                provider,
            })
        })
    }

    fn restore(&self, credentials: &[u8]) -> Result<Box<dyn StorageProvider>, Error> {
        self.restore_with_credential_update(credentials, None)
    }

    fn restore_with_credential_update(
        &self,
        credentials: &[u8],
        update: Option<Arc<dyn provider_api::CredentialUpdate>>,
    ) -> Result<Box<dyn StorageProvider>, Error> {
        let blob = CredentialBlob::decode(credentials)?;
        let refresh_token = Zeroizing::new(blob.refresh_token().to_owned());
        Ok(self.build_provider(refresh_token, None, update))
    }
}

struct FlowMaterial {
    verifier: oauth_kit::SecretValue,
    challenge: String,
    state: oauth_kit::SecretValue,
}

struct Consent {
    code: Zeroizing<String>,
    verifier: Zeroizing<String>,
    redirect_uri: String,
}

fn secret_text(value: &oauth_kit::SecretValue) -> Result<Zeroizing<String>, Error> {
    std::str::from_utf8(value.bytes())
        .map(|text| Zeroizing::new(text.to_owned()))
        .map_err(|_| Error::internal())
}

fn oauth_error(error: &OauthError) -> Error {
    map_oauth_error(error)
}
