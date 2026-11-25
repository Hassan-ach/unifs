//! specs/unifs-provider-api.md §11 micro-feature 1: credentials and tokens.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use unifs_provider_api::{validate_credentials, validate_upload_token, Credentials, Error};

#[test]
fn credentials_accept_only_lengths_one_through_4096() {
    for len in [0usize, 1, 4096] {
        let bytes = vec![0xA5; len];
        let accepted = validate_credentials(&bytes);
        if len == 0 {
            assert_eq!(
                accepted.unwrap_err(),
                Error::credentials_empty(0, 4096),
                "specs/unifs-provider-api.md §4.1 credentials length"
            );
        } else {
            assert_eq!(accepted.unwrap().bytes(), bytes.as_slice());
        }
    }

    let too_long = vec![0xA5; 4097];
    assert_eq!(
        validate_credentials(&too_long).unwrap_err(),
        Error::credentials_too_long(4097, 4096),
        "specs/unifs-provider-api.md §5.1 credentials bound"
    );
}

#[test]
fn upload_tokens_accept_only_lengths_one_through_8192() {
    for len in [0usize, 1, 8192] {
        let bytes = vec![0x5A; len];
        let accepted = validate_upload_token(&bytes);
        if len == 0 {
            assert_eq!(
                accepted.unwrap_err(),
                Error::upload_token_empty(0, 8192),
                "specs/unifs-provider-api.md §4.1 token length"
            );
        } else {
            assert_eq!(accepted.unwrap().bytes(), bytes.as_slice());
        }
    }

    let too_long = vec![0x5A; 8193];
    assert_eq!(
        validate_upload_token(&too_long).unwrap_err(),
        Error::upload_token_too_long(8193, 8192),
        "specs/unifs-provider-api.md §5.1 token bound"
    );
}

#[test]
fn length_errors_use_the_length_detail_token() {
    // specs/unifs-provider-api.md §7.1: all four length codes use `length`.
    for error in [
        Error::credentials_empty(0, 4096),
        Error::credentials_too_long(4097, 4096),
        Error::upload_token_empty(0, 8192),
        Error::upload_token_too_long(8193, 8192),
    ] {
        assert_eq!(error.detail(), "length");
    }
}

#[test]
fn secrets_are_redacted_and_wipe_to_same_length_of_zeroes() {
    let credentials = Credentials::from_bytes(&[7, 8, 9]).unwrap();
    assert_eq!(format!("{credentials:?}"), "[redacted]");
    assert_eq!(format!("{:?}", validate_upload_token(&[1, 2]).unwrap()), "[redacted]");

    let mut clone = credentials.clone();
    assert_eq!(clone.bytes(), &[7, 8, 9]);
    clone.wipe();
    assert_eq!(clone.bytes(), &[0, 0, 0], "specs/unifs-provider-api.md §5.6");
    assert_eq!(credentials.bytes(), &[7, 8, 9], "each clone wipes its own bytes");
}
