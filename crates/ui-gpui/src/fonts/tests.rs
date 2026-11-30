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
