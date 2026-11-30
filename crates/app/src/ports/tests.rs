use super::*;

#[test]
fn system_clock_returns_a_valid_timestamp() {
    assert!(SystemClock.now().is_ok());
}

#[test]
fn app_rng_is_cloneable_and_fills_bytes() {
    let mut first = AppRng::system();
    let mut second = first.clone();
    let mut bytes = [0u8; 16];
    assert!(first.fill_bytes(&mut bytes).is_ok());
    assert!(second.fill_bytes(&mut bytes).is_ok());
}
