use crate::{Bytes, Error, Key, Result, random};
use argon2::{Algorithm, Argon2, Params, Version};
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;
use zeroize::Zeroizing;

const MEMORY: u32 = 64 * 1024;
const ROUNDS: u32 = 3;
const MOST_MEMORY: u32 = 256 * 1024;
const MOST_ROUNDS: u32 = 10;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kdf {
    pub salt: Bytes,
    pub memory: u32,
    pub rounds: u32,
}

impl Kdf {
    pub fn fresh() -> Result<Self> {
        Ok(Self::with(random::<16>()?.to_vec()))
    }

    pub fn with(salt: Vec<u8>) -> Self {
        Self { salt: salt.into(), memory: MEMORY, rounds: ROUNDS }
    }

    pub fn is_fine(&self) -> bool {
        self.salt.len() == 16 && (MEMORY..=MOST_MEMORY).contains(&self.memory) && (ROUNDS..=MOST_ROUNDS).contains(&self.rounds)
    }
}

pub struct Stretched {
    pub auth: Key,
    pub(crate) wrap: Key,
}

pub fn stretch(password: &str, kdf: &Kdf) -> Result<Stretched> {
    if !kdf.is_fine() {
        return Err(Error::Weak);
    }
    let password = Zeroizing::new(password.nfkc().collect::<String>());
    let params = Params::new(kdf.memory, kdf.rounds, 1, Some(32)).map_err(|_| Error::Weak)?;
    let mut main = Zeroizing::new([0; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), &kdf.salt, main.as_mut())
        .map_err(|_| Error::Weak)?;
    let part = |purpose| Key::derive(main.as_ref(), &kdf.salt, purpose);
    Ok(Stretched { auth: part("vibesync/password/auth"), wrap: part("vibesync/password/wrap") })
}
