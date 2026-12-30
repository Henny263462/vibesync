use crate::seal::{Key, open, seal};
use crate::{Bytes, Kdf, Person, Rescue, Result, stretch};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

const BY_PASSWORD: &[&str] = &["person", "password"];
const BY_RESCUE: &[&str] = &["person", "rescue"];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Locks {
    pub kdf: Kdf,
    pub auth: Bytes,
    pub public: Bytes,
    pub secret: Bytes,
    pub rescue: Bytes,
    pub rescue_proof: Bytes,
}

pub struct Fresh {
    pub person: Person,
    pub locks: Locks,
    pub rescue: Rescue,
}

fn plain(key: Key) -> Bytes {
    Bytes(key.bytes().to_vec())
}

pub fn relock(person: Person, password: &str) -> Result<Fresh> {
    let kdf = Kdf::fresh()?;
    let keys = stretch(password, &kdf)?;
    let rescue = Rescue::fresh()?;
    let locks = Locks {
        auth: plain(keys.auth),
        public: person.public(),
        secret: seal(&keys.wrap, BY_PASSWORD, person.secret())?.into(),
        rescue: seal(&rescue.wrap(), BY_RESCUE, person.secret())?.into(),
        rescue_proof: plain(rescue.proof()),
        kdf,
    };
    Ok(Fresh { person, locks, rescue })
}

pub fn create(password: &str) -> Result<Fresh> {
    relock(Person::fresh()?, password)
}

pub fn unlock(keys: &crate::Stretched, secret: &[u8]) -> Result<Person> {
    Person::from_slice(&Zeroizing::new(open(&keys.wrap, BY_PASSWORD, secret)?))
}

pub fn rescue(rescue: &Rescue, secret: &[u8]) -> Result<Person> {
    Person::from_slice(&Zeroizing::new(open(&rescue.wrap(), BY_RESCUE, secret)?))
}
