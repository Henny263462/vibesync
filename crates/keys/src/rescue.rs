use crate::person::letters;
use crate::{Error, Key, Result, random};
use zeroize::{Zeroize, ZeroizeOnDrop};

#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct Rescue([u8; 20]);

fn value(letter: char) -> Option<u8> {
    let letter = match letter.to_ascii_uppercase() {
        'O' => '0',
        'I' | 'L' => '1',
        other => other,
    };
    "0123456789ABCDEFGHJKMNPQRSTVWXYZ".find(letter).map(|at| at as u8)
}

impl Rescue {
    pub fn fresh() -> Result<Self> {
        Ok(Self(random()?))
    }

    pub fn parse(text: &str) -> Result<Self> {
        let clean = text.chars().filter(|letter| !letter.is_whitespace() && *letter != '-');
        let values: Vec<u8> = clean.map(value).collect::<Option<_>>().ok_or(Error::Damaged)?;
        if values.len() != 32 {
            return Err(Error::Damaged);
        }
        let mut out = [0; 20];
        for (group, target) in values.chunks(8).zip(out.chunks_mut(5)) {
            let all = group.iter().fold(0_u64, |sum, value| sum << 5 | u64::from(*value));
            target.copy_from_slice(&all.to_be_bytes()[3..]);
        }
        Ok(Self(out))
    }

    pub fn text(&self) -> String {
        letters(&self.0)
    }

    pub fn proof(&self) -> Key {
        Key::derive(&self.0, &[], "vibesync/rescue/proof")
    }

    pub(crate) fn wrap(&self) -> Key {
        Key::derive(&self.0, &[], "vibesync/rescue/wrap")
    }
}
