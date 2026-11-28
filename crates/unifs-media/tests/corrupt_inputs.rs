#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use unifs_media::{probe_media, render_thumbnail, ThumbnailPolicy};
use unifs_types::ErrorKind;

fn policy() -> ThumbnailPolicy {
    ThumbnailPolicy::from_config(32).expect("edge is accepted")
}

#[test]
fn empty_and_arbitrary_bytes_are_stable_unsupported_errors() {
    for bytes in [Vec::new(), vec![0u8; 4], b"plain text".to_vec()] {
        let error = probe_media(&bytes).expect_err("bytes are not media");
        assert_eq!(error.code(), "media.format.unsupported");
        assert_eq!(error.kind(), ErrorKind::UserActionRequired);
        let error = render_thumbnail(&bytes, &policy()).expect_err("bytes are not an image");
        assert_eq!(error.code(), "media.format.unsupported");
    }
}

#[test]
fn truncated_png_is_a_stable_corrupt_error_in_both_paths() {
    let png = common::landscape_png();
    let truncated = &png[..20];
    assert_eq!(probe_media(truncated).expect_err("truncated").code(), "media.image.corrupt");
    let error = render_thumbnail(truncated, &policy()).expect_err("truncated");
    assert_eq!(error.code(), "media.image.corrupt");
    assert_eq!(error.kind(), ErrorKind::Integrity);
}

#[test]
fn truncated_jpeg_is_a_stable_corrupt_error() {
    let jpeg = common::jpeg_bytes(64, 64);
    let error = render_thumbnail(&jpeg[..90], &policy()).expect_err("truncated");
    assert_eq!(error.code(), "media.image.corrupt");
}

#[test]
fn image_beyond_the_source_pixel_limit_is_a_stable_size_error_in_the_thumbnail_path() {
    let bytes = common::fixture("oversized.png");
    let error = render_thumbnail(&bytes, &policy()).expect_err("oversized");
    assert_eq!(error.code(), "media.source.too_large");
    assert_eq!(error.kind(), ErrorKind::UserActionRequired);
}

#[test]
fn video_with_a_missing_movie_header_is_a_stable_corrupt_error() {
    let bytes = common::mp4_ftyp(b"isom");
    let error = probe_media(&bytes).expect_err("moov is missing");
    assert_eq!(error.code(), "media.video.corrupt");
    assert_eq!(error.kind(), ErrorKind::Integrity);
}

#[test]
fn video_with_a_missing_track_header_is_a_stable_corrupt_error() {
    let trak = common::mp4_box(b"trak", &common::mp4_box(b"mdia", &common::mp4_hdlr_video()));
    let mut moov_payload = common::mp4_mvhd(0, 1000, 1000);
    moov_payload.extend_from_slice(&trak);
    let mut bytes = common::mp4_ftyp(b"isom");
    bytes.extend_from_slice(&common::mp4_box(b"moov", &moov_payload));
    let error = probe_media(&bytes).expect_err("tkhd is missing");
    assert_eq!(error.code(), "media.video.corrupt");
}

#[test]
fn video_with_a_zero_box_size_terminates_at_the_buffer_end() {
    let mut moov_payload = common::mp4_mvhd(0, 1000, 1000);
    let mut trak_payload = common::mp4_tkhd(0, 320, 240);
    trak_payload.extend_from_slice(&common::mp4_box(b"mdia", &common::mp4_hdlr_video()));
    moov_payload.extend_from_slice(&common::mp4_box(b"trak", &trak_payload));
    let mut bytes = common::mp4_ftyp(b"isom");
    let moov = common::mp4_box(b"moov", &moov_payload);
    bytes.extend_from_slice(&moov);
    let moov_start = bytes.len() - moov.len();
    bytes[moov_start..moov_start + 4].copy_from_slice(&0u32.to_be_bytes());
    let probe = probe_media(&bytes).expect("a zero-sized box extends to the buffer end");
    assert_eq!(probe.mime_type(), "video/mp4");
    assert_eq!(probe.metadata().width_pixels, Some(320));
}
