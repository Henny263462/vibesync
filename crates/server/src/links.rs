use crate::changes::room;
use crate::db::now;
use crate::fault::{Fail, Result, need};
use crate::members;
use crate::packed::Input;
use crate::shared::App;
use crate::spaces::{epoch, fits, may, role, role_name, take_seat};
use crate::who::{Who, hash};
use axum::Json;
use axum::extract::{Path, State};
use rusqlite::{Connection, OptionalExtension};
use std::time::Duration;
use vibesync_keys::{Bytes, is_id};
use vibesync_talk::Fault;
use vibesync_talk::space::{Knock, NewLink, Offered, Role, Shared};

const TEN: Duration = Duration::from_secs(600);
const MOST: u32 = 50;

pub async fn list(State(app): State<App>, who: Who, Path(space): Path<String>) -> Result<Json<Vec<Shared>>> {
    let list = app.db.run(move |db| {
        may(db, &space, who.user, Role::Owner)?;
        let mut seek = db.prepare("SELECT id, role, uses, ends FROM links WHERE space = ?1 AND ends > ?2 ORDER BY ends")?;
        let row = |row: &rusqlite::Row| Ok(Shared { id: row.get(0)?, role: role(&row.get::<_, String>(1)?), uses: row.get(2)?, ends: row.get(3)? });
        Ok(seek.query_map((space, now()), row)?.collect::<rusqlite::Result<_>>()?)
    });
    list.await.map(Json)
}

pub async fn make(State(app): State<App>, who: Who, Path(space): Path<String>, Input(new): Input<NewLink>) -> Result<()> {
    let numbers = (1..=100).contains(&new.uses) && (1..=90).contains(&new.days);
    need(is_id(&new.id) && numbers && new.proof.len() == 32 && new.role != Role::Owner && new.pack.len() < 65536, Fault::Bad)?;
    let done = app.db.run(move |db| {
        may(db, &space, who.user, Role::Owner)?;
        need(epoch(db, &space)? == new.epoch, Fault::Epoch)?;
        let count: u32 = db.query_row("SELECT COUNT(*) FROM links WHERE space = ?1", [&space], |row| row.get(0))?;
        need(count < MOST, Fault::Full)?;
        room(db, &space, new.pack.len())?;
        let ends = now() + i64::from(new.days) * 86400;
        let row = (&new.id, &space, hash(&new.proof), role_name(new.role), &new.pack.0, new.uses, ends);
        db.execute("INSERT INTO links VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)", row)?;
        Ok(())
    });
    done.await
}

pub async fn cut(State(app): State<App>, who: Who, Path((space, link)): Path<(String, String)>) -> Result<()> {
    let done = app.db.run(move |db| {
        may(db, &space, who.user, Role::Owner)?;
        db.execute("DELETE FROM links WHERE id = ?1 AND space = ?2", (link, space))?;
        Ok(())
    });
    done.await
}

fn offered(db: &Connection, knock: &Knock) -> Result<Offered> {
    let sql = "SELECT l.space, l.role, s.epoch, l.pack, s.label, u.email FROM links l JOIN spaces s ON s.id = l.space
        JOIN users u ON u.id = s.owner WHERE l.id = ?1 AND l.proof = ?2 AND l.uses > 0 AND l.ends > ?3";
    let row = |row: &rusqlite::Row| {
        Ok(Offered {
            space: row.get(0)?,
            role: role(&row.get::<_, String>(1)?),
            epoch: row.get(2)?,
            pack: Bytes(row.get(3)?),
            label: Bytes(row.get(4)?),
            owner: row.get(5)?,
        })
    };
    db.query_row(sql, (&knock.id, hash(&knock.proof), now()), row).optional()?.ok_or_else(|| Fault::Code.into())
}

pub async fn knock(State(app): State<App>, who: Who, Input(knock): Input<Knock>) -> Result<Json<Offered>> {
    app.gate.pass("knock", &who.user.to_string(), 30, TEN)?;
    let done = app.db.run(move |db| {
        let offer = offered(db, &knock)?;
        let Some(seat) = &knock.seat else { return Ok((offer, Vec::new())) };
        need(fits(seat), Fault::Bad)?;
        let own: Option<bool> =
            db.query_row("SELECT accepted FROM members WHERE space = ?1 AND user = ?2", (&offer.space, who.user), |row| row.get(0)).optional()?;
        if own.is_none() {
            need(members::everyone(db, &offer.space)?.len() < members::MOST, Fault::Full)?;
            room(db, &offer.space, seat.ring.len())?;
            take_seat(db, &offer.space, who.user, offer.role, who.user, seat)?;
        }
        db.execute("UPDATE members SET accepted = 1 WHERE space = ?1 AND user = ?2", (&offer.space, who.user))?;
        if own != Some(true) {
            db.execute("UPDATE links SET uses = uses - 1 WHERE id = ?1", [&knock.id])?;
            db.execute("DELETE FROM links WHERE uses < 1", [])?;
        }
        let users = members::ids(db, &offer.space)?;
        Ok::<_, Fail>((offer, users))
    });
    let (offer, users) = done.await?;
    app.hub.spaces_changed(&users);
    Ok(Json(offer))
}
