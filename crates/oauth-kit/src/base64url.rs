use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;

#[must_use]
pub(crate) fn base64url_no_pad(input: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(input)
}

#[cfg(test)]
mod tests {

    use std::fs;

    use super::base64url_no_pad;

    fn hex_bytes(hex: &str) -> Vec<u8> {
        hex.as_bytes()
            .chunks(2)
            .map(|pair| {
                let text = std::str::from_utf8(pair).expect("fixture pairs are ASCII");
                u8::from_str_radix(text, 16).expect("fixture holds hexadecimal")
            })
            .collect()
    }

    #[test]
    fn fixture_vectors() {
        let text = fs::read_to_string("tests/fixtures/base64url_vectors.txt")
            .expect("the fixture must exist");
        let mut rows = 0;
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (input_hex, expected) =
                line.split_once('|').expect("fixture rows are pipe-separated");
            let input = hex_bytes(input_hex);
            assert_eq!(base64url_no_pad(&input), expected, "input {input_hex}");
            rows += 1;
        }
        assert_eq!(rows, 8, "the fixture must hold every RFC 4648 vector");
    }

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

    #[test]
    fn output_length_matches_formula() {
        for length in 0..64_u32 {
            let input: Vec<u8> = vec![0xAB; length as usize];
            let encoded = base64url_no_pad(&input);
            let expected = (length * 8).div_ceil(6);
            assert_eq!(encoded.len() as u32, expected, "length {length}");
        }
    }
}
