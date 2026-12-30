use crate::config::Config;
use crate::db::Db;
use crate::gate::Gate;
use crate::hub::Hub;
use crate::load::Load;
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vibesync_keys::Key;

pub struct Inner {
    pub config: Config,
    pub db: Db,
    pub gate: Gate,
    pub hub: Hub,
    pub load: Load,
    pub key: Key,
    pub web: reqwest::Client,
}

#[derive(Clone)]
pub struct App(Arc<Inner>);

impl std::ops::Deref for App {
    type Target = Inner;

    fn deref(&self) -> &Inner {
        &self.0
    }
}

fn key(path: &Path) -> Result<Key> {
    if let Ok(data) = std::fs::read(path) {
        return Key::from_slice(&data).context("server.key is damaged");
    }
    let key = Key::fresh()?;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    std::io::Write::write_all(&mut options.open(path)?, key.bytes())?;
    Ok(key)
}

impl App {
    pub fn open(config: Config) -> Result<Self> {
        for folder in ["blobs", "backups"] {
            std::fs::create_dir_all(config.data.join(folder)).context("the data folder cannot be written")?;
        }
        let web = reqwest::Client::builder().timeout(std::time::Duration::from_secs(20)).build()?;
        let db = Db::open(&config.data.join("vibesync.db"))?;
        let key = key(&config.data.join("server.key"))?;
        Ok(Self(Arc::new(Inner { db, key, web, gate: Gate::default(), hub: Hub::default(), load: Load::default(), config })))
    }

    pub fn blobs(&self, space: &str) -> PathBuf {
        self.config.data.join("blobs").join(space)
    }

    pub fn backups(&self) -> PathBuf {
        self.config.data.join("backups")
    }
}
