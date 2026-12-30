use crate::codes;
use crate::fault::{Fail, Result, need};
use crate::letters::Letter;
use crate::packed::Input;
use crate::people;
use crate::rules::post;
use crate::shared::App;
use crate::who::{Who, hash};
use axum::Json;
use axum::extract::{Path, State};
use rusqlite::Connection;
use std::time::Duration;
use vibesync_talk::Fault;
use vibesync_talk::account::{Erase, Me, Proof, Relock, Rename, Signed};
use vibesync_talk::admin::Way;

const TEN: Duration = Duration::from_secs(600);

pub async fn show(State(app): State<App>, who: Who) -> Result<Json<Me>> {
    app.db.run(move |db| people::me(db, who.user)).await.map(Json)
}

pub async fn rename(State(app): State<App>, who: Who, Input(new): Input<Rename>) -> Result<()> {
    let name = people::title(&new.name)?;
    app.db.run(move |db| Ok(db.execute("UPDATE users SET name = ?1 WHERE id = ?2", (name, who.user))?)).await?;
    Ok(())
}

pub async fn code(State(app): State<App>, who: Who) -> Result<()> {
    app.gate.pass("code", &who.user.to_string(), 5, TEN)?;
    let letter = app.db.run(move |db| {
        need(post(db)?.way != Way::None, Fault::Mail)?;
        let code = codes::make(db, who.user, "proof")?;
        Ok(Letter::proof(&people::by_id(db, who.user)?, &code))
    });
    app.send(&letter.await?).await
}

fn is_proven(db: &Connection, who: Who, proof: &Proof) -> Result<bool> {
    match proof {
        Proof::Password(auth) => Ok(people::by_id(db, who.user)?.auth == hash(auth)),
        Proof::Mail(code) => codes::fits(db, who.user, "proof", code),
        Proof::Device => Ok(post(db)?.way == Way::None),
    }
}

async fn prove(app: &App, who: Who, proof: Proof) -> Result<()> {
    app.gate.pass("prove", &who.user.to_string(), 10, TEN)?;
    let is_code = matches!(proof, Proof::Mail(_));
    let fine = app.db.run(move |db| is_proven(db, who, &proof)).await?;
    need(fine, if is_code { Fault::Code } else { Fault::Login })
}

pub async fn relock(State(app): State<App>, who: Who, Input(new): Input<Relock>) -> Result<()> {
    people::check(&new.locks)?;
    prove(&app, who, new.proof).await?;
    let done = app.db.run(move |db| {
        need(people::by_id(db, who.user)?.public == new.locks.public, Fault::Bad)?;
        people::relock(db, who.user, &new.locks)?;
        db.execute("DELETE FROM devices WHERE user = ?1 AND id != ?2", (who.user, who.device))?;
        Ok(())
    });
    done.await?;
    app.hub.recheck(&app, who.user);
    Ok(())
}

pub async fn erase(State(app): State<App>, who: Who, Input(input): Input<Erase>) -> Result<()> {
    prove(&app, who, input.proof).await?;
    remove(&app, who.user).await
}

pub async fn remove(app: &App, user: i64) -> Result<()> {
    let (spaces, others) = app
        .db
        .run(move |db| {
            need(!people::is_last_admin(db, user)?, Fault::LastAdmin)?;
            let mut own = db.prepare("SELECT id FROM spaces WHERE owner = ?1")?;
            let own: Vec<String> = own.query_map([user], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?;
            let sql = "SELECT DISTINCT user FROM members WHERE space IN (SELECT space FROM members WHERE user = ?1)";
            let others: Vec<i64> = db.prepare(sql)?.query_map([user], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?;
            db.execute("DELETE FROM users WHERE id = ?1", [user])?;
            Ok((own, others))
        })
        .await?;
    for space in spaces {
        crate::blobs::forget(app, &space).await;
    }
    app.hub.recheck(app, user);
    app.hub.spaces_changed(&others);
    Ok(())
}

pub async fn devices(State(app): State<App>, who: Who) -> Result<Json<Vec<Signed>>> {
    let list = app.db.run(move |db| {
        let mut seek = db.prepare("SELECT id, name, app, made, seen FROM devices WHERE user = ?1 ORDER BY seen DESC")?;
        let row = |row: &rusqlite::Row| {
            let id = row.get(0)?;
            Ok(Signed { id, name: row.get(1)?, app: row.get(2)?, made: row.get(3)?, seen: row.get(4)?, this: id == who.device })
        };
        Ok(seek.query_map([who.user], row)?.collect::<rusqlite::Result<_>>()?)
    });
    list.await.map(Json)
}

async fn end(app: &App, who: Who, device: i64) -> Result<()> {
    let count = app.db.run(move |db| Ok(db.execute("DELETE FROM devices WHERE id = ?1 AND user = ?2", (device, who.user))?)).await?;
    app.hub.recheck(app, who.user);
    if count == 0 { Err(Fail::from(Fault::Missing)) } else { Ok(()) }
}

pub async fn sign_out(State(app): State<App>, who: Who, Path(device): Path<i64>) -> Result<()> {
    end(&app, who, device).await
}

pub async fn logout(State(app): State<App>, who: Who) -> Result<()> {
    end(&app, who, who.device).await
}
