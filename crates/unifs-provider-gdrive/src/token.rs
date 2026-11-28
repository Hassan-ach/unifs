use serde::Deserialize;
use unifs_provider_api::Error;
use zeroize::Zeroizing;

#[derive(Deserialize)]
pub(crate) struct TokenResponse {
    access_token: Option<Zeroizing<String>>,

    refresh_token: Option<Zeroizing<String>>,

    expires_in: Option<u64>,
}

pub(crate) struct Tokens {
    pub(crate) access_token: Zeroizing<String>,
    pub(crate) refresh_token: Zeroizing<String>,
    pub(crate) expires_in_seconds: u64,
}

pub(crate) type AccessGrant = (Zeroizing<String>, u64, Option<Zeroizing<String>>);

impl TokenResponse {
    pub(crate) fn parse(body: &str) -> Result<Self, Error> {
        serde_json::from_str(body).map_err(|_| Error::internal())
    }

    pub(crate) fn into_tokens(self) -> Result<Tokens, Error> {
        let access_token = self.access_token.unwrap_or_default();
        let refresh_token = self.refresh_token.unwrap_or_default();
        if access_token.is_empty() || refresh_token.is_empty() {
            return Err(Error::internal());
        }
        let expires_in_seconds = self.expires_in.ok_or_else(Error::internal)?;
        Ok(Tokens { access_token, refresh_token, expires_in_seconds })
    }

    pub(crate) fn into_access(self) -> Result<AccessGrant, Error> {
        let access_token = self.access_token.unwrap_or_default();
        let refresh_token = self.refresh_token;
        if access_token.is_empty() {
            return Err(Error::internal());
        }
        let expires_in_seconds = self.expires_in.ok_or_else(Error::internal)?;
        Ok((access_token, expires_in_seconds, refresh_token))
    }
}
