use crate::seal::{Key, open, seal};
use crate::{Bytes, Error, Result, random};
use sha2::{Digest, Sha256};
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

const LETTERS: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct Person([u8; 32]);

fn point(data: &[u8]) -> Result<PublicKey> {
    <[u8; 32]>::try_from(data).map(PublicKey::from).map_err(|_| Error::Damaged)
}

fn shared(pairs: [(&StaticSecret, &PublicKey); 2], names: [&[u8]; 3]) -> Result<Key> {
    let mut both = Zeroizing::new(Vec::with_capacity(64));
    for (secret, public) in pairs {
        let shared = secret.diffie_hellman(public);
        if !shared.was_contributory() {
            return Err(Error::Damaged);
        }
        both.extend(shared.as_bytes());
    }
    Ok(Key::derive(&both, &names.concat(), "vibesync/person"))
}

impl Person {
    pub fn fresh() -> Result<Self> {
        Ok(Self(random()?))
    }

    pub fn from_slice(data: &[u8]) -> Result<Self> {
        data.try_into().map(Self).map_err(|_| Error::Damaged)
    }

    pub fn secret(&self) -> &[u8] {
        &self.0
    }

    pub fn public(&self) -> Bytes {
        PublicKey::from(&StaticSecret::from(self.0)).as_bytes().to_vec().into()
    }

    pub fn open(&self, from: &[u8], about: &[&str], data: &[u8]) -> Result<Vec<u8>> {
        let (once, body) = data.split_at_checked(32).ok_or(Error::Damaged)?;
        let own = StaticSecret::from(self.0);
        let key = shared([(&own, &point(once)?), (&own, &point(from)?)], [once, from, &self.public()])?;
        open(&key, about, body)
    }

    pub fn seal_to(&self, to: &[u8], about: &[&str], data: &[u8]) -> Result<Vec<u8>> {
        let secret = StaticSecret::from(random::<32>()?);
        let (once, other) = (PublicKey::from(&secret), point(to)?);
        let key = shared([(&secret, &other), (&StaticSecret::from(self.0), &other)], [once.as_bytes(), &self.public(), to])?;
        Ok([once.as_bytes().as_slice(), &seal(&key, about, data)?].concat())
    }
}

pub(crate) fn letters(data: &[u8]) -> String {
    let bit = |at: usize| data.get(at / 8).is_some_and(|byte| byte >> (7 - at % 8) & 1 == 1);
    let letter = |at: usize| LETTERS[(0..5).fold(0, |sum, next| sum << 1 | usize::from(bit(at * 5 + next)))] as char;
    let all: Vec<char> = (0..data.len() * 8 / 5).map(letter).collect();
    all.chunks(4).map(|part| part.iter().collect::<String>()).collect::<Vec<_>>().join("-")
}

pub fn fingerprint(public: &[u8]) -> String {
    let hash = Sha256::new().chain_update(b"vibesync/fingerprint").chain_update(public).finalize();
    letters(&hash[..15])
}
