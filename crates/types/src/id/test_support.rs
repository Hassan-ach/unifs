use super::ProviderObjectId;

impl ProviderObjectId {
    pub(crate) fn from_decoded_string(s: String) -> Self {
        Self(s)
    }
}
