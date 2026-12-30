use vibesync_talk::Fault;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the server cannot be reached: {0}")]
    Offline(String),
    #[error("the server says {0:?}")]
    Refused(Fault, Option<String>),
    #[error("nobody is signed in")]
    SignedOut,
    #[error("this is not a VibeSync server")]
    Foreign,
    #[error("the server needs a newer version of this app")]
    Old,
    #[error("the key of this person has changed")]
    KeyChanged,
    #[error("you may only read here")]
    ReadOnly,
    #[error("this space does not exist")]
    NoSpace,
    #[error("this name is not allowed")]
    Name,
    #[error(transparent)]
    Keys(#[from] vibesync_keys::Error),
    #[error("the local data cannot be used: {0}")]
    Local(String),
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub(crate) fn local(error: impl std::fmt::Display) -> Self {
        Self::Local(error.to_string())
    }

    pub fn fault(&self) -> Option<Fault> {
        if let Self::Refused(fault, _) = self { Some(*fault) } else { None }
    }
}

impl From<reqwest::Error> for Error {
    fn from(error: reqwest::Error) -> Self {
        Self::Offline(error.without_url().to_string())
    }
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self::local(error)
    }
}

macro_rules! local {
    ($($kind:ty),*) => {
        $(impl From<$kind> for Error {
            fn from(error: $kind) -> Self {
                Self::local(error)
            }
        })*
    };
}

local!(redb::DatabaseError, redb::TransactionError, redb::TableError, redb::StorageError, redb::CommitError, loro::LoroError, loro::LoroEncodeError);
