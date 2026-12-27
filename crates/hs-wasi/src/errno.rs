//! Error numbers of WASI preview 1.

use std::io::{self, ErrorKind};

use hs_record::GuestFault;

/// An error number that a function returns to the program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Errno(pub u16);

impl Errno {
    pub const ACCES: Self = Self(2);
    pub const BADF: Self = Self(8);
    pub const EXIST: Self = Self(20);
    pub const FAULT: Self = Self(21);
    pub const INTR: Self = Self(27);
    pub const INVAL: Self = Self(28);
    pub const IO: Self = Self(29);
    pub const ISDIR: Self = Self(31);
    pub const LOOP: Self = Self(32);
    pub const NOENT: Self = Self(44);
    pub const NOSPC: Self = Self(51);
    pub const NOTDIR: Self = Self(54);
    pub const NOTEMPTY: Self = Self(55);
    pub const NOTSUP: Self = Self(58);
    pub const PIPE: Self = Self(64);
    pub const SPIPE: Self = Self(70);
    pub const XDEV: Self = Self(75);
    /// The path leads out of the directories the program may see.
    pub const NOTCAPABLE: Self = Self(76);
}

impl From<GuestFault> for Errno {
    fn from(_: GuestFault) -> Self {
        Self::FAULT
    }
}

impl From<io::Error> for Errno {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            ErrorKind::NotFound => Self::NOENT,
            ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => Self::ACCES,
            ErrorKind::AlreadyExists => Self::EXIST,
            ErrorKind::InvalidInput => Self::INVAL,
            ErrorKind::IsADirectory => Self::ISDIR,
            ErrorKind::NotADirectory => Self::NOTDIR,
            ErrorKind::DirectoryNotEmpty => Self::NOTEMPTY,
            ErrorKind::StorageFull => Self::NOSPC,
            ErrorKind::CrossesDevices => Self::XDEV,
            ErrorKind::BrokenPipe => Self::PIPE,
            ErrorKind::Unsupported => Self::NOTSUP,
            _ => Self::IO,
        }
    }
}
