#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use unifs_provider_api::ErrorKind;
use unifs_provider_gdrive::parse_308_range;

#[test]
fn confirmed_offsets_cover_every_section_case() {
    let cases = [
        (None, 0_u64, Ok(0_u64)),
        (Some("bytes=0-0"), 1, Ok(1)),
        (Some("bytes=0-262143"), 262_144, Ok(262_144)),
        (Some("bytes=0-262143"), 1_000_000, Ok(262_144)),
        (Some("bytes=0-"), 10, Err("provider.upload.session_missing")),
        (Some("bytes=0-x"), 10, Err("provider.upload.session_missing")),
        (Some("bytes=1-2"), 10, Err("provider.upload.session_missing")),
        (Some("bytes 0-1"), 10, Err("provider.upload.session_missing")),
        (Some("bytes=0-18446744073709551615"), u64::MAX, Err("provider.upload.session_missing")),
    ];
    for (header, total, expected) in cases {
        let result = parse_308_range(header, total);
        match expected {
            Ok(offset) => assert_eq!(result.expect("the header parses"), offset, "{header:?}"),
            Err(code) => {
                let error = result.expect_err("the header must fail");
                assert_eq!(error.code(), code, "{header:?}");
                assert_eq!(unifs_provider_api::error_kind_of(&error), ErrorKind::NotFound);
            }
        }
    }
}
