use crate::{Bytes, Error, Person, Result, Ring};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

const PUBLIC: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grant {
    pub owner: Bytes,
    pub ring: Ring,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seat {
    pub ring: Bytes,
    pub vouch: Bytes,
}

impl Grant {
    pub fn fresh(owner: &Person) -> Result<Self> {
        Ok(Self { owner: owner.public(), ring: Ring::fresh()? })
    }

    pub fn grown(&self) -> Result<Self> {
        Ok(Self { owner: self.owner.clone(), ring: self.ring.grown()? })
    }

    pub(crate) fn pack(&self) -> Zeroizing<Vec<u8>> {
        Zeroizing::new([&self.owner[..], &self.ring.pack()].concat())
    }

    pub(crate) fn unpack(data: &[u8]) -> Result<Self> {
        let (owner, ring) = data.split_at_checked(PUBLIC).ok_or(Error::Damaged)?;
        Ok(Self { owner: owner.to_vec().into(), ring: Ring::unpack(ring)? })
    }

    pub fn seat(&self, from: &Person, to: &[u8], space: &str) -> Result<Seat> {
        let ring = from.seal_to(to, &["ring", space], &self.pack())?.into();
        Ok(Seat { ring, vouch: self.ring.seal(&["member", space], to)? })
    }

    pub fn open(person: &Person, from: &[u8], space: &str, data: &[u8]) -> Result<Self> {
        let grant = Self::unpack(&Zeroizing::new(person.open(from, &["ring", space], data)?))?;
        if *from == *person.public() || *from == *grant.owner { Ok(grant) } else { Err(Error::Locked) }
    }

    pub fn follows(&self, old: &Self) -> bool {
        self.owner == old.owner && self.ring.contains(&old.ring)
    }

    pub fn knows(&self, epoch: u32, space: &str, public: &[u8], vouch: &[u8]) -> bool {
        self.ring.open(epoch, &["member", space], vouch).is_ok_and(|told| told == public)
    }
}
