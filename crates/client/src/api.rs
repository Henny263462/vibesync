use crate::error::{Error, Result};
use reqwest::header::CONTENT_TYPE;
use reqwest::{Client, Method, RequestBuilder, Response, Url};
use serde::{Serialize, de::DeserializeOwned};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use vibesync_talk::{Failed, Fault, PACKED, pack, unpack};

pub struct Api {
    pub base: String,
    pub token: Option<String>,
    pub peer: AtomicU64,
    web: Client,
}

pub fn address(text: &str) -> Result<String> {
    let text = text.trim().trim_end_matches('/');
    let full = if text.contains("://") { text.to_owned() } else { format!("https://{text}") };
    let url = Url::parse(&full).map_err(|_| Error::Foreign)?;
    let fine = matches!(url.scheme(), "http" | "https") && url.has_host() && url.query().is_none() && url.fragment().is_none();
    if fine { Ok(url.as_str().trim_end_matches('/').to_owned()) } else { Err(Error::Foreign) }
}

async fn checked(answer: Response) -> Result<Response> {
    if answer.status().is_success() {
        return Ok(answer);
    }
    let status = answer.status();
    let data = answer.bytes().await.unwrap_or_default();
    match serde_json::from_slice::<Failed>(&data) {
        Ok(failed) => Err(Error::Refused(failed.error, failed.text)),
        Err(_) if status == reqwest::StatusCode::PAYLOAD_TOO_LARGE => Err(Error::Refused(Fault::Large, None)),
        Err(_) => Err(Error::Offline(format!("status {status}"))),
    }
}

impl Api {
    pub fn new(server: &str, token: Option<String>) -> Result<Self> {
        let web = Client::builder().connect_timeout(Duration::from_secs(10)).read_timeout(Duration::from_secs(60)).build()?;
        Ok(Self { base: address(server)?, token, web, peer: AtomicU64::new(0) })
    }

    fn request(&self, method: Method, path: &str) -> RequestBuilder {
        let request = self.web.request(method, format!("{}/api{path}", self.base));
        let peer = self.peer.load(Ordering::Relaxed);
        let request = if peer > 0 { request.header("x-vibesync-peer", peer) } else { request };
        if let Some(token) = &self.token { request.bearer_auth(token) } else { request }
    }

    pub async fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        let answer = checked(self.request(Method::GET, path).send().await?).await?;
        serde_json::from_slice(&answer.bytes().await?).map_err(|_| Error::Foreign)
    }

    pub async fn tell(&self, path: &str, body: &impl Serialize) -> Result<()> {
        checked(self.request(Method::POST, path).json(body).send().await?).await.map(drop)
    }

    pub async fn ask<T: DeserializeOwned>(&self, path: &str, body: &impl Serialize) -> Result<T> {
        let answer = checked(self.request(Method::POST, path).json(body).send().await?).await?;
        serde_json::from_slice(&answer.bytes().await?).map_err(|_| Error::Foreign)
    }

    pub async fn delete(&self, path: &str) -> Result<()> {
        checked(self.request(Method::DELETE, path).send().await?).await.map(drop)
    }

    pub async fn load<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        let answer = checked(self.request(Method::GET, path).send().await?).await?;
        unpack(&answer.bytes().await?).ok_or(Error::Foreign)
    }

    pub async fn store<T: DeserializeOwned>(&self, path: &str, body: &impl Serialize) -> Result<T> {
        let request = self.request(Method::POST, path).header(CONTENT_TYPE, PACKED).body(pack(body));
        unpack(&checked(request.send().await?).await?.bytes().await?).ok_or(Error::Foreign)
    }

    pub async fn order(&self, path: &str, body: &impl Serialize) -> Result<()> {
        let request = self.request(Method::POST, path).header(CONTENT_TYPE, PACKED).body(pack(body));
        checked(request.send().await?).await.map(drop)
    }

    pub async fn put(&self, path: &str, data: Vec<u8>) -> Result<()> {
        checked(self.request(Method::PUT, path).body(data).send().await?).await.map(drop)
    }

    pub async fn bytes(&self, path: &str) -> Result<Vec<u8>> {
        Ok(checked(self.request(Method::GET, path).send().await?).await?.bytes().await?.to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_addresses_as_people_type_them() {
        assert_eq!(address(" sync.example.com/ ").unwrap(), "https://sync.example.com");
        assert_eq!(address("http://localhost:7070").unwrap(), "http://localhost:7070");
        assert!(address("ftp://x.de").is_err() && address("").is_err() && address("https://x.de/?a=b").is_err());
    }
}
