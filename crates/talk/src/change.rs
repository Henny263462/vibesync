use crate::Bytes;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    pub seq: u64,
    pub doc: String,
    pub epoch: u32,
    pub data: Bytes,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Draft {
    pub doc: String,
    pub epoch: u32,
    pub data: Bytes,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Push {
    pub drafts: Vec<Draft>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Weight {
    pub doc: String,
    pub count: u64,
    pub bytes: u64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Pushed {
    pub prev: u64,
    pub head: u64,
    pub weights: Vec<Weight>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Fold {
    pub doc: String,
    pub upto: u64,
    pub epoch: u32,
    pub data: Bytes,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Pulled {
    pub changes: Vec<Change>,
    pub head: u64,
    pub more: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Blobs {
    pub blobs: Vec<String>,
}
