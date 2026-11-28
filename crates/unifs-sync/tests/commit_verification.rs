#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use unifs_sync::{verify_commit, CommitVerification, EnvelopeHead};
use unifs_types::{EnvelopeRevision, KeyVersion};

fn head(revision: u64, key_version: u32) -> EnvelopeHead {
    EnvelopeHead { revision: EnvelopeRevision(revision), key_version: KeyVersion(key_version) }
}

#[test]
fn an_unchanged_key_version_keeps_the_uploaded_record() {
    let published = head(4, 2);
    let observed = head(5, 2);
    assert_eq!(verify_commit(&published, &observed), CommitVerification::Current);
}

#[test]
fn a_newer_key_version_requires_reencryption_and_reupload() {
    let published = head(4, 2);
    let observed = head(5, 3);
    assert_eq!(
        verify_commit(&published, &observed),
        CommitVerification::ReencryptAndReupload { key_version: KeyVersion(3) }
    );
}

#[test]
fn a_lower_revision_with_a_new_key_version_still_reencrypts() {
    let published = head(9, 2);
    let observed = head(8, 4);
    assert_eq!(
        verify_commit(&published, &observed),
        CommitVerification::ReencryptAndReupload { key_version: KeyVersion(4) }
    );
}

#[test]
fn an_identical_head_is_current() {
    let published = head(9, 2);
    assert_eq!(verify_commit(&published, &published), CommitVerification::Current);
}
