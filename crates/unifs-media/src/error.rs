use std::fmt;

use unifs_types::ErrorKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ErrorDetail {
    UnsupportedFormat,
    UnsupportedVideo,
    CorruptImage,
    CorruptVideo,
    SourceTooLarge,
    PolicyEdge,
    PolicyBudget,
    FrameDimensions,
    FrameLength,
    ThumbnailEncode,
    ThumbnailBudget,
}

#[derive(Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("{code}")]
pub struct Error {
    code: &'static str,
    kind: ErrorKind,
    detail: ErrorDetail,
}

impl fmt::Debug for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.code)
    }
}

impl Error {
    #[must_use]
    pub fn code(&self) -> &'static str {
        self.code
    }

    #[must_use]
    pub fn kind(&self) -> ErrorKind {
        self.kind
    }

    #[must_use]
    pub fn detail(&self) -> ErrorDetail {
        self.detail
    }

    const fn new(code: &'static str, kind: ErrorKind, detail: ErrorDetail) -> Self {
        Self { code, kind, detail }
    }

    #[cfg(test)]
    pub(crate) const fn unsupported_format() -> Self {
        Self::new(
            "media.format.unsupported",
            ErrorKind::UserActionRequired,
            ErrorDetail::UnsupportedFormat,
        )
    }

    #[cfg(test)]
    pub(crate) const fn unsupported_video() -> Self {
        Self::new(
            "media.video.unsupported",
            ErrorKind::UserActionRequired,
            ErrorDetail::UnsupportedVideo,
        )
    }

    #[cfg(test)]
    pub(crate) const fn corrupt_image() -> Self {
        Self::new("media.image.corrupt", ErrorKind::Integrity, ErrorDetail::CorruptImage)
    }

    #[cfg(test)]
    pub(crate) const fn corrupt_video() -> Self {
        Self::new("media.video.corrupt", ErrorKind::Integrity, ErrorDetail::CorruptVideo)
    }

    #[cfg(test)]
    pub(crate) const fn source_too_large() -> Self {
        Self::new(
            "media.source.too_large",
            ErrorKind::UserActionRequired,
            ErrorDetail::SourceTooLarge,
        )
    }

    pub(crate) const fn policy_edge() -> Self {
        Self::new(
            "media.policy.edge_out_of_range",
            ErrorKind::UserActionRequired,
            ErrorDetail::PolicyEdge,
        )
    }

    pub(crate) const fn policy_budget() -> Self {
        Self::new(
            "media.policy.budget_out_of_range",
            ErrorKind::UserActionRequired,
            ErrorDetail::PolicyBudget,
        )
    }

    #[cfg(test)]
    pub(crate) const fn frame_dimensions() -> Self {
        Self::new(
            "media.frame.dimensions_invalid",
            ErrorKind::UserActionRequired,
            ErrorDetail::FrameDimensions,
        )
    }

    #[cfg(test)]
    pub(crate) const fn frame_length() -> Self {
        Self::new(
            "media.frame.length_mismatch",
            ErrorKind::UserActionRequired,
            ErrorDetail::FrameLength,
        )
    }

    #[cfg(test)]
    pub(crate) const fn thumbnail_encode() -> Self {
        Self::new("media.thumbnail.encode_failed", ErrorKind::Bug, ErrorDetail::ThumbnailEncode)
    }

    #[cfg(test)]
    pub(crate) const fn thumbnail_budget() -> Self {
        Self::new(
            "media.thumbnail.budget_unreachable",
            ErrorKind::Bug,
            ErrorDetail::ThumbnailBudget,
        )
    }
}
