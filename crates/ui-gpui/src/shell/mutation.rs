use super::prelude::*;

pub(crate) enum Mutation {
    NewFolder {
        name: gpui_kit::Entity<InputState>,
        empty: bool,
        failure: Option<Failure>,
        submitting: bool,
    },
    Rename {
        node: protocol::NodeSummary,
        name: gpui_kit::Entity<InputState>,
        empty: bool,
        failure: Option<Failure>,
        submitting: bool,
    },
}

impl Mutation {
    pub(super) fn name(&self) -> &gpui_kit::Entity<InputState> {
        match self {
            Self::NewFolder { name, .. } | Self::Rename { name, .. } => name,
        }
    }

    pub(super) fn submitting(&self) -> bool {
        match self {
            Self::NewFolder { submitting, .. } | Self::Rename { submitting, .. } => *submitting,
        }
    }

    pub(super) fn feedback(&mut self, empty: bool, failure: Option<Failure>) {
        match self {
            Self::NewFolder { empty: slot, failure: failure_slot, .. }
            | Self::Rename { empty: slot, failure: failure_slot, .. } => {
                *slot = empty;
                *failure_slot = failure;
            }
        }
    }

    pub(super) fn begin_submitting(&mut self) {
        match self {
            Self::NewFolder { submitting, empty, failure, .. }
            | Self::Rename { submitting, empty, failure, .. } => {
                *submitting = true;
                *empty = false;
                *failure = None;
            }
        }
    }

    pub(super) fn fail(&mut self, failure: Failure) {
        match self {
            Self::NewFolder { submitting, failure: slot, .. }
            | Self::Rename { submitting, failure: slot, .. } => {
                *submitting = false;
                *slot = Some(failure);
            }
        }
    }
}

pub(crate) struct MovePicker {
    pub node: protocol::NodeSummary,
    pub folder: types::NodeId,
    pub path: Vec<(types::NodeId, String)>,
    pub folders: Vec<protocol::NodeSummary>,
    pub loading: bool,
    pub failure: Option<Failure>,
    pub submitting: bool,
}
