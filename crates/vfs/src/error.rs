use std::fmt;

use types::ErrorKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Error {
    InvalidRecord,
    DuplicateNodeId,
    MissingRoot,
    MultipleRoots,
    RootNotFolder,
    MissingParent,
    Cycle,
    DuplicateSiblingName,
    NodeNotFound,
    NodeExists,
    InvalidNode,
    RootProtected,
    ParentNotFolder,
    MoveIntoSelf,
    MoveIntoDescendant,
    InvalidName,
    DuplicateName,
    InvalidTimestamp,
    TimestampBeforeCreation,
}

impl Error {
    pub const ALL: [Self; 19] = [
        Self::InvalidRecord,
        Self::DuplicateNodeId,
        Self::MissingRoot,
        Self::MultipleRoots,
        Self::RootNotFolder,
        Self::MissingParent,
        Self::Cycle,
        Self::DuplicateSiblingName,
        Self::NodeNotFound,
        Self::NodeExists,
        Self::InvalidNode,
        Self::RootProtected,
        Self::ParentNotFolder,
        Self::MoveIntoSelf,
        Self::MoveIntoDescendant,
        Self::InvalidName,
        Self::DuplicateName,
        Self::InvalidTimestamp,
        Self::TimestampBeforeCreation,
    ];

    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::InvalidRecord => "vfs.tree.invalid_record",
            Self::DuplicateNodeId => "vfs.tree.duplicate_node_id",
            Self::MissingRoot => "vfs.tree.missing_root",
            Self::MultipleRoots => "vfs.tree.multiple_roots",
            Self::RootNotFolder => "vfs.tree.root_not_folder",
            Self::MissingParent => "vfs.tree.missing_parent",
            Self::Cycle => "vfs.tree.cycle",
            Self::DuplicateSiblingName => "vfs.tree.duplicate_sibling_name",
            Self::NodeNotFound => "vfs.node.not_found",
            Self::NodeExists => "vfs.node.exists",
            Self::InvalidNode => "vfs.node.invalid",
            Self::RootProtected => "vfs.node.root_protected",
            Self::ParentNotFolder => "vfs.parent.not_folder",
            Self::MoveIntoSelf => "vfs.move.into_self",
            Self::MoveIntoDescendant => "vfs.move.into_descendant",
            Self::InvalidName => "vfs.name.invalid",
            Self::DuplicateName => "vfs.name.duplicate",
            Self::InvalidTimestamp => "vfs.timestamp.invalid",
            Self::TimestampBeforeCreation => "vfs.timestamp.before_creation",
        }
    }

    #[must_use]
    pub const fn kind(self) -> ErrorKind {
        match self {
            Self::InvalidRecord
            | Self::DuplicateNodeId
            | Self::MissingRoot
            | Self::MultipleRoots
            | Self::RootNotFolder
            | Self::MissingParent
            | Self::Cycle
            | Self::DuplicateSiblingName
            | Self::InvalidNode
            | Self::InvalidTimestamp
            | Self::TimestampBeforeCreation => ErrorKind::Integrity,
            Self::NodeNotFound => ErrorKind::NotFound,
            Self::NodeExists | Self::DuplicateName => ErrorKind::Conflict,
            Self::RootProtected
            | Self::ParentNotFolder
            | Self::MoveIntoSelf
            | Self::MoveIntoDescendant
            | Self::InvalidName => ErrorKind::UserActionRequired,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for Error {}
