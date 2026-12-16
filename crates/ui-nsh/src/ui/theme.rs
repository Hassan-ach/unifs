#![cfg_attr(test, allow(clippy::expect_used))]

use nsh_core::element::{AdaptiveColor, Tokens};

pub use nsh_base::theme;

pub const THEME: &str = include_str!("theme.json");

pub fn tokens(json: Option<&str>) -> Result<(Tokens, Vec<String>), String> {
    nsh_base::tokens_of(json.or(Some(THEME))).map(|tokens| (tokens, Vec::new()))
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
}
