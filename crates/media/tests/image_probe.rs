#![allow(clippy::expect_used, clippy::indexing_slicing)]

mod common;

use image::ImageFormat;
use media::{detect_mime, probe_media, MediaKind};
use types::ErrorKind;

#[test]
fn png_fixture_reports_image_kind_mime_and_dimensions() {
    let probe = probe_media(&common::landscape_png()).expect("png is supported");
    assert_eq!(probe.kind(), MediaKind::Image);
    assert_eq!(probe.mime_type(), "image/png");
    assert_eq!(probe.metadata().width_pixels, Some(32));
    assert_eq!(probe.metadata().height_pixels, Some(16));
    assert_eq!(probe.metadata().duration_ms, None);
}

#[test]
fn orientation_six_is_applied_to_probed_dimensions() {
    let bytes = common::fixture("orientation_6.jpg");
    let probe = probe_media(&bytes).expect("jpeg is supported");
    assert_eq!(probe.mime_type(), "image/jpeg");
    assert_eq!(probe.metadata().width_pixels, Some(20));
    assert_eq!(probe.metadata().height_pixels, Some(40));
}

#[test]
fn every_exif_orientation_reports_the_displayed_dimensions() {
    for orientation in 1..=8 {
        let bytes = common::jpeg_with_orientation(40, 20, orientation);
        let probe = probe_media(&bytes).expect("jpeg is supported");
        let expected = if orientation <= 4 { (40, 20) } else { (20, 40) };
        assert_eq!(
            (probe.metadata().width_pixels, probe.metadata().height_pixels),
            (Some(expected.0), Some(expected.1)),
            "orientation {orientation}"
        );
    }
}

#[test]
fn file_names_map_to_their_mime_type_by_extension() {
    assert_eq!(detect_mime("README.md"), "text/markdown");
    assert_eq!(detect_mime("notes.txt"), "text/plain");
    assert_eq!(detect_mime("photo.png"), "image/png");
    assert_eq!(detect_mime("data.json"), "application/json");
    assert_eq!(detect_mime("archive"), "application/octet-stream");
    assert_eq!(detect_mime("archive.unknown-extension"), "application/octet-stream");
}

#[test]
fn a_png_payload_named_txt_is_typed_from_the_extension() {
    let png = common::landscape_png();
    assert_eq!(detect_mime("notes.txt"), "text/plain");
    assert_eq!(probe_media(&png).expect("png is supported").mime_type(), "image/png");
}

#[test]
fn unsupported_bytes_return_the_stable_unsupported_error() {
    let error = probe_media(b"not media at all").expect_err("text is not media");
    assert_eq!(error.code(), "media.format.unsupported");
    assert_eq!(error.kind(), ErrorKind::UserActionRequired);
}

#[test]
fn truncated_png_returns_the_stable_corrupt_error() {
    let png = common::landscape_png();
    let error = probe_media(&png[..20]).expect_err("truncated png cannot provide dimensions");
    assert_eq!(error.code(), "media.image.corrupt");
    assert_eq!(error.kind(), ErrorKind::Integrity);
}

#[test]
fn a_png_beyond_the_source_pixel_limit_returns_the_stable_size_error() {
    let png = common::fixture("oversized.png");
    let error = probe_media(&png).expect_err("oversized dimensions are rejected");
    assert_eq!(error.code(), "media.source.too_large");
    assert_eq!(error.kind(), ErrorKind::UserActionRequired);
}

#[test]
fn every_supported_image_container_reports_its_mime_and_dimensions() {
    let cases = [
        (ImageFormat::Png, "image/png"),
        (ImageFormat::Jpeg, "image/jpeg"),
        (ImageFormat::Gif, "image/gif"),
        (ImageFormat::WebP, "image/webp"),
        (ImageFormat::Bmp, "image/bmp"),
        (ImageFormat::Tiff, "image/tiff"),
    ];
    for (format, mime) in cases {
        let bytes = common::image_bytes(9, 5, format);
        let extension = format.extensions_str()[0];
        assert_eq!(detect_mime(&format!("image.{extension}")), mime, "{format:?}");
        let probe = probe_media(&bytes).expect("format is supported");
        assert_eq!(probe.kind(), MediaKind::Image);
        assert_eq!(probe.mime_type(), mime);
        assert_eq!(
            (probe.metadata().width_pixels, probe.metadata().height_pixels),
            (Some(9), Some(5))
        );
    }
}

#[test]
fn a_recognized_but_undecodable_image_format_returns_the_stable_unsupported_error() {
    let icon = [
        0x00, 0x00, 0x01, 0x00, 0x01, 0x00, 0x10, 0x10, 0x00, 0x00, 0x01, 0x00, 0x20, 0x00, 0x68,
        0x04, 0x00, 0x00, 0x16, 0x00, 0x00, 0x00,
    ];
    let error = probe_media(&icon).expect_err("ico has no enabled decoder");
    assert_eq!(error.code(), "media.format.unsupported");
    assert_eq!(error.kind(), ErrorKind::UserActionRequired);
}
