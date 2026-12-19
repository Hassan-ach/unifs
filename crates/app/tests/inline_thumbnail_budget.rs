#![allow(clippy::expect_used, clippy::panic)]

use media::{render_thumbnail, ThumbnailPolicy};
use support::AppConfig;
use types::THUMBNAIL_MAX_BYTES;
use vault::INLINE_THUMBNAIL_BUDGET_BYTES;

const LANDSCAPE_PNG: &[u8] = include_bytes!("../../media/tests/fixtures/landscape.png");
const ORIENTATION_JPEG: &[u8] = include_bytes!("../../media/tests/fixtures/orientation_6.jpg");

fn policy() -> ThumbnailPolicy {
    ThumbnailPolicy::from_config(160).expect("the default edge is accepted")
}

fn decode_limit() -> usize {
    usize::try_from(AppConfig::defaults().vault_decode_limit_bytes()).expect("the limit fits")
}

#[test]
fn the_budget_is_a_quarter_of_the_default_decode_limit() {
    assert_eq!(INLINE_THUMBNAIL_BUDGET_BYTES * 4, decode_limit());
}

#[test]
fn measured_thumbnails_justify_the_budget() {
    let cap_sized_in_budget = INLINE_THUMBNAIL_BUDGET_BYTES / THUMBNAIL_MAX_BYTES;
    let cap_sized_in_decode_limit = decode_limit() / THUMBNAIL_MAX_BYTES;
    assert_eq!(cap_sized_in_budget, 4096);
    assert_eq!(cap_sized_in_decode_limit, 16384);
    assert_eq!(cap_sized_in_budget * 4, cap_sized_in_decode_limit);

    let mut worst = 0usize;
    for fixture in [LANDSCAPE_PNG, ORIENTATION_JPEG] {
        let thumbnail = render_thumbnail(fixture, &policy()).expect("the fixture renders");
        let size = thumbnail.bytes().len();
        assert!(size > 0 && size <= THUMBNAIL_MAX_BYTES, "measured {size} bytes");
        worst = worst.max(size);
    }
    assert!(worst < THUMBNAIL_MAX_BYTES, "a real thumbnail stays below the per-node cap");
    assert!(
        INLINE_THUMBNAIL_BUDGET_BYTES / worst > cap_sized_in_budget,
        "a library of {worst}-byte thumbnails fits more than {cap_sized_in_budget} nodes"
    );
}
