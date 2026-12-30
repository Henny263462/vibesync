pub mod account;
pub mod admin;
pub mod change;
pub mod live;
pub mod space;

pub use vibesync_keys::Bytes;

use serde::{Deserialize, Serialize, de::DeserializeOwned};

pub const VERSION: u32 = 1;
pub const MOST_CHANGE: usize = 4 * 1024 * 1024;
pub const MOST_PUSH: usize = 8 * 1024 * 1024;
pub const MOST_BLOB: usize = 4 * 1024 * 1024 + 1024;
pub const MOST_SAY: usize = 16 * 1024;
pub const PACKED: &str = "application/msgpack";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fault {
    Bad,
    Closed,
    Code,
    Epoch,
    Forbidden,
    Full,
    Large,
    LastAdmin,
    Login,
    Mail,
    Missing,
    Often,
    Server,
    State,
    Taken,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Failed {
    pub error: Fault,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

pub fn pack(item: &impl Serialize) -> Vec<u8> {
    rmp_serde::to_vec_named(item).expect("own types can be written")
}

pub fn unpack<T: DeserializeOwned>(data: &[u8]) -> Option<T> {
    rmp_serde::from_slice(data).ok()
}
