//! Bundled static font instances.
//!
//! The pinned text backends select a face and may render only the default
//! instance of a variable font, so each required weight is embedded as a
//! static instance. Family presence is verified after registration because the
//! Linux font database can reject a face without reporting an error.

use std::borrow::Cow;

use gpui_kit::App;

pub const SYNE: &str = "Syne";
pub const ONEST: &str = "Onest";
pub const JETBRAINS_MONO: &str = "JetBrains Mono";

const SYNE_BOLD: &[u8] = include_bytes!("../assets/fonts/syne/Syne-Bold.ttf");
const ONEST_REGULAR: &[u8] = include_bytes!("../assets/fonts/onest/Onest-Regular.ttf");
const ONEST_MEDIUM: &[u8] = include_bytes!("../assets/fonts/onest/Onest-Medium.ttf");
const JB_MONO_MEDIUM: &[u8] =
    include_bytes!("../assets/fonts/jetbrains-mono/JetBrainsMono-Medium.ttf");

/// Families that must be present after registration.
pub const REQUIRED_FAMILIES: [&str; 3] = [SYNE, ONEST, JETBRAINS_MONO];

/// Register the bundled static instances and verify every required family.
///
/// Returns the names that were requested but not found. An empty result means
/// the bundle is usable; the caller decides how to surface a failure.
pub fn install(cx: &mut App) -> Vec<&'static str> {
    let registered = cx
        .text_system()
        .add_fonts(vec![
            Cow::Borrowed(SYNE_BOLD),
            Cow::Borrowed(ONEST_REGULAR),
            Cow::Borrowed(ONEST_MEDIUM),
            Cow::Borrowed(JB_MONO_MEDIUM),
        ])
        .is_ok();
    if !registered {
        return REQUIRED_FAMILIES.to_vec();
    }
    let available = cx.text_system().all_font_names();
    REQUIRED_FAMILIES
        .into_iter()
        .filter(|family| !available.iter().any(|name| name == family))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_bundled_face_is_embedded() {
        for (name, bytes) in [
            ("Syne-Bold", SYNE_BOLD),
            ("Onest-Regular", ONEST_REGULAR),
            ("Onest-Medium", ONEST_MEDIUM),
            ("JetBrainsMono-Medium", JB_MONO_MEDIUM),
        ] {
            assert!(bytes.len() > 10_000, "{name} looks truncated");
            assert!(
                bytes.starts_with(&[0x00, 0x01, 0x00, 0x00])
                    || bytes.starts_with(b"OTTO")
                    || bytes.starts_with(b"true"),
                "{name} is not a TrueType/OpenType face"
            );
        }
    }
}
