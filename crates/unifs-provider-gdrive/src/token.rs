use serde::Deserialize;
use unifs_provider_api::Error;

#[derive(Deserialize)]
pub(crate) struct TokenResponse {
    access_token: Option<String>,

    refresh_token: Option<String>,

    expires_in: Option<u64>,
}

pub(crate) struct Tokens {
    pub(crate) access_token: zeroize::Zeroizing<String>,
    pub(crate) refresh_token: zeroize::Zeroizing<String>,
    pub(crate) expires_in_seconds: u64,
}

impl TokenResponse {
    pub(crate) fn parse(body: &str) -> Result<Self, Error> {
        serde_json::from_str(body).map_err(|_| Error::internal())
    }

    pub(crate) fn into_tokens(self) -> Result<Tokens, Error> {
        let access =
            self.access_token.filter(|token| !token.is_empty()).ok_or_else(Error::internal)?;
        let refresh =
            self.refresh_token.filter(|token| !token.is_empty()).ok_or_else(Error::internal)?;
        let expires_in_seconds = self.expires_in.ok_or_else(Error::internal)?;
        Ok(Tokens {
            access_token: zeroize::Zeroizing::new(access),
            refresh_token: zeroize::Zeroizing::new(refresh),
            expires_in_seconds,
        })
    }

    pub(crate) fn into_access(self) -> Result<(zeroize::Zeroizing<String>, u64), Error> {
        use zeroize::Zeroize;
        let access =
            self.access_token.filter(|token| !token.is_empty()).ok_or_else(Error::internal)?;
        let expires_in_seconds = self.expires_in.ok_or_else(Error::internal)?;
        if let Some(mut refresh_token) = self.refresh_token {
            refresh_token.zeroize();
        }
        Ok((zeroize::Zeroizing::new(access), expires_in_seconds))
    }
}
