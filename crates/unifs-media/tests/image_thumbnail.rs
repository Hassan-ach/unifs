#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use unifs_media::{render_thumbnail, MediaKind, ThumbnailPolicy};
use unifs_types::ErrorKind;

const FULL_BUDGET: usize = 8192;

fn policy(edge: u32) -> ThumbnailPolicy {
    ThumbnailPolicy::from_config(edge).expect("edge is accepted")
}

#[test]
fn thumbnail_honors_the_configured_long_edge() {
    let thumbnail =
        render_thumbnail(&common::landscape_png(), &policy(16)).expect("png is supported");
    assert_eq!((thumbnail.width(), thumbnail.height()), (16, 8));
    assert_eq!(common::decoded_dimensions(thumbnail.bytes()), (16, 8));
    assert_eq!(thumbnail.mime_type(), "image/jpeg");
}

#[test]
fn thumbnail_is_not_enlarged_beyond_the_source() {
    let thumbnail =
        render_thumbnail(&common::landscape_png(), &policy(160)).expect("png is supported");
    assert_eq!((thumbnail.width(), thumbnail.height()), (32, 16));
    assert_eq!(
        MediaKind::Image,
        unifs_media::probe_media(&common::landscape_png()).expect("png is supported").kind()
    );
}

#[test]
fn thumbnail_applies_exif_orientation_before_downscaling() {
    let bytes = common::fixture("orientation_6.jpg");
    let thumbnail = render_thumbnail(&bytes, &policy(20)).expect("jpeg is supported");
    assert_eq!((thumbnail.width(), thumbnail.height()), (10, 20));
    assert_eq!(common::decoded_dimensions(thumbnail.bytes()), (10, 20));
}

#[test]
fn thumbnail_orientation_six_turns_the_stored_landscape_into_a_portrait() {
    let stored = common::jpeg_with_orientation(80, 40, 6);
    let thumbnail = render_thumbnail(&stored, &policy(40)).expect("jpeg is supported");
    assert_eq!((thumbnail.width(), thumbnail.height()), (20, 40));
}

#[test]
fn thumbnail_render_is_byte_deterministic() {
    let bytes = common::png_bytes(97, 61);
    let first = render_thumbnail(&bytes, &policy(48)).expect("png is supported");
    let second = render_thumbnail(&bytes, &policy(48)).expect("png is supported");
    assert_eq!(first.bytes(), second.bytes());
    assert_eq!((first.width(), first.height()), (second.width(), second.height()));
}

#[test]
fn thumbnail_fits_a_small_policy_budget() {
    let bytes = common::png_bytes(256, 256);
    let policy = ThumbnailPolicy::new(160, 1024).expect("budget is accepted");
    let thumbnail = render_thumbnail(&bytes, &policy).expect("png is supported");
    assert!(!thumbnail.bytes().is_empty());
    assert!(thumbnail.bytes().len() <= 1024);
    assert!(thumbnail.width().max(thumbnail.height()) <= 160);
    assert_eq!(
        common::decoded_dimensions(thumbnail.bytes()),
        (thumbnail.width(), thumbnail.height())
    );
}

#[test]
fn thumbnail_fits_the_vault_eight_kib_budget() {
    let bytes = common::png_bytes(512, 512);
    let thumbnail = render_thumbnail(&bytes, &policy(160)).expect("png is supported");
    assert!(thumbnail.bytes().len() <= FULL_BUDGET);
    assert!(thumbnail.width().max(thumbnail.height()) <= 160);
}

#[test]
fn thumbnail_preserves_the_aspect_ratio_within_one_pixel() {
    let bytes = common::png_bytes(200, 100);
    let thumbnail = render_thumbnail(&bytes, &policy(80)).expect("png is supported");
    assert_eq!(thumbnail.width(), 80);
    assert_eq!(thumbnail.height(), 40);
}

#[test]
fn alpha_is_composited_over_white() {
    let bytes = common::rgba_png_bytes(8, 8, image::Rgba([10, 20, 30, 0]));
    let thumbnail = render_thumbnail(&bytes, &policy(8)).expect("png is supported");
    let decoded = common::decoded_rgb(thumbnail.bytes());
    let pixel = decoded.get_pixel(4, 4);
    assert!(pixel[0] >= 245 && pixel[1] >= 245 && pixel[2] >= 245, "pixel {pixel:?}");
}

#[test]
fn corrupt_jpeg_returns_the_stable_corrupt_error() {
    let jpeg = common::jpeg_bytes(64, 64);
    let error = render_thumbnail(&jpeg[..80], &policy(32)).expect_err("truncated jpeg fails");
    assert_eq!(error.code(), "media.image.corrupt");
    assert_eq!(error.kind(), ErrorKind::Integrity);
}

#[test]
fn unsupported_bytes_return_the_stable_unsupported_error() {
    let error = render_thumbnail(b"not media at all", &policy(32)).expect_err("text is not media");
    assert_eq!(error.code(), "media.format.unsupported");
    assert_eq!(error.kind(), ErrorKind::UserActionRequired);
}
