#![allow(clippy::expect_used, clippy::indexing_slicing)]

mod common;

use media::{detect_mime, probe_media, render_thumbnail, ThumbnailPolicy};
use proptest::prelude::*;

fn config(cases: u32) -> ProptestConfig {
    ProptestConfig { cases, ..ProptestConfig::default() }
}

proptest! {
    #![proptest_config(config(96))]

    #[test]
    fn arbitrary_bytes_never_panic_in_probing_or_thumbnail(
        bytes in proptest::collection::vec(any::<u8>(), 0..4096)
    ) {
        let _ = probe_media(&bytes);
        let policy = ThumbnailPolicy::from_config(32).expect("edge is accepted");
        let _ = render_thumbnail(&bytes, &policy);
    }

    #[test]
    fn arbitrary_paths_never_panic_in_mime_detection(path in ".*") {
        let _ = detect_mime(&path);
    }
}

proptest! {
    #![proptest_config(config(32))]

    #[test]
    fn thumbnail_never_exceeds_the_long_edge_or_byte_budget(
        width in 1u32..320,
        height in 1u32..320,
        edge in 1u32..200,
        budget in 1024usize..=8192,
    ) {
        let bytes = common::png_bytes(width, height);
        let policy = ThumbnailPolicy::new(edge, budget).expect("policy is valid");
        let thumbnail = render_thumbnail(&bytes, &policy).expect("png is supported");
        prop_assert!(!thumbnail.bytes().is_empty());
        prop_assert!(thumbnail.bytes().len() <= budget);
        prop_assert!(thumbnail.width() <= width.max(edge));
        prop_assert!(thumbnail.height() <= height.max(edge));
        if width.max(height) > edge {
            prop_assert!(thumbnail.width().max(thumbnail.height()) <= edge);
        }
        prop_assert_eq!(
            common::decoded_dimensions(thumbnail.bytes()),
            (thumbnail.width(), thumbnail.height())
        );
    }

    #[test]
    fn frame_thumbnail_never_exceeds_the_long_edge(
        width in 1u32..240,
        height in 1u32..240,
        edge in 1u32..160,
    ) {
        let pixels = vec![128u8; width as usize * height as usize * 3];
        let frame = media::RgbFrame::new(width, height, &pixels).expect("frame is valid");
        let policy = ThumbnailPolicy::from_config(edge).expect("edge is accepted");
        let thumbnail = media::render_frame_thumbnail(frame, &policy).expect("frame renders");
        prop_assert!(thumbnail.width() <= width.max(edge));
        prop_assert!(thumbnail.height() <= height.max(edge));
        prop_assert!(thumbnail.bytes().len() <= 8192);
    }
}

proptest! {
    #![proptest_config(config(256))]

    #[test]
    fn policy_construction_is_total(edge in any::<u32>(), budget in any::<usize>()) {
        let policy = ThumbnailPolicy::new(edge, budget);
        if let Ok(policy) = policy {
            prop_assert!((1..=4096).contains(&policy.max_edge()));
            prop_assert!((1024..=8192).contains(&policy.max_bytes()));
        }
    }
}
