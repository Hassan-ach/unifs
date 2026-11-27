use unifs_types::{AccountId, VaultId};

pub const SERVICE_NAME: &str = "unifs";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CredentialSlot {
    VaultKeys(VaultId),
    OAuthAccount { vault_id: VaultId, account_id: AccountId },
}

impl CredentialSlot {
    #[must_use]
    pub fn vault_keys(vault_id: VaultId) -> Self {
        Self::VaultKeys(vault_id)
    }

    #[must_use]
    pub fn oauth_account(vault_id: VaultId, account_id: AccountId) -> Self {
        Self::OAuthAccount { vault_id, account_id }
    }

    #[must_use]
    pub fn vault_id(&self) -> VaultId {
        match self {
            Self::VaultKeys(vault_id) | Self::OAuthAccount { vault_id, .. } => *vault_id,
        }
    }

    #[must_use]
    pub fn account_id(&self) -> Option<AccountId> {
        match self {
            Self::VaultKeys(_) => None,
            Self::OAuthAccount { account_id, .. } => Some(*account_id),
        }
    }

    #[must_use]
    pub fn logical_key(&self) -> String {
        format!("{SERVICE_NAME}/{}", self.store_user())
    }

    pub(crate) fn store_user(&self) -> String {
        match self {
            Self::VaultKeys(vault_id) => format!("{vault_id}/keys"),
            Self::OAuthAccount { vault_id, account_id } => {
                format!("{vault_id}/oauth/{account_id}")
            }
        }
    }
}
