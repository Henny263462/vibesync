use crate::account::State;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Entry {
    Open,
    Request,
    #[default]
    Invite,
    Closed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Way {
    #[default]
    None,
    Resend,
    Smtp,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Safety {
    #[default]
    Starttls,
    Tls,
    None,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rules {
    pub name: String,
    pub address: String,
    pub entry: Entry,
    pub confirm: bool,
    pub limit: u64,
}

impl Default for Rules {
    fn default() -> Self {
        Self { name: "VibeSync".into(), address: String::new(), entry: Entry::Invite, confirm: true, limit: 1 << 30 }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Post {
    pub way: Way,
    pub from: String,
    pub host: String,
    pub port: u16,
    pub user: String,
    pub safety: Safety,
    pub has_secret: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secret: Option<String>,
}

impl Default for Post {
    fn default() -> Self {
        Self {
            way: Way::None,
            from: String::new(),
            host: String::new(),
            port: 587,
            user: String::new(),
            safety: Safety::Starttls,
            has_secret: false,
            secret: None,
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct User {
    pub id: i64,
    pub email: String,
    pub name: String,
    pub state: State,
    pub admin: bool,
    pub made: i64,
    pub seen: Option<i64>,
    pub used: u64,
    pub limit: Option<u64>,
    pub spaces: u32,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Edit {
    pub state: Option<State>,
    pub admin: Option<bool>,
    #[serde(with = "double")]
    pub limit: Option<Option<u64>>,
}

mod double {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(value: &Option<Option<u64>>, out: S) -> Result<S::Ok, S::Error> {
        value.flatten().serialize(out)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(data: D) -> Result<Option<Option<u64>>, D::Error> {
        Option::deserialize(data).map(Some)
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct NewTicket {
    #[serde(default)]
    pub email: String,
    pub uses: u32,
    pub days: u32,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Ticket {
    pub code: String,
    pub email: String,
    pub uses: u32,
    pub ends: i64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Overview {
    pub users: u32,
    pub waiting: u32,
    pub spaces: u32,
    pub used: u64,
    pub online: u32,
    pub version: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Backup {
    pub name: String,
    pub size: u64,
    pub made: i64,
}
