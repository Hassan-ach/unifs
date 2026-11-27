#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::fs;

use unifs_provider_gdrive::parse_308_range;

#[test]
fn confirmed_offsets_cover_every_section_case() {
    let text =
        fs::read_to_string("tests/fixtures/308_range_rows.txt").expect("the fixture must exist");
    let mut rows = 0;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = line.split('|').collect();
        let [header, total, expected] = parts.as_slice() else {
            panic!("fixture row shape: {line}");
        };
        let header = if header.is_empty() { None } else { Some(*header) };
        let total: u64 = total.parse().expect("the total is numeric");
        if *expected == "session_missing" {
            let error = match parse_308_range(header, total) {
                Ok(_) => panic!("row must fail: {line}"),
                Err(error) => error,
            };
            assert_eq!(error.code(), "provider.upload.session_missing", "row: {line}");
        } else {
            let expected: u64 = expected.parse().expect("the offset is numeric");
            assert_eq!(
                parse_308_range(header, total).expect("the header parses"),
                expected,
                "row: {line}"
            );
        }
        rows += 1;
    }
    assert_eq!(rows, 10);
}
