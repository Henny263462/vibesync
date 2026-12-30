use crate::error::{Error, Result};
use crate::sync::Sync;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use vibesync_keys::is_id;
use vibesync_talk::change::Blobs;

const PART: usize = 4 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stored {
    pub epoch: u32,
    pub size: u64,
    pub parts: Vec<String>,
}

fn about(at: usize, count: usize) -> String {
    format!("{at}/{count}")
}

fn named(sealed: &[u8]) -> String {
    Sha256::digest(sealed)[..16].iter().map(|byte| format!("{byte:02x}")).collect()
}

impl Sync {
    pub async fn put_file(&self, space: &str, data: Vec<u8>) -> Result<Stored> {
        let (login, space) = (self.login()?, space.to_owned());
        self.run(async move {
            let ring = login.ring(&space)?;
            let count = data.len().div_ceil(PART);
            let mut stored = Stored { epoch: ring.epoch(), size: data.len() as u64, parts: Vec::new() };
            for (at, part) in data.chunks(PART).enumerate() {
                let sealed = ring.seal(&["file", &space, &about(at, count)], part)?.0;
                let name = named(&sealed);
                login.api.put(&format!("/spaces/{space}/blobs/{name}"), sealed).await?;
                stored.parts.push(name);
            }
            Ok(stored)
        })
        .await
    }

    pub async fn get_file(&self, space: &str, stored: &Stored) -> Result<Vec<u8>> {
        let (login, space, stored) = (self.login()?, space.to_owned(), stored.clone());
        self.run(async move {
            let ring = login.ring(&space)?;
            let mut out = Vec::new();
            for (at, part) in stored.parts.iter().enumerate() {
                if !is_id(part) {
                    return Err(Error::Name);
                }
                let sealed = login.api.bytes(&format!("/spaces/{space}/blobs/{part}")).await?;
                if named(&sealed) != *part {
                    return Err(vibesync_keys::Error::Damaged.into());
                }
                out.extend(ring.open(stored.epoch, &["file", &space, &about(at, stored.parts.len())], &sealed)?);
            }
            if out.len() as u64 == stored.size { Ok(out) } else { Err(vibesync_keys::Error::Damaged.into()) }
        })
        .await
    }

    pub async fn missing_files(&self, space: &str, parts: Vec<String>) -> Result<Vec<String>> {
        let (login, path) = (self.login()?, format!("/spaces/{space}/missing"));
        self.run(async move { Ok(login.api.store::<Blobs>(&path, &Blobs { blobs: parts }).await?.blobs) }).await
    }

    pub async fn sweep_files(&self, space: &str, kept: Vec<String>) -> Result<()> {
        let (login, path) = (self.login()?, format!("/spaces/{space}/sweep"));
        self.run(async move { login.api.order(&path, &Blobs { blobs: kept }).await }).await
    }
}
