use crate::codes::{clean, letters};
use crate::db::now;
use crate::fault::{Result, need};
use crate::letters::Letter;
use crate::packed::Input;
use crate::people;
use crate::shared::App;
use crate::who::Admin;
use axum::Json;
use axum::extract::{Path, State};
use rusqlite::Connection;
use vibesync_talk::Fault;
use vibesync_talk::admin::{NewTicket, Ticket};

pub fn take(db: &Connection, code: &str, email: &str) -> Result<bool> {
    let sql = "UPDATE tickets SET uses = uses - 1 WHERE code = ?1 AND uses > 0 AND ends > ?2 AND email IN ('', ?3) RETURNING email";
    let found: Vec<String> = db.prepare(sql)?.query_map((code, now(), email), |row| row.get(0))?.collect::<rusqlite::Result<_>>()?;
    let owner = found.first().ok_or(Fault::Code)?;
    db.execute("DELETE FROM tickets WHERE uses < 1", [])?;
    Ok(!owner.is_empty())
}

pub async fn list(State(app): State<App>, _: Admin) -> Result<Json<Vec<Ticket>>> {
    let list = app.db.run(|db| {
        let mut seek = db.prepare("SELECT code, email, uses, ends FROM tickets WHERE ends > ?1 ORDER BY ends DESC")?;
        let row = |row: &rusqlite::Row| Ok(Ticket { code: row.get(0)?, email: row.get(1)?, uses: row.get(2)?, ends: row.get(3)? });
        Ok(seek.query_map([now()], row)?.collect::<rusqlite::Result<_>>()?)
    });
    list.await.map(Json)
}

pub async fn make(State(app): State<App>, who: Admin, Input(new): Input<NewTicket>) -> Result<Json<Ticket>> {
    need((1..=1000).contains(&new.uses) && (1..=365).contains(&new.days), Fault::Bad)?;
    let email = if new.email.trim().is_empty() { String::new() } else { people::email(&new.email)? };
    let uses = if email.is_empty() { new.uses } else { 1 };
    let ticket = Ticket { code: letters::<16>()?, email, uses, ends: now() + i64::from(new.days) * 86400 };
    let (ticket, letter) = app
        .db
        .run(move |db| {
            db.execute("INSERT INTO tickets VALUES (?1, ?2, ?3, ?4)", (&ticket.code, &ticket.email, ticket.uses, ticket.ends))?;
            let from = people::by_id(db, who.0.user)?;
            let letter = (!ticket.email.is_empty()).then(|| Letter::ticket(&ticket.email, &from, &ticket.code));
            Ok((ticket, letter))
        })
        .await?;
    app.send_later(letter.into_iter().collect());
    Ok(Json(ticket))
}

pub async fn cut(State(app): State<App>, _: Admin, Path(code): Path<String>) -> Result<()> {
    app.db.run(move |db| Ok(db.execute("DELETE FROM tickets WHERE code = ?1", [clean(&code)])?)).await?;
    Ok(())
}
