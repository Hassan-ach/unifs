use super::*;

#[test]
fn every_port_error_has_a_stable_code_kind_and_message() {
    for error in [Error::IdentifiersExhausted, Error::DialogsFailed, Error::ClockFailed] {
        assert_eq!(error.kind(), ErrorKind::Transient);
        assert!(error.code().starts_with("ui."));
        assert!(error.message().ends_with('.'));
        assert_ne!(error.message(), catalog::GENERIC_MESSAGE);
    }
}

#[test]
fn the_three_codes_are_distinct() {
    let mut codes = vec![
        Error::IdentifiersExhausted.code(),
        Error::DialogsFailed.code(),
        Error::ClockFailed.code(),
    ];
    codes.sort_unstable();
    codes.dedup();
    assert_eq!(codes.len(), 3);
}
