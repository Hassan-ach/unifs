#![cfg_attr(test, allow(clippy::expect_used))]

use nsh_core::element::{AdaptiveColor, Tokens};

pub use nsh_base::theme;

pub const THEME: &str = include_str!("theme.json");

pub fn tokens(json: Option<&str>) -> Result<(Tokens, Vec<String>), String> {
    compiled_tokens(json).map(|tokens| (tokens, Vec::new()))
}

pub fn compiled_tokens(json: Option<&str>) -> Result<Tokens, String> {
    nsh_base::tokens_of(json.or(Some(THEME)))
}

pub fn success() -> AdaptiveColor {
    theme().color("success").unwrap_or(theme().primary)
}

#[cfg(test)]
mod tests {
    #[test]
    fn theme_file_parses() {
        nsh_base::tokens_of(Some(super::THEME)).expect("theme json");
    }

    #[test]
    fn compiled_tokens_differ_from_nsh_default() {
        let app = super::compiled_tokens(None).expect("app theme");
        let default = nsh_base::tokens_of(None).expect("default theme");
        assert_ne!(format!("{app:?}"), format!("{default:?}"));
    }
}
