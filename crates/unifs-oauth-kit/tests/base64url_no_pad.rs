//! Known-answer vectors for base64url without padding (spec §11 item 3, §5.2).
//!
//! RFC 4648 section 10 vectors with `-` and `_` substitution, plus the
//! `FB FF` case which gives `-_8`.

use unifs_oauth_kit::base64url_no_pad;

#[test]
fn rfc_4648_vectors() {
    let cases: &[(&[u8], &str)] = &[
        (b"", ""),
        (b"f", "Zg"),
        (b"fo", "Zm8"),
        (b"foo", "Zm9v"),
        (b"foob", "Zm9vYg"),
        (b"fooba", "Zm9vYmE"),
        (b"foobar", "Zm9vYmFy"),
        (&[0xFB, 0xFF], "-_8"),
    ];
    for (input, expected) in cases {
        assert_eq!(&base64url_no_pad(input), expected, "input {input:02x?}");
    }
}

/// No padding character ever appears in an output (§5.2).
#[test]
fn output_never_contains_padding() {
    for length in 0..64_u32 {
        let input: Vec<u8> = (0..length).map(|i| (i % 251) as u8).collect();
        let encoded = base64url_no_pad(&input);
        assert!(!encoded.contains('='), "padding in {encoded}");
        assert!(!encoded.contains('+'), "standard alphabet in {encoded}");
        assert!(!encoded.contains('/'), "standard alphabet in {encoded}");
        assert!(
            encoded.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'),
            "foreign character in {encoded}"
        );
    }
}

/// Output length follows ceil(n * 8 / 6) characters (§5.2).
#[test]
fn output_length_matches_formula() {
    for length in 0..64_u32 {
        let input: Vec<u8> = vec![0xAB; length as usize];
        let encoded = base64url_no_pad(&input);
        let expected = (length * 8).div_ceil(6);
        assert_eq!(encoded.len() as u32, expected, "length {length}");
    }
}
