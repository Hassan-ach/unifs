#![allow(clippy::unwrap_used)]

use crypto::{
    Error, PasswordChangeEffect, PasswordChangeEvent, PasswordChangeJournal, PasswordChangeState,
    RecoveryCrashDecision, RecoveryReplacementEffect, RecoveryReplacementEvent,
    RecoveryReplacementJournal, RecoveryReplacementState,
};
use types::LookupId;

fn lookup(value: u8) -> LookupId {
    LookupId::from_bytes([value; 16])
}

fn recovery_ids() -> Vec<LookupId> {
    (1..=5).map(lookup).collect()
}

#[test]
fn password_change_follows_the_two_step_journal() {
    let (mut journal, effect) = PasswordChangeJournal::start();
    assert_eq!(journal.state(), PasswordChangeState::Started);
    assert_eq!(effect, PasswordChangeEffect::UploadNewEnvelope);
    assert_eq!(
        journal.apply(PasswordChangeEvent::EnvelopeUploaded).unwrap(),
        PasswordChangeEffect::FinishPasswordChange
    );
    assert_eq!(journal.state(), PasswordChangeState::NewEnvelopeUploaded);
    assert_eq!(journal.apply(PasswordChangeEvent::Finish).unwrap(), PasswordChangeEffect::None);
    assert_eq!(journal.state(), PasswordChangeState::Done);
}

#[test]
fn a_password_change_revision_conflict_retries_from_started() {
    let (mut journal, _) = PasswordChangeJournal::start();
    assert_eq!(
        journal.apply(PasswordChangeEvent::EnvelopeRevisionConflict).unwrap(),
        PasswordChangeEffect::RereadEnvelopeAndRetry
    );
    assert_eq!(journal.state(), PasswordChangeState::Started);
}

#[test]
fn password_change_rejects_invalid_and_terminal_transitions() {
    let (mut journal, _) = PasswordChangeJournal::start();
    assert_eq!(
        journal.apply(PasswordChangeEvent::Finish).unwrap_err(),
        Error::JournalInvalidTransition
    );
    journal.apply(PasswordChangeEvent::EnvelopeUploaded).unwrap();
    assert_eq!(
        journal.apply(PasswordChangeEvent::EnvelopeRevisionConflict).unwrap_err(),
        Error::JournalInvalidTransition
    );
    assert_eq!(journal.state(), PasswordChangeState::NewEnvelopeUploaded);
    journal.apply(PasswordChangeEvent::Finish).unwrap();
    assert_eq!(
        journal.apply(PasswordChangeEvent::Finish).unwrap_err(),
        Error::JournalInvalidTransition
    );
}

#[test]
fn password_change_resume_returns_the_next_action_for_each_state() {
    let (mut journal, _) = PasswordChangeJournal::start();
    assert_eq!(journal.resume(), PasswordChangeEffect::UploadNewEnvelope);
    journal.apply(PasswordChangeEvent::EnvelopeUploaded).unwrap();
    assert_eq!(journal.resume(), PasswordChangeEffect::FinishPasswordChange);
    journal.apply(PasswordChangeEvent::Finish).unwrap();
    assert_eq!(journal.resume(), PasswordChangeEffect::None);
}

#[test]
fn recovery_replacement_requires_exactly_five_distinct_lookup_ids() {
    assert_eq!(
        RecoveryReplacementJournal::start(vec![]).unwrap_err(),
        Error::JournalRecoverySetShape
    );
    assert_eq!(
        RecoveryReplacementJournal::start((1..=4).map(lookup).collect()).unwrap_err(),
        Error::JournalRecoverySetShape
    );
    assert_eq!(
        RecoveryReplacementJournal::start((1..=6).map(lookup).collect()).unwrap_err(),
        Error::JournalRecoverySetShape
    );
    let duplicated = vec![lookup(1), lookup(1), lookup(2), lookup(3), lookup(4)];
    assert_eq!(
        RecoveryReplacementJournal::start(duplicated).unwrap_err(),
        Error::JournalRecoverySetShape
    );
    let (journal, effect) = RecoveryReplacementJournal::start(recovery_ids()).unwrap();
    assert_eq!(journal.state(), RecoveryReplacementState::Generated);
    assert_eq!(effect, RecoveryReplacementEffect::UploadNewCopies);
    assert_eq!(journal.lookup_ids(), recovery_ids().as_slice());
}

#[test]
fn recovery_replacement_walks_the_confirmed_path() {
    let (mut journal, _) = RecoveryReplacementJournal::start(recovery_ids()).unwrap();
    assert_eq!(
        journal.apply(RecoveryReplacementEvent::NewCopiesUploaded).unwrap(),
        RecoveryReplacementEffect::UploadNewEnvelopeIfChanged
    );
    assert_eq!(
        journal.apply(RecoveryReplacementEvent::EnvelopeUploaded).unwrap(),
        RecoveryReplacementEffect::ShowKeysForConfirmation
    );
    assert_eq!(
        journal.apply(RecoveryReplacementEvent::UserConfirmed).unwrap(),
        RecoveryReplacementEffect::DeleteOldCopies
    );
    assert_eq!(
        journal.apply(RecoveryReplacementEvent::OldCopiesDeleted).unwrap(),
        RecoveryReplacementEffect::FinishRecoveryReplacement
    );
    assert_eq!(
        journal.apply(RecoveryReplacementEvent::Finish).unwrap(),
        RecoveryReplacementEffect::None
    );
    assert_eq!(journal.state(), RecoveryReplacementState::Done);
}

#[test]
fn recovery_replacement_supports_an_unchanged_envelope() {
    let (mut journal, _) = RecoveryReplacementJournal::start(recovery_ids()).unwrap();
    journal.apply(RecoveryReplacementEvent::NewCopiesUploaded).unwrap();
    assert_eq!(
        journal.apply(RecoveryReplacementEvent::EnvelopeUnchanged).unwrap(),
        RecoveryReplacementEffect::ShowKeysForConfirmation
    );
    assert_eq!(journal.state(), RecoveryReplacementState::NewCopiesUploaded);
    assert_eq!(
        journal.apply(RecoveryReplacementEvent::UserConfirmed).unwrap(),
        RecoveryReplacementEffect::DeleteOldCopies
    );
}

#[test]
fn recovery_replacement_rolls_back_before_confirmation_only() {
    for events in [
        vec![],
        vec![RecoveryReplacementEvent::NewCopiesUploaded],
        vec![
            RecoveryReplacementEvent::NewCopiesUploaded,
            RecoveryReplacementEvent::EnvelopeUploaded,
        ],
    ] {
        let (mut journal, _) = RecoveryReplacementJournal::start(recovery_ids()).unwrap();
        for event in events {
            journal.apply(event).unwrap();
        }
        assert_eq!(
            journal.apply(RecoveryReplacementEvent::Abort).unwrap(),
            RecoveryReplacementEffect::DeleteNewCopies
        );
        assert_eq!(journal.state(), RecoveryReplacementState::RolledBack);
        assert_eq!(journal.after_crash(), RecoveryCrashDecision::RolledBack);
    }

    let (mut journal, _) = RecoveryReplacementJournal::start(recovery_ids()).unwrap();
    journal.apply(RecoveryReplacementEvent::NewCopiesUploaded).unwrap();
    journal.apply(RecoveryReplacementEvent::EnvelopeUnchanged).unwrap();
    journal.apply(RecoveryReplacementEvent::UserConfirmed).unwrap();
    assert_eq!(
        journal.apply(RecoveryReplacementEvent::Abort).unwrap_err(),
        Error::JournalInvalidTransition
    );
}

#[test]
fn recovery_crash_decisions_match_the_rollback_boundary() {
    let (mut journal, _) = RecoveryReplacementJournal::start(recovery_ids()).unwrap();
    assert_eq!(journal.after_crash(), RecoveryCrashDecision::RollBackAndDeleteNewCopies);
    journal.apply(RecoveryReplacementEvent::NewCopiesUploaded).unwrap();
    assert_eq!(journal.after_crash(), RecoveryCrashDecision::RollBackAndDeleteNewCopies);
    journal.apply(RecoveryReplacementEvent::EnvelopeUploaded).unwrap();
    assert_eq!(journal.after_crash(), RecoveryCrashDecision::RollBackAndDeleteNewCopies);
    journal.apply(RecoveryReplacementEvent::UserConfirmed).unwrap();
    assert_eq!(
        journal.after_crash(),
        RecoveryCrashDecision::Resume(RecoveryReplacementEffect::DeleteOldCopies)
    );
    journal.apply(RecoveryReplacementEvent::OldCopiesDeleted).unwrap();
    assert_eq!(
        journal.after_crash(),
        RecoveryCrashDecision::Resume(RecoveryReplacementEffect::FinishRecoveryReplacement)
    );
    journal.apply(RecoveryReplacementEvent::Finish).unwrap();
    assert_eq!(journal.after_crash(), RecoveryCrashDecision::Complete);
}

#[test]
fn recovery_replacement_rejects_invalid_transitions_without_moving() {
    let (mut journal, _) = RecoveryReplacementJournal::start(recovery_ids()).unwrap();
    for event in [
        RecoveryReplacementEvent::EnvelopeUploaded,
        RecoveryReplacementEvent::EnvelopeUnchanged,
        RecoveryReplacementEvent::UserConfirmed,
        RecoveryReplacementEvent::OldCopiesDeleted,
        RecoveryReplacementEvent::Finish,
    ] {
        assert_eq!(journal.apply(event).unwrap_err(), Error::JournalInvalidTransition);
        assert_eq!(journal.state(), RecoveryReplacementState::Generated);
    }
}
