use provider_api::{validate_display_identifier, DisplayIdentifier, Error};

const DISPLAY_FIELDS: [&str; 3] = ["emailAddress", "displayName", "permissionId"];

#[must_use = "display identifier errors must be handled"]
pub fn pick_display_identifier(user: &serde_json::Value) -> Result<DisplayIdentifier, Error> {
    let mut last_error = None;
    for field in DISPLAY_FIELDS {
        let Some(text) = user.get(field).and_then(serde_json::Value::as_str) else {
            continue;
        };
        if text.is_empty() {
            continue;
        }
        match validate_display_identifier(text) {
            Ok(identifier) => return Ok(identifier),
            Err(error) => last_error = Some(error),
        }
    }
    match last_error {
        Some(error) => Err(error),
        None => Err(Error::internal()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn over_long() -> String {
        "é".repeat(161)
    }

    #[test]
    fn an_over_long_multibyte_email_falls_back_to_the_display_name() {
        let user = serde_json::json!({
            "emailAddress": over_long(),
            "displayName": "User Name",
            "permissionId": "permission-1"
        });
        assert_eq!(
            pick_display_identifier(&user).map(|identifier| identifier.as_str().to_owned()),
            Ok("User Name".to_owned())
        );
    }

    #[test]
    fn all_invalid_fields_return_the_last_validation_error() {
        let user = serde_json::json!({
            "emailAddress": over_long(),
            "displayName": over_long(),
            "permissionId": over_long()
        });
        assert_eq!(pick_display_identifier(&user).err(), Some(Error::display_identifier_invalid()));
    }
}
