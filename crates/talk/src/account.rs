use crate::Bytes;
use crate::admin::Entry;
use serde::{Deserialize, Serialize};
use vibesync_keys::Locks;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct About {
    pub vibesync: u32,
    pub version: String,
    pub name: String,
    pub entry: Entry,
    pub mail: bool,
    pub setup: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Device {
    pub name: String,
    pub app: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Register {
    pub email: String,
    pub name: String,
    pub locks: Locks,
    pub lang: String,
    #[serde(default)]
    pub code: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Confirm,
    Waiting,
    Active,
    Blocked,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Registered {
    pub state: State,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Email {
    pub email: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Confirm {
    pub email: String,
    pub auth: Bytes,
    pub code: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Login {
    pub email: String,
    pub auth: Bytes,
    #[serde(default)]
    pub device: Device,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Session {
    pub token: String,
    pub secret: Bytes,
    pub me: Me,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Me {
    pub id: i64,
    pub email: String,
    pub name: String,
    pub public: Bytes,
    pub admin: bool,
    pub used: u64,
    pub limit: u64,
    #[serde(default)]
    pub life: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Rescue {
    pub email: String,
    pub proof: Bytes,
    #[serde(default)]
    pub locks: Option<Locks>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Rescued {
    pub secret: Bytes,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Proof {
    Password(Bytes),
    Mail(String),
    Device,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Relock {
    pub proof: Proof,
    pub locks: Locks,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Erase {
    pub proof: Proof,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Rename {
    pub name: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Signed {
    pub id: i64,
    pub name: String,
    pub app: String,
    pub made: i64,
    pub seen: i64,
    pub this: bool,
}
