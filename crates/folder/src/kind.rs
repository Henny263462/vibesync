use crate::{Result, data, ink};
use serde::{Deserialize, Serialize};
use vibesync::loro::LoroDoc;

const TEXTS: [&str; 3] = ["md", "txt", "csv"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Text,
    Data,
    Ink,
    File,
}

impl Kind {
    pub fn of(path: &str, bytes: &[u8]) -> Self {
        let ending = path.rsplit_once('.').map(|(_, ending)| ending.to_lowercase()).unwrap_or_default();
        let Ok(text) = std::str::from_utf8(bytes) else { return Self::File };
        match ending.as_str() {
            ending if TEXTS.contains(&ending) => Self::Text,
            "json" if data::parse(bytes).is_some() => Self::Data,
            "svg" if ink::parse(text).is_some() => Self::Ink,
            _ => Self::File,
        }
    }

    pub(crate) fn apply(self, loro: &LoroDoc, bytes: &[u8], fill: bool) -> Result<()> {
        let base = loro.get_map("base");
        if base.get("kind").is_none() {
            base.insert("kind", format!("{self:?}").as_str())?;
        }
        let text = String::from_utf8_lossy(bytes);
        match self {
            Self::Text if !fill => vibesync::set_text(&loro.get_text("text"), &text)?,
            Self::Data => {
                if let Some(value) = data::parse(bytes) {
                    data::apply(loro, value, fill)?;
                }
            }
            Self::Ink => {
                if let Some(sketch) = ink::parse(&text) {
                    ink::apply(loro, &sketch, fill)?;
                }
            }
            _ => {}
        }
        loro.commit();
        Ok(())
    }

    pub(crate) fn render(self, loro: &LoroDoc) -> Option<Vec<u8>> {
        loro.get_map("base").get("kind")?;
        match self {
            Self::Text => Some(loro.get_text("text").to_string().into_bytes()),
            Self::Data => Some(data::render(loro)),
            Self::Ink => Some(ink::render(loro).into_bytes()),
            Self::File => None,
        }
    }

    pub(crate) fn is_same(self, one: &[u8], two: &[u8]) -> bool {
        one == two || self == Self::Data && data::parse(one).is_some_and(|one| data::parse(two) == Some(one))
    }
}
