use crate::fault::{Fail, Result, need};
use crate::members;
use crate::packed::Packed;
use crate::people;
use crate::shared::App;
use crate::spaces::{epoch, may};
use crate::who::Who;
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use rusqlite::Connection;
use serde::Deserialize;
use std::collections::BTreeSet;
use vibesync_keys::{Bytes, is_id};
use vibesync_talk::change::{Change, Fold, Pulled, Push, Pushed, Weight};
use vibesync_talk::live::Down;
use vibesync_talk::space::Role;
use vibesync_talk::{Fault, MOST_CHANGE};

const PAGE: usize = 4 * 1024 * 1024;
const FOLD_SPARE: usize = 16;
const ROW: usize = 256;

#[derive(Deserialize)]
pub struct Since {
    since: u64,
}

pub fn room(db: &Connection, space: &str, more: usize) -> Result<()> {
    let owner: i64 = db.query_row("SELECT owner FROM spaces WHERE id = ?1", [space], |row| row.get(0))?;
    need(people::used(db, owner)?.saturating_add(more as u64) <= people::limit(db, owner)?, Fault::Full)
}

fn append(db: &Connection, space: &str, doc: &str, epoch: u32, data: Bytes) -> Result<Change> {
    let sql = "UPDATE spaces SET head = head + 1, size = size + ?1 WHERE id = ?2 RETURNING head";
    let seq: u64 = db.query_row(sql, (data.len() + ROW, space), |row| row.get(0))?;
    db.execute("INSERT INTO changes VALUES (?1, ?2, ?3, ?4, ?5)", (space, seq, doc, epoch, &data.0))?;
    Ok(Change { seq, doc: doc.into(), epoch, data })
}

fn head(db: &Connection, space: &str) -> Result<u64> {
    Ok(db.query_row("SELECT head FROM spaces WHERE id = ?1", [space], |row| row.get(0))?)
}

fn weight(db: &Connection, space: &str, doc: &str) -> Result<Weight> {
    let sql = "SELECT COUNT(*), COALESCE(SUM(LENGTH(data)), 0) FROM changes WHERE space = ?1 AND doc = ?2";
    Ok(db.query_row(sql, (space, doc), |row| Ok(Weight { doc: doc.into(), count: row.get(0)?, bytes: row.get(1)? }))?)
}

fn peer(headers: &HeaderMap) -> Option<u64> {
    headers.get("x-vibesync-peer")?.to_str().ok()?.parse().ok()
}

pub async fn pull(State(app): State<App>, who: Who, Path(space): Path<String>, Query(from): Query<Since>) -> Result<Packed<Pulled>> {
    let pulled = app.db.run(move |db| {
        may(db, &space, who.user, Role::Viewer)?;
        let mut seek = db.prepare_cached("SELECT seq, doc, epoch, data FROM changes WHERE space = ?1 AND seq > ?2 ORDER BY seq")?;
        let mut rows = seek.query((&space, from.since))?;
        let (mut changes, mut size, mut more) = (Vec::new(), 0, false);
        while let Some(row) = rows.next()? {
            if size > PAGE {
                more = true;
                break;
            }
            let change = Change { seq: row.get(0)?, doc: row.get(1)?, epoch: row.get(2)?, data: Bytes(row.get(3)?) };
            size += change.data.len() + ROW;
            changes.push(change);
        }
        let head = match changes.last() {
            Some(last) if more => last.seq,
            _ => head(db, &space)?,
        };
        Ok::<_, Fail>(Pulled { changes, head, more })
    });
    pulled.await.map(Packed)
}

pub async fn push(
    State(app): State<App>,
    who: Who,
    Path(space): Path<String>,
    headers: HeaderMap,
    Packed(push): Packed<Push>,
) -> Result<Packed<Pushed>> {
    need(
        !push.drafts.is_empty() && push.drafts.len() <= 1000 && push.drafts.iter().all(|draft| is_id(&draft.doc) && !draft.data.is_empty()),
        Fault::Bad,
    )?;
    need(push.drafts.iter().all(|draft| draft.data.len() <= MOST_CHANGE), Fault::Large)?;
    let id = space.clone();
    let done = app.db.run(move |db| {
        may(db, &id, who.user, Role::Editor)?;
        let epoch = epoch(db, &id)?;
        need(push.drafts.iter().all(|draft| draft.epoch == epoch), Fault::Epoch)?;
        room(db, &id, push.drafts.iter().map(|draft| draft.data.len() + ROW).sum())?;
        let prev = head(db, &id)?;
        let docs: BTreeSet<String> = push.drafts.iter().map(|draft| draft.doc.clone()).collect();
        let changes: Vec<Change> =
            push.drafts.into_iter().map(|draft| append(db, &id, &draft.doc, draft.epoch, draft.data)).collect::<Result<_>>()?;
        let weights = docs.iter().map(|doc| weight(db, &id, doc)).collect::<Result<_>>()?;
        let pushed = Pushed { prev, head: prev + changes.len() as u64, weights };
        Ok((pushed, changes, members::ids(db, &id)?))
    });
    let (pushed, changes, users) = done.await?;
    app.hub.send(&users, peer(&headers), &Down::Changes { space, prev: pushed.prev, changes });
    Ok(Packed(pushed))
}

pub async fn fold(
    State(app): State<App>,
    who: Who,
    Path(space): Path<String>,
    headers: HeaderMap,
    Packed(fold): Packed<Fold>,
) -> Result<Packed<Pushed>> {
    need(is_id(&fold.doc) && !fold.data.is_empty(), Fault::Bad)?;
    need(fold.data.len() <= FOLD_SPARE * MOST_CHANGE, Fault::Large)?;
    let id = space.clone();
    let done = app.db.run(move |db| {
        may(db, &id, who.user, Role::Editor)?;
        need(epoch(db, &id)? == fold.epoch, Fault::Epoch)?;
        let prev = head(db, &id)?;
        need(fold.upto <= prev, Fault::Bad)?;
        let sql = "SELECT COALESCE(SUM(LENGTH(data) + 256), 0) FROM changes WHERE space = ?1 AND doc = ?2 AND seq <= ?3";
        let old: u64 = db.query_row(sql, (&id, &fold.doc, fold.upto), |row| row.get(0))?;
        db.execute("DELETE FROM changes WHERE space = ?1 AND doc = ?2 AND seq <= ?3", (&id, &fold.doc, fold.upto))?;
        db.execute("UPDATE spaces SET size = MAX(size - ?1, 0) WHERE id = ?2", (old, &id))?;
        if (fold.data.len() + ROW) as u64 > old {
            room(db, &id, fold.data.len() + ROW)?;
        }
        let change = append(db, &id, &fold.doc, fold.epoch, fold.data)?;
        let pushed = Pushed { prev, head: change.seq, weights: Vec::new() };
        Ok((pushed, change, members::ids(db, &id)?))
    });
    let (pushed, change, users) = done.await?;
    app.hub.send(&users, peer(&headers), &Down::Changes { space, prev: pushed.prev, changes: vec![change] });
    Ok(Packed(pushed))
}
