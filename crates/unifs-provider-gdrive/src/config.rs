pub const GDRIVE_PIECE_ALIGNMENT: u64 = 262_144;

pub const GDRIVE_API_BASE_URL: &str = "https://www.googleapis.com";
pub const GDRIVE_TOKEN_BASE_URL: &str = "https://oauth2.googleapis.com";
pub const GDRIVE_CONSENT_BASE_URL: &str = "https://accounts.google.com";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderNames {
    pub root: String,

    pub data: String,

    pub vault: String,

    pub recovery: String,
}

impl Default for FolderNames {
    fn default() -> Self {
        Self {
            root: "Unifs".to_owned(),
            data: "Data".to_owned(),
            vault: "Vault".to_owned(),
            recovery: "Recovery".to_owned(),
        }
    }
}

#[derive(Clone)]
pub struct GDriveConfig {
    pub api_base_url: String,

    pub token_base_url: String,

    pub consent_base_url: String,

    pub client_id: String,

    pub client_secret: String,

    pub folders: FolderNames,

    pub consent_timeout_ms: u64,

    pub cancel_poll_interval_ms: u64,

    pub redirect_path: String,
}

impl std::fmt::Debug for GDriveConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GDriveConfig")
            .field("api_base_url", &self.api_base_url)
            .field("token_base_url", &self.token_base_url)
            .field("consent_base_url", &self.consent_base_url)
            .field("client_id", &self.client_id)
            .field("client_secret", &"[redacted]")
            .field("folders", &self.folders)
            .field("consent_timeout_ms", &self.consent_timeout_ms)
            .field("cancel_poll_interval_ms", &self.cancel_poll_interval_ms)
            .field("redirect_path", &self.redirect_path)
            .finish()
    }
}

impl GDriveConfig {
    #[must_use]
    pub fn new(client_id: impl Into<String>, client_secret: impl Into<String>) -> Self {
        Self {
            api_base_url: GDRIVE_API_BASE_URL.to_owned(),
            token_base_url: GDRIVE_TOKEN_BASE_URL.to_owned(),
            consent_base_url: GDRIVE_CONSENT_BASE_URL.to_owned(),
            client_id: client_id.into(),
            client_secret: client_secret.into(),
            folders: FolderNames::default(),
            consent_timeout_ms: unifs_oauth_kit::CONSENT_TIMEOUT_DEFAULT_MS,
            cancel_poll_interval_ms: unifs_oauth_kit::CANCEL_POLL_INTERVAL_DEFAULT_MS,
            redirect_path: "/oauth/callback".to_owned(),
        }
    }

    #[must_use]
    pub fn api_url(&self, path: &str) -> String {
        format!("{}{}", self.api_base_url.trim_end_matches('/'), path)
    }

    #[must_use]
    pub fn token_url(&self) -> String {
        format!("{}/token", self.token_base_url.trim_end_matches('/'))
    }

    #[must_use]
    pub fn revocation_url(&self) -> String {
        format!("{}/revoke", self.token_base_url.trim_end_matches('/'))
    }

    #[must_use]
    pub fn authorization_url(&self) -> String {
        format!("{}/o/oauth2/v2/auth", self.consent_base_url.trim_end_matches('/'))
    }
}
