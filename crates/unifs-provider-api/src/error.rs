//! Closed provider error catalog (specs/unifs-provider-api.md §7).

use std::fmt;

use unifs_support::ErrorKindOf;
use unifs_types::ErrorKind;

macro_rules! error_catalog {
    ($(
        $constructor:ident ( $($arg:ident : $arg_ty:ty),* ) => $variant:ident,
            $code:literal, $detail:expr, $kind:ident, $context:ident ( $($context_arg:expr),* );
    )+) => {
        /// One error value per provider failure. Context holds numbers and static
        /// tokens only; it never holds bytes, URLs, identifiers, or provider text.
        #[derive(Clone, PartialEq, Eq, thiserror::Error)]
        pub enum Error {
            $(
                #[error("{context}")]
                $variant { context: Box<ErrorContext> },
            )+
        }

        impl Error {
            $(
                #[must_use]
                pub fn $constructor($($arg: $arg_ty),*) -> Self {
                    Self::$variant {
                        context: Box::new(
                            ErrorContext::new($code, $detail).$context($($context_arg),*),
                        ),
                    }
                }
            )+
        }

        impl Error {
            /// Stable bus code (specs/unifs-provider-api.md §7.2).
            #[must_use]
            pub fn code(&self) -> &'static str {
                match self {
                    $( Self::$variant { .. } => $code, )+
                }
            }

            /// Static detail token (specs/unifs-provider-api.md §7.1).
            #[must_use]
            pub fn detail(&self) -> &'static str {
                self.context().detail
            }

            /// Numeric and static-token context, safe for the bus.
            #[must_use]
            pub fn context(&self) -> &ErrorContext {
                match self {
                    $( Self::$variant { context } => context.as_ref(), )+
                }
            }
        }

        /// Cross-crate kind, derived only from the closed catalog.
        #[must_use]
        pub fn error_kind_of(error: &Error) -> ErrorKind {
            match error {
                $( Error::$variant { .. } => ErrorKind::$kind, )+
            }
        }

        impl ErrorKindOf for Error {
            fn error_kind_of(&self) -> ErrorKind {
                error_kind_of(self)
            }
        }

        /// Optional retry-after, transported from a rate or quota response.
        #[must_use]
        pub fn retry_after_ms(error: &Error) -> Option<u64> {
            error.context().retry_after_ms
        }
    };
}

error_catalog! {
    credentials_empty(actual: u64, maximum: u64) => CredentialsEmpty,
        "provider.credentials.empty", "length", Integrity, with_length(actual, maximum);
    credentials_too_long(actual: u64, maximum: u64) => CredentialsTooLong,
        "provider.credentials.too_long", "length", Integrity, with_length(actual, maximum);
    upload_token_empty(actual: u64, maximum: u64) => UploadTokenEmpty,
        "provider.upload_token.empty", "length", Integrity, with_length(actual, maximum);
    upload_token_too_long(actual: u64, maximum: u64) => UploadTokenTooLong,
        "provider.upload_token.too_long", "length", Integrity, with_length(actual, maximum);
    object_name_invalid() => ObjectNameInvalid,
        "provider.object_name.invalid", "invalid", Integrity, identity();
    mime_type_invalid() => MimeTypeInvalid,
        "provider.mime_type.invalid", "invalid", Integrity, identity();
    authorize_url_invalid() => AuthorizeUrlInvalid,
        "provider.authorize.url_invalid", "url_invalid", Bug, identity();
    display_identifier_invalid() => DisplayIdentifierInvalid,
        "provider.display_identifier.invalid", "invalid", Integrity, identity();
    object_id_invalid() => ObjectIdInvalid,
        "provider.object_id.invalid", "invalid", Integrity, identity();
    object_info_timestamp() => ObjectInfoTimestamp,
        "provider.object_info.timestamp", "timestamp", Integrity, identity();
    checksum_invalid() => ChecksumInvalid,
        "provider.checksum.invalid", "invalid", Integrity, identity();
    capabilities_alignment() => CapabilitiesAlignment,
        "provider.capabilities.alignment", "alignment", Bug, identity();
    piece_rule(
        detail: &'static str,
        alignment: u64,
        total_size: u64,
        offset: u64,
        piece_length: u64
    ) => PieceRule,
        "provider.upload.piece_rule", detail, Bug,
        with_piece_context(alignment, total_size, offset, piece_length);
    confirmed_offset(detail: &'static str, alignment: u64, total_size: u64, offset: u64)
        => ConfirmedOffset,
        "provider.upload.confirmed_offset", detail, Bug,
        with_offset_context(alignment, total_size, offset);
    find_unsorted() => FindUnsorted,
        "provider.find.unsorted", "unsorted", Bug, identity();
    find_duplicate_id() => FindDuplicateId,
        "provider.find.duplicate_id", "duplicate_id", Bug, identity();
    list_page_size(page_size: u64) => ListPageSize,
        "provider.list.page_size", "page_size", Bug, with_page_size(page_size);
    list_page_token_too_long(actual: u64, maximum: u64) => ListPageTokenTooLong,
        "provider.list.page_token.too_long", "length", Integrity, with_length(actual, maximum);
    list_page_too_large() => ListPageTooLarge,
        "provider.list.page_too_large", "too_large", Bug, identity();
    list_duplicate_id() => ListDuplicateId,
        "provider.list.duplicate_id", "duplicate_id", Bug, identity();
    download_range_unsupported() => DownloadRangeUnsupported,
        "provider.download.range_unsupported", "unsupported", Bug, identity();
    download_range_empty(start: u64) => DownloadRangeEmpty,
        "provider.download.range_empty", "range_empty", Bug, with_start_offset(start);
    download_chunk_size(supplied: u64) => DownloadChunkSize,
        "provider.download.chunk_size", "chunk_size", Bug, with_chunk_size(supplied);
    download_short() => DownloadShort,
        "provider.download.short", "short", Integrity, identity();
    credentials_rejected() => CredentialsRejected,
        "provider.credentials.rejected", "rejected", AuthExpired, identity();
    auth_expired() => AuthExpired,
        "provider.auth.expired", "expired", AuthExpired, identity();
    authorize_browser_failed() => AuthorizeBrowserFailed,
        "provider.authorize.browser_failed", "browser_failed", UserActionRequired, identity();
    cancelled() => Cancelled,
        "provider.cancelled", "cancelled", UserActionRequired, identity();
    rate_limited(retry_after_ms: Option<u64>) => RateLimited,
        "provider.rate_limited",
        if retry_after_ms.is_some() { "retry_after" } else { "none" },
        RateLimited, with_retry_after(retry_after_ms);
    quota_exceeded(retry_after_ms: Option<u64>) => QuotaExceeded,
        "provider.quota_exceeded",
        if retry_after_ms.is_some() { "retry_after" } else { "none" },
        QuotaExceeded, with_retry_after(retry_after_ms);
    upload_session_missing() => UploadSessionMissing,
        "provider.upload.session_missing", "session_missing", NotFound, identity();
    stat_not_found() => StatNotFound,
        "provider.stat.not_found", "not_found", NotFound, identity();
    delete_not_found() => DeleteNotFound,
        "provider.delete.not_found", "not_found", NotFound, identity();
    download_not_found() => DownloadNotFound,
        "provider.download.not_found", "not_found", NotFound, identity();
    location_not_found() => LocationNotFound,
        "provider.location.not_found", "not_found", NotFound, identity();
    transient() => Transient,
        "provider.transient", "transient", Transient, identity();
    upload_offset_mismatch(confirmed_offset: u64, supplied_offset: u64)
        => UploadOffsetMismatch,
        "provider.upload.offset_mismatch", "offset_mismatch", Bug,
        with_offsets(confirmed_offset, supplied_offset);
    upload_incomplete(confirmed_offset: u64, total_size: u64) => UploadIncomplete,
        "provider.upload.incomplete", "incomplete", Bug,
        with_incomplete_context(confirmed_offset, total_size);
    upload_session_busy() => UploadSessionBusy,
        "provider.upload.session_busy", "session_busy", Bug, identity();
    internal() => Internal,
        "provider.internal", "internal", Bug, identity();
}

/// Safe context for one provider error (specs/unifs-provider-api.md §7.1).
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub struct ErrorContext {
    code: &'static str,
    detail: &'static str,
    actual: Option<u64>,
    maximum: Option<u64>,
    alignment: Option<u64>,
    total_size: Option<u64>,
    offset: Option<u64>,
    piece_length: Option<u64>,
    confirmed_offset: Option<u64>,
    supplied_offset: Option<u64>,
    page_size: Option<u64>,
    chunk_size: Option<u64>,
    start_offset: Option<u64>,
    retry_after_ms: Option<u64>,
    location_kind: Option<&'static str>,
}

impl ErrorContext {
    fn new(code: &'static str, detail: &'static str) -> Self {
        Self { code, detail, ..Self::default() }
    }

    #[must_use]
    pub fn identity(self) -> Self {
        self
    }

    #[must_use]
    pub fn with_length(self, actual: u64, maximum: u64) -> Self {
        Self { actual: Some(actual), maximum: Some(maximum), ..self }
    }

    #[must_use]
    pub fn with_alignment(self, alignment: u64) -> Self {
        Self { alignment: Some(alignment), ..self }
    }

    #[must_use]
    pub fn with_total_size(self, total_size: u64) -> Self {
        Self { total_size: Some(total_size), ..self }
    }

    #[must_use]
    pub fn with_offset(self, offset: u64) -> Self {
        Self { offset: Some(offset), ..self }
    }

    #[must_use]
    pub fn with_piece_length(self, piece_length: u64) -> Self {
        Self { piece_length: Some(piece_length), ..self }
    }

    #[must_use]
    pub fn with_piece_context(
        self,
        alignment: u64,
        total_size: u64,
        offset: u64,
        piece_length: u64,
    ) -> Self {
        Self {
            alignment: Some(alignment),
            total_size: Some(total_size),
            offset: Some(offset),
            piece_length: Some(piece_length),
            ..self
        }
    }

    #[must_use]
    pub fn with_confirmed_offset(self, confirmed_offset: u64) -> Self {
        Self { confirmed_offset: Some(confirmed_offset), ..self }
    }

    #[must_use]
    pub fn with_offset_context(self, alignment: u64, total_size: u64, offset: u64) -> Self {
        Self {
            alignment: Some(alignment),
            total_size: Some(total_size),
            offset: Some(offset),
            ..self
        }
    }

    #[must_use]
    pub fn with_supplied_offset(self, supplied_offset: u64) -> Self {
        Self { supplied_offset: Some(supplied_offset), ..self }
    }

    #[must_use]
    pub fn with_offsets(self, confirmed_offset: u64, supplied_offset: u64) -> Self {
        Self {
            confirmed_offset: Some(confirmed_offset),
            supplied_offset: Some(supplied_offset),
            ..self
        }
    }

    #[must_use]
    pub fn with_incomplete_context(self, confirmed_offset: u64, total_size: u64) -> Self {
        Self { confirmed_offset: Some(confirmed_offset), total_size: Some(total_size), ..self }
    }

    #[must_use]
    pub fn with_page_size(self, page_size: u64) -> Self {
        Self { page_size: Some(page_size), ..self }
    }

    #[must_use]
    pub fn with_chunk_size(self, supplied: u64) -> Self {
        Self { chunk_size: Some(supplied), ..self }
    }

    #[must_use]
    pub fn with_start_offset(self, start_offset: u64) -> Self {
        Self { start_offset: Some(start_offset), ..self }
    }

    #[must_use]
    pub fn with_retry_after(self, retry_after_ms: Option<u64>) -> Self {
        Self { retry_after_ms, ..self }
    }

    #[must_use]
    pub fn with_location_kind(self, location_kind: &'static str) -> Self {
        Self { location_kind: Some(location_kind), ..self }
    }

    #[must_use]
    pub fn actual(&self) -> Option<u64> {
        self.actual
    }

    #[must_use]
    pub fn maximum(&self) -> Option<u64> {
        self.maximum
    }

    #[must_use]
    pub fn alignment(&self) -> Option<u64> {
        self.alignment
    }

    #[must_use]
    pub fn total_size(&self) -> Option<u64> {
        self.total_size
    }

    #[must_use]
    pub fn offset(&self) -> Option<u64> {
        self.offset
    }

    #[must_use]
    pub fn piece_length(&self) -> Option<u64> {
        self.piece_length
    }

    #[must_use]
    pub fn confirmed_offset(&self) -> Option<u64> {
        self.confirmed_offset
    }

    #[must_use]
    pub fn supplied_offset(&self) -> Option<u64> {
        self.supplied_offset
    }

    #[must_use]
    pub fn page_size(&self) -> Option<u64> {
        self.page_size
    }

    #[must_use]
    pub fn chunk_size(&self) -> Option<u64> {
        self.chunk_size
    }

    #[must_use]
    pub fn start_offset(&self) -> Option<u64> {
        self.start_offset
    }

    #[must_use]
    pub fn retry_after_ms(&self) -> Option<u64> {
        self.retry_after_ms
    }

    #[must_use]
    pub fn location_kind(&self) -> Option<&'static str> {
        self.location_kind
    }
}

impl fmt::Display for ErrorContext {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.code, self.detail)?;
        for (key, value) in [
            ("actual", self.actual),
            ("maximum", self.maximum),
            ("alignment", self.alignment),
            ("total_size", self.total_size),
            ("offset", self.offset),
            ("piece_length", self.piece_length),
            ("confirmed_offset", self.confirmed_offset),
            ("supplied_offset", self.supplied_offset),
            ("page_size", self.page_size),
            ("chunk_size", self.chunk_size),
            ("start_offset", self.start_offset),
            ("retry_after_ms", self.retry_after_ms),
        ] {
            if let Some(value) = value {
                write!(f, " {key}={value}")?;
            }
        }
        if let Some(kind) = self.location_kind {
            write!(f, " location_kind={kind}")?;
        }
        Ok(())
    }
}

impl fmt::Debug for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}
