use crate::db::now;
use crate::fault::{Fail, Result, need};
use crate::shared::App;
use axum::extract::{ConnectInfo, FromRequestParts};
use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;
use rusqlite::{Connection, OptionalExtension};
use sha2::{Digest, Sha256};
use std::net::{IpAddr, SocketAddr};
use vibesync_talk::Fault;

const SEEN: i64 = 300;
const UNUSED: i64 = 180 * 86400;
const BROWSER: i64 = 43200;

pub fn hash(data: &[u8]) -> Vec<u8> {
    Sha256::digest(data).to_vec()
}

#[derive(Clone, Copy, Debug)]
pub struct Who {
    pub user: i64,
    pub device: i64,
    pub admin: bool,
}

pub struct Admin(#[allow(dead_code)] pub Who);

pub struct Place(pub String);

fn known(db: &Connection, token: &str) -> Result<Who> {
    let sql = "SELECT u.id, d.id, u.admin, d.seen, d.app FROM devices d JOIN users u ON u.id = d.user WHERE d.token = ?1 AND u.state = 'active'";
    let row = |row: &rusqlite::Row| Ok((Who { user: row.get(0)?, device: row.get(1)?, admin: row.get(2)? }, row.get(3)?, row.get(4)?));
    let found: Option<(Who, i64, String)> = db.query_row(sql, [hash(token.as_bytes())], row).optional()?;
    let (who, seen, app) = found.ok_or(Fault::Login)?;
    let (now, most) = (now(), if app == "web" { BROWSER } else { UNUSED });
    need(now - seen < most, Fault::Login)?;
    if now - seen > SEEN {
        db.execute("UPDATE devices SET seen = ?1 WHERE id = ?2", (now, who.device))?;
        db.execute("UPDATE users SET seen = ?1 WHERE id = ?2", (now, who.user))?;
    }
    Ok(who)
}

impl FromRequestParts<App> for Who {
    type Rejection = Fail;

    async fn from_request_parts(parts: &mut Parts, app: &App) -> Result<Self> {
        let token = parts.headers.get(AUTHORIZATION).and_then(|value| value.to_str().ok()).and_then(|value| value.strip_prefix("Bearer "));
        let token = token.ok_or(Fault::Login)?.to_owned();
        app.db.run(move |db| known(db, &token)).await
    }
}

impl FromRequestParts<App> for Admin {
    type Rejection = Fail;

    async fn from_request_parts(parts: &mut Parts, app: &App) -> Result<Self> {
        let who = Who::from_request_parts(parts, app).await?;
        need(who.admin, Fault::Forbidden)?;
        Ok(Self(who))
    }
}

fn network(ip: IpAddr) -> String {
    match ip.to_canonical() {
        IpAddr::V4(ip) => ip.to_string(),
        IpAddr::V6(ip) => ip.segments()[..4].iter().map(|part| format!("{part:x}")).collect::<Vec<_>>().join(":"),
    }
}

impl FromRequestParts<App> for Place {
    type Rejection = Fail;

    async fn from_request_parts(parts: &mut Parts, app: &App) -> Result<Self> {
        let named = app.config.trust.as_ref().and_then(|name| parts.headers.get_all(name).iter().next_back()).and_then(|value| value.to_str().ok());
        let named = named.and_then(|value| value.rsplit(',').next()).and_then(|value| value.trim().parse::<IpAddr>().ok());
        let direct = parts.extensions.get::<ConnectInfo<SocketAddr>>().map(|info| info.0.ip());
        Ok(Self(named.or(direct).map(network).unwrap_or_default()))
    }
}
