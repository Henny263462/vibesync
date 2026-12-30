use crate::seal::{open, seal};
use crate::{Bytes, Error, Key, Person, Result};
use zeroize::Zeroizing;

const ENTRY: usize = 36;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ring(Vec<(u32, Key)>);

impl Ring {
    pub fn fresh() -> Result<Self> {
        Ok(Self(vec![(1, Key::fresh()?)]))
    }

    pub fn grown(&self) -> Result<Self> {
        let mut keys = self.0.clone();
        keys.push((self.epoch() + 1, Key::fresh()?));
        Ok(Self(keys))
    }

    pub fn epoch(&self) -> u32 {
        self.0.last().map_or(0, |(epoch, _)| *epoch)
    }

    fn key(&self, epoch: u32) -> Result<&Key> {
        self.0.iter().find(|(own, _)| *own == epoch).map(|(_, key)| key).ok_or(Error::Locked)
    }

    pub fn seal(&self, about: &[&str], data: &[u8]) -> Result<Bytes> {
        let (epoch, key) = self.0.last().ok_or(Error::Locked)?;
        seal(key, &[about, &[&epoch.to_string()]].concat(), data).map(Bytes)
    }

    pub fn open(&self, epoch: u32, about: &[&str], data: &[u8]) -> Result<Vec<u8>> {
        open(self.key(epoch)?, &[about, &[&epoch.to_string()]].concat(), data)
    }

    pub fn pack(&self) -> Zeroizing<Vec<u8>> {
        let mut out = Zeroizing::new(Vec::with_capacity(self.0.len() * ENTRY));
        for (epoch, key) in &self.0 {
            out.extend(epoch.to_le_bytes());
            out.extend(key.bytes());
        }
        out
    }

    pub fn unpack(data: &[u8]) -> Result<Self> {
        if data.is_empty() || !data.len().is_multiple_of(ENTRY) {
            return Err(Error::Damaged);
        }
        let entry = |part: &[u8]| Ok((u32::from_le_bytes([part[0], part[1], part[2], part[3]]), Key::from_slice(&part[4..])?));
        let keys = data.chunks(ENTRY).map(entry).collect::<Result<Vec<_>>>()?;
        if keys.windows(2).any(|pair| pair[0].0 >= pair[1].0) {
            return Err(Error::Damaged);
        }
        Ok(Self(keys))
    }

    pub fn for_person(&self, public: &[u8], space: &str) -> Result<Bytes> {
        Person::seal_to(public, &["ring", space], &self.pack()).map(Bytes)
    }

    pub fn from_person(person: &Person, space: &str, data: &[u8]) -> Result<Self> {
        Self::unpack(&Zeroizing::new(person.open(&["ring", space], data)?))
    }
}
