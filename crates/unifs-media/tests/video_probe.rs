#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use unifs_media::{detect_mime, probe_media, MediaKind};
use unifs_types::ErrorKind;

#[test]
fn mp4_reports_video_kind_mime_duration_and_dimensions() {
    let bytes = common::mp4_video(b"isom", 0, 1000, 5000, 1280, 720);
    let probe = probe_media(&bytes).expect("mp4 is supported");
    assert_eq!(probe.kind(), MediaKind::Video);
    assert_eq!(probe.mime_type(), "video/mp4");
    assert_eq!(probe.metadata().width_pixels, Some(1280));
    assert_eq!(probe.metadata().height_pixels, Some(720));
    assert_eq!(probe.metadata().duration_ms, Some(5000));
}

#[test]
fn quicktime_brand_reports_the_quicktime_mime_type() {
    let bytes = common::mp4_video(b"qt  ", 0, 600, 1200, 640, 480);
    let probe = probe_media(&bytes).expect("quicktime is supported");
    assert_eq!(probe.kind(), MediaKind::Video);
    assert_eq!(probe.mime_type(), "video/quicktime");
    assert_eq!(probe.metadata().duration_ms, Some(2000));
}

#[test]
fn version_one_headers_are_parsed() {
    let bytes = common::mp4_video(b"mp42", 1, 90000, 90_000 * 3, 1920, 1080);
    let probe = probe_media(&bytes).expect("version one mp4 is supported");
    assert_eq!(probe.metadata().width_pixels, Some(1920));
    assert_eq!(probe.metadata().height_pixels, Some(1080));
    assert_eq!(probe.metadata().duration_ms, Some(3000));
}

#[test]
fn unknown_duration_is_reported_as_absent() {
    let bytes = common::mp4_video(b"isom", 0, 1000, u64::from(u32::MAX), 320, 240);
    let probe = probe_media(&bytes).expect("mp4 is supported");
    assert_eq!(probe.metadata().duration_ms, None);
    assert_eq!(probe.metadata().width_pixels, Some(320));
}

#[test]
fn fractional_track_dimensions_are_floored() {
    let mut bytes = common::mp4_video(b"isom", 0, 1000, 1000, 640, 360);
    let tkhd_start = bytes.windows(4).position(|window| window == b"tkhd").expect("tkhd exists");
    let width_offset = tkhd_start + 4 + 76;
    bytes[width_offset..width_offset + 4].copy_from_slice(&(640u32 * 65536 + 0x8000).to_be_bytes());
    let probe = probe_media(&bytes).expect("mp4 is supported");
    assert_eq!(probe.metadata().width_pixels, Some(640));
}

#[test]
fn content_sniffing_recognizes_mp4() {
    let bytes = common::mp4_video(b"isom", 0, 1000, 1000, 320, 240);
    assert_eq!(detect_mime(&bytes), Some("video/mp4"));
}

#[test]
fn zero_timescale_returns_the_stable_corrupt_error() {
    let bytes = common::mp4_video(b"isom", 0, 0, 1000, 320, 240);
    let error = probe_media(&bytes).expect_err("zero timescale is malformed");
    assert_eq!(error.code(), "media.video.corrupt");
    assert_eq!(error.kind(), ErrorKind::Integrity);
}

#[test]
fn truncated_mp4_returns_the_stable_corrupt_error() {
    let bytes = common::mp4_video(b"isom", 0, 1000, 1000, 320, 240);
    let error = probe_media(&bytes[..bytes.len() - 12]).expect_err("truncated moov is malformed");
    assert_eq!(error.code(), "media.video.corrupt");
    assert_eq!(error.kind(), ErrorKind::Integrity);
}

#[test]
fn an_impossible_box_size_returns_the_stable_corrupt_error() {
    let mut bytes = common::mp4_video(b"isom", 0, 1000, 1000, 320, 240);
    let moov_start =
        bytes.windows(4).position(|window| window == b"moov").expect("moov exists") - 4;
    bytes[moov_start..moov_start + 4].copy_from_slice(&u32::MAX.to_be_bytes());
    let error = probe_media(&bytes).expect_err("oversized box is malformed");
    assert_eq!(error.code(), "media.video.corrupt");
}

#[test]
fn webm_returns_the_stable_unsupported_video_error() {
    let mut bytes = vec![0u8; 300];
    bytes[0..4].copy_from_slice(&[0x1A, 0x45, 0xDF, 0xA3]);
    bytes[8..12].copy_from_slice(&[0x42, 0x82, 0x84, b'w']);
    bytes[12..15].copy_from_slice(b"ebm");
    let error = probe_media(&bytes).expect_err("webm metadata is unsupported");
    assert_eq!(error.code(), "media.video.unsupported");
    assert_eq!(error.kind(), ErrorKind::UserActionRequired);
}

#[test]
fn video_dimensions_beyond_the_source_limit_return_the_stable_size_error() {
    let bytes = common::mp4_video(b"isom", 0, 1000, 1000, 65_535, 65_535);
    let error = probe_media(&bytes).expect_err("oversized video is rejected");
    assert_eq!(error.code(), "media.source.too_large");
    assert_eq!(error.kind(), ErrorKind::UserActionRequired);
}
