use anyhow::{Context, Result};
use std::net::SocketAddr;
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct Config {
    pub data: PathBuf,
    pub listen: SocketAddr,
    pub trust: Option<String>,
}

fn read(name: &str) -> Option<String> {
    std::env::var(name).ok().map(|value| value.trim().to_owned()).filter(|value| !value.is_empty())
}

impl Config {
    pub fn from_env() -> Result<Self> {
        let listen = read("VIBESYNC_LISTEN").unwrap_or_else(|| "0.0.0.0:7070".into());
        Ok(Self {
            data: read("VIBESYNC_DATA").unwrap_or_else(|| "data".into()).into(),
            listen: listen.parse().context("VIBESYNC_LISTEN is not an address like 0.0.0.0:7070")?,
            trust: read("VIBESYNC_TRUST_HEADER").map(|name| name.to_lowercase()),
        })
    }
}
