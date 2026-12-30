use crate::seal::{open, seal};
use crate::{Bytes, Error, Grant, Key, Result, fresh_id, is_id};
use zeroize::Zeroizing;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub id: String,
    secret: Key,
}

impl Link {
    pub fn fresh() -> Result<Self> {
        Ok(Self { id: fresh_id()?, secret: Key::fresh()? })
    }

    pub fn code(&self) -> String {
        format!("{}.{}", self.id, Bytes(self.secret.bytes().to_vec()).text())
    }

    pub fn parse(text: &str) -> Result<Self> {
        let code = text.trim().rsplit('#').next().unwrap_or_default();
        let (id, secret) = code.split_once('.').ok_or(Error::Damaged)?;
        let secret = Bytes::parse(secret).ok_or(Error::Damaged)?;
        if !is_id(id) {
            return Err(Error::Damaged);
        }
        Ok(Self { id: id.into(), secret: Key::from_slice(&secret)? })
    }

    pub fn proof(&self) -> Bytes {
        Bytes(Key::derive(self.secret.bytes(), self.id.as_bytes(), "vibesync/link/proof").bytes().to_vec())
    }

    fn wrap(&self) -> Key {
        Key::derive(self.secret.bytes(), self.id.as_bytes(), "vibesync/link/wrap")
    }

    pub fn lock(&self, space: &str, grant: &Grant) -> Result<Bytes> {
        seal(&self.wrap(), &["link", space], &grant.pack()).map(Bytes)
    }

    pub fn unlock(&self, space: &str, data: &[u8]) -> Result<Grant> {
        Grant::unpack(&Zeroizing::new(open(&self.wrap(), &["link", space], data)?))
    }
}
