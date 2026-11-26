//! Fixed security limits (specs/unifs-oauth-kit.md §5.1, §5.3, §5.4).
//!
//! These are not tunable configuration (§8). The reader, the classifier and
//! the error context all import the one definition, so they cannot disagree.

/// Number of random bytes behind one verifier or one state value (§5.1).
pub(crate) const RANDOM_BYTES: usize = 32;

/// Maximum redirect-path length in bytes (§5.3).
pub(crate) const REDIRECT_PATH_MAX_BYTES: usize = 128;

/// Whole-request read limit: request line and headers up to the blank line
/// (§5.4).
pub(crate) const REQUEST_MAX: usize = 8192;

/// Request-line limit including the CRLF (§5.4).
pub(crate) const REQUEST_LINE_MAX: usize = 4096;
