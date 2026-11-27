use unifs_provider_api::{validate_display_identifier, DisplayIdentifier, Error};

#[must_use = "display identifier errors must be handled"]
pub fn pick_display_identifier(user: &serde_json::Value) -> Result<DisplayIdentifier, Error> {
    for field in ["emailAddress", "displayName", "permissionId"] {
        if let Some(text) = user.get(field).and_then(serde_json::Value::as_str) {
            if !text.is_empty() {
                return validate_display_identifier(text);
            }
        }
    }
    Err(Error::internal())
}
