mod base;
mod data;
mod disk;
pub mod ink;
mod kind;
mod list;
mod mend;
mod mirror;
mod names;
mod pass;
mod put;
mod take;

pub use kind::Kind;
pub use mirror::{Mirror, Options};
pub use names::{is_safe, lower};
pub use pass::{Note, Why};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Sync(#[from] vibesync::Error),
    #[error("{0}")]
    File(#[from] std::io::Error),
}

impl From<vibesync::loro::LoroError> for Error {
    fn from(error: vibesync::loro::LoroError) -> Self {
        Self::Sync(error.into())
    }
}

impl From<vibesync::loro::LoroEncodeError> for Error {
    fn from(error: vibesync::loro::LoroEncodeError) -> Self {
        Self::Sync(error.into())
    }
}

pub type Result<T> = std::result::Result<T, Error>;
