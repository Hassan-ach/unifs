#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

//! spec §5.3, §6.2 cases 8–10, §12: uploads stay hidden until finish, the stat
//! after finish reports the finish strings, the full read returns the bytes, and
//! the empty and `abc` digests match the checksum fixture.

mod common;

use md5::{Digest, Md5};
use unifs_testkit::{Outcome, Token};

/// Reads the checksum fixture: `name len digest-hex` (spec §12).
fn fixture() -> Vec<(&'static str, u64, [u8; 16])> {
    let text = std::include_str!("fixtures/checksum_vectors.txt");
    text.lines()
        .filter(|line| !line.is_empty())
        .map(|line| {
            let mut fields = line.split(' ');
            let name = fields.next().expect("fixture name");
            let len = fields.next().expect("fixture length").parse().expect("length parses");
            let hex = fields.next().expect("fixture digest");
            let digest: [u8; 16] = (0..16)
                .map(|index| {
                    u8::from_str_radix(&hex[index * 2..index * 2 + 2], 16).expect("hex byte")
                })
                .collect::<Vec<u8>>()
                .try_into()
                .expect("a digest is 16 bytes");
            let name = match name {
                "empty" => "empty",
                "abc" => "abc",
                other => panic!("unexpected fixture name {other}"),
            };
            (name, len, digest)
        })
        .collect()
}

#[test]
fn the_checksum_fixture_repeats_section_5_3() {
    let vectors = fixture();
    assert_eq!(vectors.len(), 2, "the fixture repeats section 5.3 and adds no rows");

    let (name, len, digest) = vectors[0];
    assert_eq!((name, len), ("empty", 0));
    assert_eq!(Md5::digest(b"").as_slice(), digest, "the empty digest is section 5.3's");

    let (name, len, digest) = vectors[1];
    assert_eq!((name, len), ("abc", 3));
    assert_eq!(Md5::digest(b"abc").as_slice(), digest, "the abc digest is section 5.3's");
}

#[test]
fn empty_and_short_uploads_finish_stat_and_checksum() {
    let (factory, host, account) = common::connect(common::standard_quota());
    let report = common::run_contract(common::contract_input(&factory, account));

    assert!(host.open_url_calls() == 0);
    assert_eq!(report.rows[7].case, "upload_empty");
    assert_eq!(report.rows[8].case, "upload_short");
    for index in [7, 8] {
        let row = &report.rows[index];
        assert_eq!(row.outcome, Outcome::Passed, "case {} passes: {row:?}", row.case);
        assert_eq!(row.detail, "ok");
        assert_eq!(row.expected, Token::Ok);
        assert_eq!(row.actual, Token::Ok);
    }
}

#[test]
fn an_unfinished_one_byte_session_stays_absent_from_find() {
    let (factory, _host, account) = common::connect(common::standard_quota());
    let report = common::run_contract(common::contract_input(&factory, account));

    let row = &report.rows[9];
    assert_eq!(row.case, "upload_hidden");
    assert_eq!(row.outcome, Outcome::Passed, "the hidden session is absent: {row:?}");
    assert_eq!(row.detail, "ok");
    assert_eq!(row.expected, Token::Ok);
    assert_eq!(row.actual, Token::Ok);
}
