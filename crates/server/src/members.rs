use crate::fault::{Result, need};
use crate::letters::Letter;
use crate::packed::Input;
use crate::people;
use crate::shared::App;
use crate::spaces::{epoch, fits, may, role, role_name};
use crate::who::Who;
use axum::Json;
use axum::extract::{Path, State};
use rusqlite::Connection;
use std::time::Duration;
use vibesync_keys::Bytes;
use vibesync_talk::Fault;
use vibesync_talk::account::{Email, State as Stage};
use vibesync_talk::space::{Add, Found, Member, Role, SetRole};

const HOUR: Duration = Duration::from_secs(3600);
const MOST: usize = 100;

fn users(db: &Connection, sql: &str, space: &str) -> Result<Vec<i64>> {
    Ok(db.prepare_cached(sql)?.query_map([space], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?)
}

pub fn ids(db: &Connection, space: &str) -> Result<Vec<i64>> {
    users(db, "SELECT user FROM members WHERE space = ?1 AND accepted", space)
}

pub fn everyone(db: &Connection, space: &str) -> Result<Vec<i64>> {
    users(db, "SELECT user FROM members WHERE space = ?1", space)
}

pub async fn list(State(app): State<App>, who: Who, Path(space): Path<String>) -> Result<Json<Vec<Member>>> {
    let list = app.db.run(move |db| {
        may(db, &space, who.user, Role::Viewer)?;
        let sql = "SELECT u.id, u.email, u.name, u.public, m.role, m.accepted FROM members m JOIN users u ON u.id = m.user
            WHERE m.space = ?1 ORDER BY m.role != 'owner', u.name";
        let row = |row: &rusqlite::Row| {
            Ok(Member {
                id: row.get(0)?,
                email: row.get(1)?,
                name: row.get(2)?,
                public: Bytes(row.get(3)?),
                role: role(&row.get::<_, String>(4)?),
                accepted: row.get(5)?,
            })
        };
        Ok(db.prepare(sql)?.query_map([space], row)?.collect::<rusqlite::Result<_>>()?)
    });
    list.await.map(Json)
}

pub async fn find(State(app): State<App>, who: Who, Input(input): Input<Email>) -> Result<Json<Found>> {
    app.gate.pass("find", &who.user.to_string(), 30, HOUR)?;
    let email = people::email(&input.email)?;
    let found = app.db.run(move |db| {
        let person = people::by_email(db, &email)?.filter(|person| person.state == Stage::Active).ok_or(Fault::Missing)?;
        Ok(Found { id: person.id, name: person.name, public: person.public })
    });
    found.await.map(Json)
}

pub async fn add(State(app): State<App>, who: Who, Path(space): Path<String>, Input(new): Input<Add>) -> Result<()> {
    need(new.role != Role::Owner && fits(&new.ring), Fault::Bad)?;
    app.gate.pass("add", &who.user.to_string(), 60, HOUR)?;
    let user = new.user;
    let letter = app.db.run(move |db| {
        may(db, &space, who.user, Role::Owner)?;
        need(epoch(db, &space)? == new.epoch, Fault::Epoch)?;
        need(everyone(db, &space)?.len() < MOST, Fault::Full)?;
        let person = people::by_id(db, new.user)?;
        need(person.state == Stage::Active, Fault::Missing)?;
        let row = (&space, new.user, role_name(new.role), &new.ring.0);
        let made = db.execute("INSERT INTO members VALUES (?1, ?2, ?3, ?4, 0) ON CONFLICT DO NOTHING", row)?;
        need(made == 1, Fault::Taken)?;
        Ok(Letter::shared(&person, &people::by_id(db, who.user)?))
    });
    app.send_later(vec![letter.await?]);
    app.hub.spaces_changed(&[user, who.user]);
    Ok(())
}

pub async fn accept(State(app): State<App>, who: Who, Path(space): Path<String>) -> Result<()> {
    let users = app.db.run(move |db| {
        let count = db.execute("UPDATE members SET accepted = 1 WHERE space = ?1 AND user = ?2", (&space, who.user))?;
        need(count == 1, Fault::Missing)?;
        ids(db, &space)
    });
    app.hub.spaces_changed(&users.await?);
    Ok(())
}

pub async fn leave(State(app): State<App>, who: Who, Path(space): Path<String>) -> Result<()> {
    let users = app.db.run(move |db| {
        let users = everyone(db, &space)?;
        let sql = "DELETE FROM members WHERE space = ?1 AND user = ?2 AND role != 'owner'";
        need(db.execute(sql, (&space, who.user))? == 1, Fault::Forbidden)?;
        Ok(users)
    });
    app.hub.spaces_changed(&users.await?);
    Ok(())
}

pub async fn set_role(
    State(app): State<App>,
    who: Who,
    Path((space, user)): Path<(String, i64)>,
    Input(new): Input<SetRole>,
) -> Result<()> {
    need(new.role != Role::Owner, Fault::Bad)?;
    let users = app.db.run(move |db| {
        may(db, &space, who.user, Role::Owner)?;
        let sql = "UPDATE members SET role = ?1 WHERE space = ?2 AND user = ?3 AND role != 'owner'";
        need(db.execute(sql, (role_name(new.role), &space, user))? == 1, Fault::Missing)?;
        everyone(db, &space)
    });
    app.hub.spaces_changed(&users.await?);
    Ok(())
}
