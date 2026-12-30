mod account;
mod bytes;
mod grant;
mod invite;
mod password;
mod person;
mod rescue;
mod ring;
mod seal;

pub use account::{Fresh, Locks, create, relock, rescue, unlock};
pub use bytes::Bytes;
pub use grant::{Grant, Seat};
pub use invite::Link;
pub use password::{Kdf, Stretched, stretch};
pub use person::{Person, fingerprint};
pub use rescue::Rescue;
pub use ring::Ring;
pub use seal::{Key, open, seal};

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum Error {
    #[error("the key does not fit")]
    Locked,
    #[error("the data is damaged")]
    Damaged,
    #[error("the server asks for weak protection")]
    Weak,
    #[error("no random numbers")]
    Random,
}

pub type Result<T> = std::result::Result<T, Error>;

pub fn random<const N: usize>() -> Result<[u8; N]> {
    let mut out = [0; N];
    getrandom::fill(&mut out).map_err(|_| Error::Random)?;
    Ok(out)
}

pub fn fresh_id() -> Result<String> {
    Ok(random::<16>()?.iter().map(|byte| format!("{byte:02x}")).collect())
}

pub fn is_id(text: &str) -> bool {
    text.len() == 32 && text.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

#[cfg(test)]
mod tests;
