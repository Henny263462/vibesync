use crate::fault::{Fail, Result};
use rusqlite::{Connection, OptionalExtension};
use serde::{Serialize, de::DeserializeOwned};
use vibesync_keys::{Bytes, Key, open, seal};
use vibesync_talk::admin::{Post, Rules};

const SECRET: &[&str] = &["setting", "post"];

pub fn load<T: DeserializeOwned>(db: &Connection, name: &str) -> Result<Option<T>> {
    let text: Option<String> = db.query_row("SELECT value FROM settings WHERE name = ?1", [name], |row| row.get(0)).optional()?;
    Ok(text.and_then(|text| serde_json::from_str(&text).ok()))
}

pub fn save(db: &Connection, name: &str, value: &impl Serialize) -> Result<()> {
    let text = serde_json::to_string(value).map_err(|error| Fail::inside(&error))?;
    db.execute("INSERT INTO settings VALUES (?1, ?2) ON CONFLICT DO UPDATE SET value = excluded.value", (name, text))?;
    Ok(())
}

pub fn rules(db: &Connection) -> Result<Rules> {
    Ok(load(db, "rules")?.unwrap_or_default())
}

pub fn post(db: &Connection) -> Result<Post> {
    Ok(load(db, "post")?.unwrap_or_default())
}

pub fn save_post(db: &Connection, key: &Key, mut post: Post) -> Result<()> {
    let old = self::post(db)?;
    let same = (old.way, &old.host, old.port, &old.user) == (post.way, &post.host, post.port, &post.user);
    let kept: Option<Bytes> = load(db, "post_secret")?;
    let next = match post.secret.take().filter(|secret| !secret.is_empty()) {
        Some(secret) => Some(Bytes(seal(key, SECRET, secret.as_bytes())?)),
        None => kept.filter(|_| same),
    };
    post.has_secret = next.is_some();
    save(db, "post_secret", &next)?;
    save(db, "post", &post)
}

pub fn post_secret(db: &Connection, key: &Key) -> Result<String> {
    let Some(kept) = load::<Option<Bytes>>(db, "post_secret")?.flatten() else { return Ok(String::new()) };
    Ok(open(key, SECRET, &kept).ok().and_then(|data| String::from_utf8(data).ok()).unwrap_or_default())
}
