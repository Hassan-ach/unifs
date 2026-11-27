use unifs_types::LookupId;

use crate::error::Error;

const RECOVERY_SET_SIZE: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PasswordChangeState {
    Started,
    NewEnvelopeUploaded,
    Done,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PasswordChangeEvent {
    EnvelopeUploaded,
    EnvelopeRevisionConflict,
    Finish,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PasswordChangeEffect {
    UploadNewEnvelope,
    FinishPasswordChange,
    RereadEnvelopeAndRetry,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PasswordChangeJournal {
    state: PasswordChangeState,
}

impl PasswordChangeJournal {
    #[must_use]
    pub fn start() -> (Self, PasswordChangeEffect) {
        (Self { state: PasswordChangeState::Started }, PasswordChangeEffect::UploadNewEnvelope)
    }

    #[must_use]
    pub fn state(&self) -> PasswordChangeState {
        self.state
    }

    pub fn apply(&mut self, event: PasswordChangeEvent) -> Result<PasswordChangeEffect, Error> {
        let (next, effect) = match (self.state, event) {
            (PasswordChangeState::Started, PasswordChangeEvent::EnvelopeUploaded) => (
                PasswordChangeState::NewEnvelopeUploaded,
                PasswordChangeEffect::FinishPasswordChange,
            ),
            (PasswordChangeState::Started, PasswordChangeEvent::EnvelopeRevisionConflict) => {
                (PasswordChangeState::Started, PasswordChangeEffect::RereadEnvelopeAndRetry)
            }
            (PasswordChangeState::NewEnvelopeUploaded, PasswordChangeEvent::Finish) => {
                (PasswordChangeState::Done, PasswordChangeEffect::None)
            }
            _ => return Err(Error::JournalInvalidTransition),
        };
        self.state = next;
        Ok(effect)
    }

    #[must_use]
    pub fn resume(&self) -> PasswordChangeEffect {
        match self.state {
            PasswordChangeState::Started => PasswordChangeEffect::UploadNewEnvelope,
            PasswordChangeState::NewEnvelopeUploaded => PasswordChangeEffect::FinishPasswordChange,
            PasswordChangeState::Done => PasswordChangeEffect::None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RotationState {
    Started,
    DualKeyEnvelopeUploaded,
    NewSnapshotWritten,
    OldKeyObjectsRemoved,
    SingleKeyEnvelopeUploaded,
    RecoverySetReplaced,
    Done,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RotationEvent {
    DualKeyUploaded,
    SnapshotWritten,
    OldKeyObjectsRemoved,
    SingleKeyUploaded,
    RecoverySetReplaced,
    Finish,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RotationEffect {
    UploadDualKeyEnvelope,
    WriteNewSnapshot,
    DeleteOldKeyObjects,
    UploadSingleKeyEnvelope,
    ReplaceRecoverySet,
    FinishRotation,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RotationJournal {
    state: RotationState,
}

impl RotationJournal {
    #[must_use]
    pub fn start() -> (Self, RotationEffect) {
        (Self { state: RotationState::Started }, RotationEffect::UploadDualKeyEnvelope)
    }

    #[must_use]
    pub fn state(&self) -> RotationState {
        self.state
    }

    pub fn apply(&mut self, event: RotationEvent) -> Result<RotationEffect, Error> {
        let (next, effect) = match (self.state, event) {
            (RotationState::Started, RotationEvent::DualKeyUploaded) => {
                (RotationState::DualKeyEnvelopeUploaded, RotationEffect::WriteNewSnapshot)
            }
            (RotationState::DualKeyEnvelopeUploaded, RotationEvent::SnapshotWritten) => {
                (RotationState::NewSnapshotWritten, RotationEffect::DeleteOldKeyObjects)
            }
            (RotationState::NewSnapshotWritten, RotationEvent::OldKeyObjectsRemoved) => {
                (RotationState::OldKeyObjectsRemoved, RotationEffect::UploadSingleKeyEnvelope)
            }
            (RotationState::OldKeyObjectsRemoved, RotationEvent::SingleKeyUploaded) => {
                (RotationState::SingleKeyEnvelopeUploaded, RotationEffect::ReplaceRecoverySet)
            }
            (RotationState::SingleKeyEnvelopeUploaded, RotationEvent::RecoverySetReplaced) => {
                (RotationState::RecoverySetReplaced, RotationEffect::FinishRotation)
            }
            (RotationState::RecoverySetReplaced, RotationEvent::Finish) => {
                (RotationState::Done, RotationEffect::None)
            }
            _ => return Err(Error::JournalInvalidTransition),
        };
        self.state = next;
        Ok(effect)
    }

    #[must_use]
    pub fn resume(&self) -> RotationEffect {
        match self.state {
            RotationState::Started => RotationEffect::UploadDualKeyEnvelope,
            RotationState::DualKeyEnvelopeUploaded => RotationEffect::WriteNewSnapshot,
            RotationState::NewSnapshotWritten => RotationEffect::DeleteOldKeyObjects,
            RotationState::OldKeyObjectsRemoved => RotationEffect::UploadSingleKeyEnvelope,
            RotationState::SingleKeyEnvelopeUploaded => RotationEffect::ReplaceRecoverySet,
            RotationState::RecoverySetReplaced => RotationEffect::FinishRotation,
            RotationState::Done => RotationEffect::None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryReplacementState {
    Generated,
    NewCopiesUploaded,
    EnvelopeUploaded,
    UserConfirmed,
    OldCopiesDeleted,
    Done,
    RolledBack,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryReplacementEvent {
    NewCopiesUploaded,
    EnvelopeUploaded,
    EnvelopeUnchanged,
    UserConfirmed,
    OldCopiesDeleted,
    Finish,
    Abort,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryReplacementEffect {
    UploadNewCopies,
    UploadNewEnvelopeIfChanged,
    ShowKeysForConfirmation,
    DeleteOldCopies,
    FinishRecoveryReplacement,
    DeleteNewCopies,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryCrashDecision {
    RollBackAndDeleteNewCopies,
    Resume(RecoveryReplacementEffect),
    Complete,
    RolledBack,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecoveryReplacementJournal {
    state: RecoveryReplacementState,
    lookup_ids: Vec<LookupId>,
}

impl RecoveryReplacementJournal {
    pub fn start(lookup_ids: Vec<LookupId>) -> Result<(Self, RecoveryReplacementEffect), Error> {
        if lookup_ids.len() != RECOVERY_SET_SIZE || !are_distinct(&lookup_ids) {
            return Err(Error::JournalRecoverySetShape);
        }
        Ok((
            Self { state: RecoveryReplacementState::Generated, lookup_ids },
            RecoveryReplacementEffect::UploadNewCopies,
        ))
    }

    #[must_use]
    pub fn state(&self) -> RecoveryReplacementState {
        self.state
    }

    #[must_use]
    pub fn lookup_ids(&self) -> &[LookupId] {
        &self.lookup_ids
    }

    pub fn apply(
        &mut self,
        event: RecoveryReplacementEvent,
    ) -> Result<RecoveryReplacementEffect, Error> {
        let (next, effect) = match (self.state, event) {
            (RecoveryReplacementState::Generated, RecoveryReplacementEvent::NewCopiesUploaded) => (
                RecoveryReplacementState::NewCopiesUploaded,
                RecoveryReplacementEffect::UploadNewEnvelopeIfChanged,
            ),
            (
                RecoveryReplacementState::NewCopiesUploaded,
                RecoveryReplacementEvent::EnvelopeUploaded,
            ) => (
                RecoveryReplacementState::EnvelopeUploaded,
                RecoveryReplacementEffect::ShowKeysForConfirmation,
            ),
            (
                RecoveryReplacementState::NewCopiesUploaded,
                RecoveryReplacementEvent::EnvelopeUnchanged,
            ) => (
                RecoveryReplacementState::NewCopiesUploaded,
                RecoveryReplacementEffect::ShowKeysForConfirmation,
            ),
            (
                RecoveryReplacementState::NewCopiesUploaded
                | RecoveryReplacementState::EnvelopeUploaded,
                RecoveryReplacementEvent::UserConfirmed,
            ) => (
                RecoveryReplacementState::UserConfirmed,
                RecoveryReplacementEffect::DeleteOldCopies,
            ),
            (
                RecoveryReplacementState::UserConfirmed,
                RecoveryReplacementEvent::OldCopiesDeleted,
            ) => (
                RecoveryReplacementState::OldCopiesDeleted,
                RecoveryReplacementEffect::FinishRecoveryReplacement,
            ),
            (RecoveryReplacementState::OldCopiesDeleted, RecoveryReplacementEvent::Finish) => {
                (RecoveryReplacementState::Done, RecoveryReplacementEffect::None)
            }
            (
                RecoveryReplacementState::Generated
                | RecoveryReplacementState::NewCopiesUploaded
                | RecoveryReplacementState::EnvelopeUploaded,
                RecoveryReplacementEvent::Abort,
            ) => (RecoveryReplacementState::RolledBack, RecoveryReplacementEffect::DeleteNewCopies),
            _ => return Err(Error::JournalInvalidTransition),
        };
        self.state = next;
        Ok(effect)
    }

    #[must_use]
    pub fn after_crash(&self) -> RecoveryCrashDecision {
        match self.state {
            RecoveryReplacementState::Generated
            | RecoveryReplacementState::NewCopiesUploaded
            | RecoveryReplacementState::EnvelopeUploaded => {
                RecoveryCrashDecision::RollBackAndDeleteNewCopies
            }
            RecoveryReplacementState::UserConfirmed => {
                RecoveryCrashDecision::Resume(RecoveryReplacementEffect::DeleteOldCopies)
            }
            RecoveryReplacementState::OldCopiesDeleted => {
                RecoveryCrashDecision::Resume(RecoveryReplacementEffect::FinishRecoveryReplacement)
            }
            RecoveryReplacementState::Done => RecoveryCrashDecision::Complete,
            RecoveryReplacementState::RolledBack => RecoveryCrashDecision::RolledBack,
        }
    }
}

fn are_distinct(lookup_ids: &[LookupId]) -> bool {
    for (index, lookup) in lookup_ids.iter().enumerate() {
        if lookup_ids.iter().skip(index + 1).any(|other| other == lookup) {
            return false;
        }
    }
    true
}
