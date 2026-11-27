#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use unifs_media::{render_frame_thumbnail, RgbFrame, ThumbnailPolicy};
use unifs_types::ErrorKind;

fn policy(edge: u32) -> ThumbnailPolicy {
    ThumbnailPolicy::from_config(edge).expect("edge is accepted")
}

fn frame_pixels(width: u32, height: u32) -> Vec<u8> {
    let mut pixels = Vec::with_capacity(width as usize * height as usize * 3);
    for y in 0..height {
        for x in 0..width {
            pixels.push(((x * 9 + y * 3) % 256) as u8);
            pixels.push(((x * 5 + y * 11) % 256) as u8);
            pixels.push(((x * 13 + y * 7) % 256) as u8);
        }
    }
    pixels
}

#[test]
fn frame_thumbnail_honors_the_configured_long_edge() {
    let pixels = frame_pixels(64, 32);
    let frame = RgbFrame::new(64, 32, &pixels).expect("frame is valid");
    let thumbnail = render_frame_thumbnail(frame, &policy(16)).expect("frame renders");
    assert_eq!((thumbnail.width(), thumbnail.height()), (16, 8));
    assert_eq!(common::decoded_dimensions(thumbnail.bytes()), (16, 8));
}

#[test]
fn frame_thumbnail_is_not_enlarged() {
    let pixels = frame_pixels(12, 6);
    let frame = RgbFrame::new(12, 6, &pixels).expect("frame is valid");
    let thumbnail = render_frame_thumbnail(frame, &policy(160)).expect("frame renders");
    assert_eq!((thumbnail.width(), thumbnail.height()), (12, 6));
}

#[test]
fn frame_thumbnail_is_byte_deterministic() {
    let pixels = frame_pixels(80, 45);
    let first = render_frame_thumbnail(
        RgbFrame::new(80, 45, &pixels).expect("frame is valid"),
        &policy(32),
    )
    .expect("frame renders");
    let second = render_frame_thumbnail(
        RgbFrame::new(80, 45, &pixels).expect("frame is valid"),
        &policy(32),
    )
    .expect("frame renders");
    assert_eq!(first.bytes(), second.bytes());
}

#[test]
fn frame_thumbnail_fits_the_byte_budget() {
    let pixels = frame_pixels(200, 120);
    let frame = RgbFrame::new(200, 120, &pixels).expect("frame is valid");
    let policy = ThumbnailPolicy::new(120, 1024).expect("budget is accepted");
    let thumbnail = render_frame_thumbnail(frame, &policy).expect("frame renders");
    assert!(thumbnail.bytes().len() <= 1024);
    assert!(thumbnail.width().max(thumbnail.height()) <= 120);
}

#[test]
fn frame_with_zero_width_is_rejected() {
    let error = RgbFrame::new(0, 4, &[]).expect_err("zero width is invalid");
    assert_eq!(error.code(), "media.frame.dimensions_invalid");
    assert_eq!(error.kind(), ErrorKind::UserActionRequired);
}

#[test]
fn frame_with_zero_height_is_rejected() {
    let error = RgbFrame::new(4, 0, &[]).expect_err("zero height is invalid");
    assert_eq!(error.code(), "media.frame.dimensions_invalid");
    assert_eq!(error.kind(), ErrorKind::UserActionRequired);
}

#[test]
fn frame_with_a_short_buffer_is_rejected() {
    let pixels = frame_pixels(4, 4);
    let error = RgbFrame::new(4, 4, &pixels[..47]).expect_err("short buffer is invalid");
    assert_eq!(error.code(), "media.frame.length_mismatch");
    assert_eq!(error.kind(), ErrorKind::UserActionRequired);
}

#[test]
fn frame_with_a_long_buffer_is_rejected() {
    let mut pixels = frame_pixels(4, 4);
    pixels.push(0);
    let error = RgbFrame::new(4, 4, &pixels).expect_err("long buffer is invalid");
    assert_eq!(error.code(), "media.frame.length_mismatch");
    assert_eq!(error.kind(), ErrorKind::UserActionRequired);
}

#[test]
fn frame_beyond_the_source_pixel_limit_returns_the_stable_size_error() {
    let pixels = vec![0u8; 3];
    let error = RgbFrame::new(100_000, 100_000, &pixels).expect_err("area is too large");
    assert_eq!(error.code(), "media.source.too_large");
    assert_eq!(error.kind(), ErrorKind::UserActionRequired);
}

#[test]
fn frame_accessors_expose_the_supplied_shape() {
    let pixels = frame_pixels(3, 2);
    let frame = RgbFrame::new(3, 2, &pixels).expect("frame is valid");
    assert_eq!(frame.width(), 3);
    assert_eq!(frame.height(), 2);
    assert_eq!(frame.pixels().len(), 18);
}
