use super::*;

#[test]
fn an_object_over_the_decode_limit_is_refused() {
    assert!(ensure_within_decode_limit(&[0_u8; 5], 4).is_err());
    assert!(ensure_within_decode_limit(&[0_u8; 4], 4).is_ok());
}
