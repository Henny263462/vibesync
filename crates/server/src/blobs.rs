use crate::changes::room;
use crate::db::now;
use crate::fault::{Result, need};
use crate::packed::Packed;
use crate::shared::App;
use crate::spaces::may;
use crate::who::Who;
use axum::body::{Body, Bytes};
use axum::extract::{Path, State};
use axum::http::header::CONTENT_TYPE;
use axum::response::{IntoResponse, Response};
use rusqlite::OptionalExtension;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use vibesync_keys::{fresh_id, is_id};
use vibesync_talk::change::Blobs;
use vibesync_talk::space::Role;
use vibesync_talk::{Fault, MOST_BLOB};

const YOUNG: i64 = 7 * 86400;
const KEPT: i64 = 8 * 86400;

pub fn name(data: &[u8]) -> String {
    Sha256::digest(data)[..16].iter().map(|byte| format!("{byte:02x}")).collect()
}

pub async fn put(State(app): State<App>, who: Who, Path((space, blob)): Path<(String, String)>, data: Bytes) -> Result<()> {
    need(data.len() <= MOST_BLOB, Fault::Large)?;
    need(is_id(&space) && name(&data) == blob, Fault::Bad)?;
    let (id, own, size) = (space.clone(), blob.clone(), data.len());
    let there = app.db.run(move |db| {
        may(db, &id, who.user, Role::Editor)?;
        let gone: Option<bool> =
            db.query_row("SELECT gone IS NOT NULL FROM blobs WHERE space = ?1 AND id = ?2", (&id, &own), |row| row.get(0)).optional()?;
        if gone != Some(false) {
            room(db, &id, size)?;
        }
        db.execute("UPDATE blobs SET gone = NULL, size = ?3, made = ?4 WHERE space = ?1 AND id = ?2", (&id, &own, size, now()))?;
        if gone == Some(true) {
            db.execute("UPDATE spaces SET size = size + ?1 WHERE id = ?2", (size, &id))?;
        }
        Ok(gone.is_some())
    });
    if there.await? {
        return Ok(());
    }
    let folder = app.blobs(&space);
    tokio::fs::create_dir_all(&folder).await?;
    let part = folder.join(format!("{}.part", fresh_id()?));
    let mut file = tokio::fs::File::create(&part).await?;
    tokio::io::AsyncWriteExt::write_all(&mut file, &data).await?;
    file.sync_all().await?;
    drop(file);
    tokio::fs::rename(&part, folder.join(&blob)).await?;
    let done = app.db.run(move |db| {
        room(db, &space, size)?;
        let made = db.execute("INSERT INTO blobs VALUES (?1, ?2, ?3, ?4, NULL) ON CONFLICT DO NOTHING", (&space, blob, size, now()))?;
        db.execute("UPDATE spaces SET size = size + ?1 WHERE id = ?2", (size * made, &space))?;
        Ok(())
    });
    done.await
}

pub async fn get(State(app): State<App>, who: Who, Path((space, blob)): Path<(String, String)>) -> Result<Response> {
    need(is_id(&space) && is_id(&blob), Fault::Bad)?;
    let path = app.blobs(&space).join(&blob);
    let known = app.db.run(move |db| {
        may(db, &space, who.user, Role::Viewer)?;
        Ok(db.query_row("SELECT 1 FROM blobs WHERE space = ?1 AND id = ?2", (space, blob), |_| Ok(())).optional()?)
    });
    known.await?.ok_or(Fault::Missing)?;
    let data = tokio::fs::read(path).await?;
    Ok(([(CONTENT_TYPE, "application/octet-stream")], Body::from(data)).into_response())
}

pub async fn missing(State(app): State<App>, who: Who, Path(space): Path<String>, Packed(asked): Packed<Blobs>) -> Result<Packed<Blobs>> {
    let list = app.db.run(move |db| {
        may(db, &space, who.user, Role::Viewer)?;
        let mut seek = db.prepare("SELECT id FROM blobs WHERE space = ?1 AND gone IS NULL")?;
        let there: HashSet<String> = seek.query_map([space], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?;
        Ok(Blobs { blobs: asked.blobs.into_iter().filter(|blob| !there.contains(blob)).collect() })
    });
    list.await.map(Packed)
}

pub async fn sweep(State(app): State<App>, who: Who, Path(space): Path<String>, Packed(kept): Packed<Blobs>) -> Result<()> {
    let done = app.db.run(move |db| {
        may(db, &space, who.user, Role::Owner)?;
        let kept: HashSet<String> = kept.blobs.into_iter().collect();
        let mut seek = db.prepare("SELECT id, size FROM blobs WHERE space = ?1 AND gone IS NULL AND made < ?2")?;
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
    let old = app.db.run(|db| {
        let mut seek = db.prepare("DELETE FROM blobs WHERE gone < ?1 RETURNING space, id")?;
        let row = |row: &rusqlite::Row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?));
        Ok(seek.query_map([now() - KEPT], row)?.collect::<rusqlite::Result<Vec<_>>>()?)
    });
    for (space, blob) in old.await? {
        let _ = tokio::fs::remove_file(app.blobs(&space).join(blob)).await;
    }
    Ok(())
}

pub async fn forget(app: &App, space: &str) {
    if is_id(space) {
        let _ = tokio::fs::remove_dir_all(app.blobs(space)).await;
    }
}
