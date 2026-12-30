use crate::changes::room;
use crate::db::now;
use crate::fault::{Fail, Result, need};
use crate::packed::Packed;
use crate::shared::App;
use crate::spaces::may;
use crate::who::Who;
use axum::body::{Body, Bytes};
use axum::extract::{Path, State};
use axum::http::header::CONTENT_TYPE;
use axum::response::{IntoResponse, Response};
use rusqlite::{Connection, OptionalExtension};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use vibesync_keys::{fresh_id, is_id};
use vibesync_talk::change::Blobs;
use vibesync_talk::space::Role;
use vibesync_talk::{Fault, MOST_BLOB};

const YOUNG: i64 = 7 * 86400;
const KEPT: i64 = 8 * 86400;
const STUCK: i64 = 3600;

pub fn name(data: &[u8]) -> String {
    Sha256::digest(data)[..16].iter().map(|byte| format!("{byte:02x}")).collect()
}

fn release(db: &Connection, space: &str, blob: &str) -> Result<()> {
    let sql = "DELETE FROM blobs WHERE space = ?1 AND id = ?2 AND NOT ready RETURNING size";
    let size: Option<u64> = db.query_row(sql, (space, blob), |row| row.get(0)).optional()?;
    db.execute("UPDATE spaces SET size = MAX(size - ?1, 0) WHERE id = ?2", (size.unwrap_or(0), space))?;
    Ok(())
}

fn reserve(db: &Connection, space: &str, blob: &str, size: usize) -> Result<bool> {
    let sql = "SELECT ready AND gone IS NULL, gone IS NULL FROM blobs WHERE space = ?1 AND id = ?2";
    let old: Option<(bool, bool)> = db.query_row(sql, (space, blob), |row| Ok((row.get(0)?, row.get(1)?))).optional()?;
    if let Some((true, _)) = old {
        db.execute("UPDATE blobs SET made = ?1 WHERE space = ?2 AND id = ?3", (now(), space, blob))?;
        return Ok(false);
    }
    if !matches!(old, Some((_, true))) {
        room(db, space, size)?;
        db.execute("INSERT OR REPLACE INTO blobs (space, id, size, made) VALUES (?1, ?2, ?3, ?4)", (space, blob, size, now()))?;
        db.execute("UPDATE spaces SET size = size + ?1 WHERE id = ?2", (size, space))?;
    }
    Ok(true)
}

async fn store(app: App, space: String, blob: String, data: Bytes) -> Result<()> {
    let folder = app.blobs(&space);
    let part = folder.join(format!("{}.part", fresh_id()?));
    let written = async {
        tokio::fs::create_dir_all(&folder).await?;
        let mut file = tokio::fs::File::create(&part).await?;
        tokio::io::AsyncWriteExt::write_all(&mut file, &data).await?;
        file.sync_all().await?;
        drop(file);
        tokio::fs::rename(&part, folder.join(&blob)).await
    };
    let done = written.await;
    if done.is_err() {
        let _ = tokio::fs::remove_file(&part).await;
    }
    let (path, is_written) = (folder.join(&blob), done.is_ok());
    let kept = app.db.run(move |db| {
        let sql = "UPDATE blobs SET ready = 1 WHERE space = ?1 AND id = ?2";
        if is_written && db.execute(sql, (&space, &blob))? == 1 {
            return Ok(true);
        }
        release(db, &space, &blob)?;
        let _ = std::fs::remove_file(path);
        Ok(false)
    });
    let is_kept = kept.await?;
    done?;
    need(is_kept, Fault::Missing)
}

pub async fn put(State(app): State<App>, who: Who, Path((space, blob)): Path<(String, String)>, data: Bytes) -> Result<()> {
    need(data.len() <= MOST_BLOB, Fault::Large)?;
    need(is_id(&space) && name(&data) == blob, Fault::Bad)?;
    let (id, own, size) = (space.clone(), blob.clone(), data.len());
    let is_new = app.db.run(move |db| {
        may(db, &id, who.user, Role::Editor)?;
        reserve(db, &id, &own, size)
    });
    if !is_new.await? {
        return Ok(());
    }
    tokio::spawn(store(app, space, blob, data)).await.map_err(|error| Fail::inside(&error))?
}

pub async fn get(State(app): State<App>, who: Who, Path((space, blob)): Path<(String, String)>) -> Result<Response> {
    need(is_id(&space) && is_id(&blob), Fault::Bad)?;
    let path = app.blobs(&space).join(&blob);
    let known = app.db.run(move |db| {
        may(db, &space, who.user, Role::Viewer)?;
        Ok(db.query_row("SELECT 1 FROM blobs WHERE space = ?1 AND id = ?2 AND ready", (space, blob), |_| Ok(())).optional()?)
    });
    known.await?.ok_or(Fault::Missing)?;
    let data = tokio::fs::read(path).await?;
    Ok(([(CONTENT_TYPE, "application/octet-stream")], Body::from(data)).into_response())
}

pub async fn missing(State(app): State<App>, who: Who, Path(space): Path<String>, Packed(asked): Packed<Blobs>) -> Result<Packed<Blobs>> {
    let list = app.db.run(move |db| {
        may(db, &space, who.user, Role::Viewer)?;
        let mut seek = db.prepare("SELECT id FROM blobs WHERE space = ?1 AND ready AND gone IS NULL")?;
        let there: HashSet<String> = seek.query_map([space], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?;
        Ok(Blobs { blobs: asked.blobs.into_iter().filter(|blob| !there.contains(blob)).collect() })
    });
    list.await.map(Packed)
}

pub async fn sweep(State(app): State<App>, who: Who, Path(space): Path<String>, Packed(kept): Packed<Blobs>) -> Result<()> {
    let done = app.db.run(move |db| {
        may(db, &space, who.user, Role::Owner)?;
        let kept: HashSet<String> = kept.blobs.into_iter().collect();
        let mut seek = db.prepare("SELECT id, size FROM blobs WHERE space = ?1 AND ready AND gone IS NULL AND made < ?2")?;
        let old: Vec<(String, i64)> =
            seek.query_map((&space, now() - YOUNG), |row| Ok((row.get(0)?, row.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        for (blob, size) in old.into_iter().filter(|(blob, _)| !kept.contains(blob)) {
            db.execute("UPDATE blobs SET gone = ?1, size = 0 WHERE space = ?2 AND id = ?3", (now(), &space, blob))?;
            db.execute("UPDATE spaces SET size = MAX(size - ?1, 0) WHERE id = ?2", (size, &space))?;
        }
        Ok(())
    });
    done.await
}

pub async fn purge(app: &App) -> Result<()> {
    let own = app.clone();
    let done = app.db.run(move |db| {
        let old = |sql: &str, before: i64| -> Result<Vec<(String, String)>> {
            Ok(db.prepare(sql)?.query_map([before], |row| Ok((row.get(0)?, row.get(1)?)))?.collect::<rusqlite::Result<_>>()?)
        };
        for (space, blob) in old("SELECT space, id FROM blobs WHERE NOT ready AND made < ?1", now() - STUCK)? {
            release(db, &space, &blob)?;
        }
        for (space, blob) in old("DELETE FROM blobs WHERE gone < ?1 RETURNING space, id", now() - KEPT)? {
            let _ = std::fs::remove_file(own.blobs(&space).join(blob));
        }
        Ok(())
    });
    done.await
}

pub fn tidy(app: &App) {
    let folders = std::fs::read_dir(app.config.data.join("blobs")).into_iter().flatten().flatten();
    let files = folders.filter_map(|folder| std::fs::read_dir(folder.path()).ok()).flatten().flatten();
    for file in files.filter(|file| file.path().extension().is_some_and(|ending| ending == "part")) {
        let _ = std::fs::remove_file(file.path());
    }
}

pub async fn forget(app: &App, space: &str) {
    if is_id(space) {
        let _ = tokio::fs::remove_dir_all(app.blobs(space)).await;
    }
}
