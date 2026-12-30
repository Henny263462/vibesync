use crate::{Error, Result, random};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use hkdf::Hkdf;
use sha2::Sha256;
use zeroize::{Zeroize, ZeroizeOnDrop};

const FORMAT: u8 = 1;
const NONCE: usize = 24;

#[derive(Clone, PartialEq, Eq, Zeroize, ZeroizeOnDrop)]
pub struct Key(pub(crate) [u8; 32]);

impl std::fmt::Debug for Key {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str("Key")
    }
}

impl Key {
    pub fn fresh() -> Result<Self> {
        Ok(Self(random()?))
    }

    pub fn from_slice(data: &[u8]) -> Result<Self> {
        data.try_into().map(Self).map_err(|_| Error::Damaged)
    }

    pub fn bytes(&self) -> &[u8] {
        &self.0
    }

    pub(crate) fn derive(secret: &[u8], salt: &[u8], purpose: &str) -> Self {
        let mut out = [0; 32];
        Hkdf::<Sha256>::new(Some(salt), secret).expand(purpose.as_bytes(), &mut out).expect("32 bytes fit");
        Self(out)
    }
}

pub(crate) fn context(parts: &[&str]) -> Vec<u8> {
    let mut out = Vec::new();
    for part in parts {
        out.extend((part.len() as u32).to_le_bytes());
        out.extend(part.as_bytes());
    }
    out
}

pub fn seal(key: &Key, about: &[&str], data: &[u8]) -> Result<Vec<u8>> {
    let nonce: [u8; NONCE] = random()?;
    let cipher = XChaCha20Poly1305::new(&key.0.into());
    let body = cipher.encrypt(&XNonce::from(nonce), Payload { msg: data, aad: &context(about) }).map_err(|_| Error::Damaged)?;
    let mut out = Vec::with_capacity(1 + NONCE + body.len());
    out.push(FORMAT);
    out.extend(nonce);
    out.extend(body);
    Ok(out)
}

pub fn open(key: &Key, about: &[&str], data: &[u8]) -> Result<Vec<u8>> {
    let (head, body) = data.split_at_checked(1 + NONCE).ok_or(Error::Damaged)?;
    if head[0] != FORMAT {
        return Err(Error::Damaged);
    }
    let nonce: [u8; NONCE] = head[1..].try_into().map_err(|_| Error::Damaged)?;
    let cipher = XChaCha20Poly1305::new(&key.0.into());
    cipher.decrypt(&XNonce::from(nonce), Payload { msg: body, aad: &context(about) }).map_err(|_| Error::Locked)
}
