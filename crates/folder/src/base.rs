use crate::Result;
use crate::disk::Stamp;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Base {
    pub path: String,
    pub stamp: Stamp,
    pub hash: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub at: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub mine: bool,
    #[serde(skip)]
    pub missed: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Memory {
    pub space: String,
    pub files: BTreeMap<String, Base>,
}

impl Memory {
    pub fn load(path: &Path, space: &str) -> Self {
        let own = fs::read(path).ok().and_then(|data| serde_json::from_slice::<Self>(&data).ok());
        own.filter(|own| own.space == space).unwrap_or_else(|| Self { space: space.into(), files: BTreeMap::new() })
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        let part = path.with_extension("part");
        fs::write(&part, serde_json::to_vec(self).unwrap_or_default())?;
        fs::rename(part, path)?;
        Ok(())
    }
}
