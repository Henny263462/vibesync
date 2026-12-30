use crate::Bytes;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use vibesync_keys::{Ring, Seat};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Viewer,
    Editor,
    Owner,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Label {
    pub name: String,
    pub kind: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Space {
    pub id: String,
    pub role: Role,
    pub epoch: u32,
    pub ring: Bytes,
    pub by: Bytes,
    pub label: Bytes,
    pub head: u64,
    pub size: u64,
    pub members: u32,
    pub accepted: bool,
    pub owner: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct NewSpace {
    pub id: String,
    pub seat: Seat,
    pub label: Bytes,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Relabel {
    pub epoch: u32,
    pub label: Bytes,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    pub id: i64,
    pub email: String,
    pub name: String,
    pub public: Bytes,
    pub role: Role,
    pub accepted: bool,
    pub vouch: Bytes,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Found {
    pub id: i64,
    pub name: String,
    pub public: Bytes,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Add {
    pub user: i64,
    pub role: Role,
    pub epoch: u32,
    pub seat: Seat,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SetRole {
    pub role: Role,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct NewLink {
    pub id: String,
    pub proof: Bytes,
    pub role: Role,
    pub epoch: u32,
    pub pack: Bytes,
    pub uses: u32,
    pub days: u32,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Shared {
    pub id: String,
    pub role: Role,
    pub uses: u32,
    pub ends: i64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Knock {
    pub id: String,
    pub proof: Bytes,
    #[serde(default)]
    pub seat: Option<Seat>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Offered {
    pub space: String,
    pub role: Role,
    pub epoch: u32,
    pub pack: Bytes,
    pub label: Bytes,
    pub owner: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Rotate {
    pub was: u32,
    pub epoch: u32,
    pub remove: Vec<i64>,
    pub seats: BTreeMap<i64, Seat>,
    pub label: Bytes,
}

impl Label {
    pub fn seal(&self, ring: &Ring, space: &str) -> vibesync_keys::Result<Bytes> {
        ring.seal(&["label", space], &crate::pack(self))
    }

    pub fn open(ring: &Ring, epoch: u32, space: &str, data: &[u8]) -> vibesync_keys::Result<Self> {
        crate::unpack(&ring.open(epoch, &["label", space], data)?).ok_or(vibesync_keys::Error::Damaged)
    }
}
