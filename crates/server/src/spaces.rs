use crate::db::now;
use crate::fault::{Fail, Result, need};
use crate::members;
use crate::packed::Input;
use crate::people;
use crate::shared::App;
use crate::who::Who;
use axum::Json;
use axum::extract::{Path, State};
use rusqlite::{Connection, OptionalExtension};
use vibesync_keys::{Bytes, Seat, is_id};
use vibesync_talk::Fault;
use vibesync_talk::space::{NewSpace, Relabel, Role, Rotate, Space};

const MOST: u32 = 500;
const RING: usize = 64 * 1024;
const LABEL: usize = 4096;
const VOUCH: usize = 256;

pub fn role_name(role: Role) -> &'static str {
    match role {
        Role::Viewer => "viewer",
        Role::Editor => "editor",
        Role::Owner => "owner",
    }
}

pub fn role(name: &str) -> Role {
    match name {
        "owner" => Role::Owner,
        "editor" => Role::Editor,
        _ => Role::Viewer,
    }
}

pub fn may(db: &Connection, space: &str, user: i64, least: Role) -> Result<()> {
    let sql = "SELECT role FROM members WHERE space = ?1 AND user = ?2 AND accepted";
    let own: Option<String> = db.query_row(sql, (space, user), |row| row.get(0)).optional()?;
    let own = role(&own.ok_or(Fault::Missing)?);
    need(own >= least, Fault::Forbidden)
}

pub fn epoch(db: &Connection, space: &str) -> Result<u32> {
    Ok(db.query_row("SELECT epoch FROM spaces WHERE id = ?1", [space], |row| row.get(0))?)
}

pub fn fits(seat: &Seat) -> bool {
    (100..=RING).contains(&seat.ring.len()) && seat.vouch.len() <= VOUCH
}

pub fn take_seat(db: &Connection, space: &str, user: i64, role: Role, giver: i64, seat: &Seat) -> Result<bool> {
    let sql = "INSERT INTO members (space, user, role, ring, giver, vouch, accepted) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) ON CONFLICT DO NOTHING";
    let row = (space, user, role_name(role), &seat.ring.0, giver, &seat.vouch.0, user == giver);
    Ok(db.execute(sql, row)? == 1)
}

pub async fn list(State(app): State<App>, who: Who) -> Result<Json<Vec<Space>>> {
    let list = app.db.run(move |db| {
        let sql = "SELECT s.id, m.role, s.epoch, m.ring, s.label, s.head, s.size, m.accepted, u.email,
            (SELECT public FROM users WHERE id = m.giver),
            (SELECT COUNT(*) FROM members WHERE space = s.id AND accepted)
            FROM members m JOIN spaces s ON s.id = m.space JOIN users u ON u.id = s.owner WHERE m.user = ?1 ORDER BY s.made, s.id";
        let row = |row: &rusqlite::Row| {
            Ok(Space {
                id: row.get(0)?,
                role: role(&row.get::<_, String>(1)?),
                epoch: row.get(2)?,
                ring: Bytes(row.get(3)?),
                label: Bytes(row.get(4)?),
                head: row.get(5)?,
                size: row.get(6)?,
                accepted: row.get(7)?,
                owner: row.get(8)?,
                by: Bytes(row.get(9)?),
                members: row.get(10)?,
            })
        };
        Ok(db.prepare(sql)?.query_map([who.user], row)?.collect::<rusqlite::Result<_>>()?)
    });
    list.await.map(Json)
}

pub async fn make(State(app): State<App>, who: Who, Input(new): Input<NewSpace>) -> Result<()> {
    need(is_id(&new.id) && fits(&new.seat) && new.label.len() <= LABEL, Fault::Bad)?;
    let done = app.db.run(move |db| {
        let count: u32 = db.query_row("SELECT COUNT(*) FROM spaces WHERE owner = ?1", [who.user], |row| row.get(0))?;
        need(count < MOST, Fault::Full)?;
        need(people::used(db, who.user)? < people::limit(db, who.user)?, Fault::Full)?;
        let row = (&new.id, who.user, &new.label.0, now());
        let made = db.execute("INSERT INTO spaces (id, owner, epoch, label, made) VALUES (?1, ?2, 1, ?3, ?4) ON CONFLICT DO NOTHING", row)?;
        need(made == 1, Fault::Taken)?;
        take_seat(db, &new.id, who.user, Role::Owner, who.user, &new.seat)?;
        Ok(())
    });
    done.await?;
    app.hub.spaces_changed(&[who.user]);
    Ok(())
}

pub async fn relabel(State(app): State<App>, who: Who, Path(space): Path<String>, Input(new): Input<Relabel>) -> Result<()> {
    need(new.label.len() <= LABEL, Fault::Bad)?;
    let users = app.db.run(move |db| {
        may(db, &space, who.user, Role::Owner)?;
        need(epoch(db, &space)? == new.epoch, Fault::Epoch)?;
        db.execute("UPDATE spaces SET label = ?1 WHERE id = ?2", (&new.label.0, &space))?;
        members::ids(db, &space)
    });
    app.hub.spaces_changed(&users.await?);
    Ok(())
}

pub async fn remove(State(app): State<App>, who: Who, Path(space): Path<String>) -> Result<()> {
    let id = space.clone();
    let users = app.db.run(move |db| {
        may(db, &id, who.user, Role::Owner)?;
        let users = members::everyone(db, &id)?;
        db.execute("DELETE FROM spaces WHERE id = ?1", [&id])?;
        Ok(users)
    });
    let users = users.await?;
    crate::blobs::forget(&app, &space).await;
    app.hub.spaces_changed(&users);
    Ok(())
}

pub async fn rotate(State(app): State<App>, who: Who, Path(space): Path<String>, Input(new): Input<Rotate>) -> Result<()> {
    need(new.seats.values().all(fits) && new.label.len() <= LABEL && !new.remove.contains(&who.user), Fault::Bad)?;
    let users = app.db.run(move |db| {
        may(db, &space, who.user, Role::Owner)?;
        need(epoch(db, &space)? == new.was && new.epoch > new.was, Fault::Epoch)?;
        let before = members::everyone(db, &space)?;
        for user in &new.remove {
            db.execute("DELETE FROM members WHERE space = ?1 AND user = ?2", (&space, user))?;
        }
        let mut left = members::everyone(db, &space)?;
        left.sort_unstable();
        need(left.iter().eq(new.seats.keys()), Fault::Epoch)?;
        for (user, seat) in &new.seats {
            let sql = "UPDATE members SET ring = ?1, vouch = ?2, giver = ?3 WHERE space = ?4 AND user = ?5";
            db.execute(sql, (&seat.ring.0, &seat.vouch.0, who.user, &space, user))?;
        }
        db.execute("DELETE FROM links WHERE space = ?1", [&space])?;
        db.execute("UPDATE spaces SET epoch = ?1, label = ?2 WHERE id = ?3", (new.epoch, &new.label.0, &space))?;
        Ok::<_, Fail>(before)
    });
    app.hub.spaces_changed(&users.await?);
    Ok(())
}
