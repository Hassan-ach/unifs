use unifs_types::ErrorKind;

use crate::error::{Error, ErrorDetail};
use crate::policy::{
    ThumbnailPolicy, MAX_THUMBNAIL_BYTES, MAX_THUMBNAIL_EDGE, MIN_THUMBNAIL_BYTES,
};

fn catalog() -> Vec<(&'static str, ErrorKind, ErrorDetail, Error)> {
    vec![
        (
            "media.format.unsupported",
            ErrorKind::UserActionRequired,
            ErrorDetail::UnsupportedFormat,
            Error::unsupported_format(),
        ),
        (
            "media.video.unsupported",
            ErrorKind::UserActionRequired,
            ErrorDetail::UnsupportedVideo,
            Error::unsupported_video(),
        ),
        (
            "media.image.corrupt",
            ErrorKind::Integrity,
            ErrorDetail::CorruptImage,
            Error::corrupt_image(),
        ),
        (
            "media.video.corrupt",
            ErrorKind::Integrity,
            ErrorDetail::CorruptVideo,
            Error::corrupt_video(),
        ),
        (
            "media.source.too_large",
            ErrorKind::UserActionRequired,
            ErrorDetail::SourceTooLarge,
            Error::source_too_large(),
        ),
        (
            "media.policy.edge_out_of_range",
            ErrorKind::UserActionRequired,
            ErrorDetail::PolicyEdge,
            Error::policy_edge(),
        ),
        (
            "media.policy.budget_out_of_range",
            ErrorKind::UserActionRequired,
            ErrorDetail::PolicyBudget,
            Error::policy_budget(),
        ),
        (
            "media.frame.dimensions_invalid",
            ErrorKind::UserActionRequired,
            ErrorDetail::FrameDimensions,
            Error::frame_dimensions(),
        ),
        (
            "media.frame.length_mismatch",
            ErrorKind::UserActionRequired,
            ErrorDetail::FrameLength,
            Error::frame_length(),
        ),
        (
            "media.thumbnail.encode_failed",
            ErrorKind::Bug,
            ErrorDetail::ThumbnailEncode,
            Error::thumbnail_encode(),
        ),
        (
            "media.thumbnail.budget_unreachable",
            ErrorKind::Bug,
            ErrorDetail::ThumbnailBudget,
            Error::thumbnail_budget(),
        ),
    ]
}

#[test]
fn every_catalogued_error_exposes_its_code_kind_and_detail() {
    for (code, kind, detail, error) in catalog() {
        assert_eq!(error.code(), code);
        assert_eq!(error.kind(), kind);
        assert_eq!(error.detail(), detail);
    }
}

#[test]
fn error_display_and_debug_show_only_the_stable_code() {
    for (code, _, _, error) in catalog() {
        assert_eq!(error.to_string(), code);
        assert_eq!(format!("{error:?}"), code);
    }
}

#[test]
fn policy_accepts_the_full_configuration_range() {
    let minimum = ThumbnailPolicy::new(1, MIN_THUMBNAIL_BYTES).expect("minimum is accepted");
    assert_eq!(minimum.max_edge(), 1);
    assert_eq!(minimum.max_bytes(), MIN_THUMBNAIL_BYTES);

    let maximum =
        ThumbnailPolicy::new(MAX_THUMBNAIL_EDGE, MAX_THUMBNAIL_BYTES).expect("maximum is accepted");
    assert_eq!(maximum.max_edge(), MAX_THUMBNAIL_EDGE);
    assert_eq!(maximum.max_bytes(), MAX_THUMBNAIL_BYTES);
}

#[test]
fn policy_from_config_uses_the_full_vault_budget() {
    let policy = ThumbnailPolicy::from_config(160).expect("configured edge is accepted");
    assert_eq!(policy.max_edge(), 160);
    assert_eq!(policy.max_bytes(), MAX_THUMBNAIL_BYTES);
}

#[test]
fn policy_rejects_an_edge_outside_the_accepted_range() {
    for edge in [0, MAX_THUMBNAIL_EDGE + 1, u32::MAX] {
        let error = ThumbnailPolicy::new(edge, MAX_THUMBNAIL_BYTES).expect_err("edge is rejected");
        assert_eq!(error.code(), "media.policy.edge_out_of_range");
        assert_eq!(error.kind(), ErrorKind::UserActionRequired);
    }
}

#[test]
fn policy_rejects_a_budget_outside_the_accepted_range() {
    for budget in [0, MIN_THUMBNAIL_BYTES - 1, MAX_THUMBNAIL_BYTES + 1, usize::MAX] {
        let error = ThumbnailPolicy::new(160, budget).expect_err("budget is rejected");
        assert_eq!(error.code(), "media.policy.budget_out_of_range");
        assert_eq!(error.kind(), ErrorKind::UserActionRequired);
    }
}

#[test]
fn policy_edge_is_validated_before_budget() {
    let error = ThumbnailPolicy::new(0, 0).expect_err("both values are invalid");
    assert_eq!(error.detail(), ErrorDetail::PolicyEdge);
}

#[test]
fn thumbnail_cap_matches_the_vault_constant() {
    assert_eq!(MAX_THUMBNAIL_BYTES, unifs_types::THUMBNAIL_MAX_BYTES);
}
