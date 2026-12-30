use crate::fault::{Fail, Result, need};
use crate::letters::Letter;
use crate::me;
use crate::packed::Input;
use crate::people::{self, state_name};
use crate::rules;
use crate::shared::App;
use crate::who::Admin;
use axum::Json;
use axum::extract::{Path, State};
use vibesync_talk::Fault;
use vibesync_talk::account::State as Stage;
use vibesync_talk::admin::{Edit, Overview, Post, Rules, User, Way};

pub async fn overview(State(app): State<App>, _: Admin) -> Result<Json<Overview>> {
    let online = app.hub.online() as u32;
    let sum = app.db.run(move |db| {
        let sql = "SELECT (SELECT COUNT(*) FROM users), (SELECT COUNT(*) FROM users WHERE state = 'waiting'),
            (SELECT COUNT(*) FROM spaces), (SELECT COALESCE(SUM(size), 0) FROM spaces)";
        let version = env!("CARGO_PKG_VERSION").to_owned();
        Ok(db.query_row(sql, [], |row| {
            Ok(Overview { users: row.get(0)?, waiting: row.get(1)?, spaces: row.get(2)?, used: row.get(3)?, online, version })
        })?)
    });
    sum.await.map(Json)
}

pub async fn users(State(app): State<App>, _: Admin) -> Result<Json<Vec<User>>> {
    let list = app.db.run(|db| {
        let sql = "SELECT id, email, name, state, admin, made, seen, most, (SELECT COALESCE(SUM(size), 0) FROM spaces WHERE owner = u.id),
            (SELECT COUNT(*) FROM spaces WHERE owner = u.id) FROM users u ORDER BY state != 'waiting', made DESC";
        let row = |row: &rusqlite::Row| {
            Ok(User {
                id: row.get(0)?,
                email: row.get(1)?,
                name: row.get(2)?,
                state: people::state(&row.get::<_, String>(3)?),
                admin: row.get(4)?,
                made: row.get(5)?,
                seen: row.get(6)?,
                limit: row.get(7)?,
                used: row.get(8)?,
                spaces: row.get(9)?,
            })
        };
        Ok(db.prepare(sql)?.query_map([], row)?.collect::<rusqlite::Result<_>>()?)
    });
    list.await.map(Json)
}

pub async fn edit(State(app): State<App>, _: Admin, Path(user): Path<i64>, Input(edit): Input<Edit>) -> Result<()> {
    let letter = app.db.run(move |db| {
        let person = people::by_id(db, user)?;
        let loses = edit.admin == Some(false) || edit.state.is_some_and(|state| state != Stage::Active);
        need(!(loses && people::is_last_admin(db, user)?), Fault::LastAdmin)?;
        if let Some(state) = edit.state {
            need(matches!(state, Stage::Active | Stage::Blocked), Fault::Bad)?;
            db.execute("UPDATE users SET state = ?1 WHERE id = ?2", (state_name(state), user))?;
        }
        if let Some(admin) = edit.admin {
            db.execute("UPDATE users SET admin = ?1 WHERE id = ?2", (admin, user))?;
        }
        if let Some(limit) = edit.limit {
            need(limit.is_none_or(|limit| limit < 1 << 50), Fault::Bad)?;
            db.execute("UPDATE users SET most = ?1 WHERE id = ?2", (limit, user))?;
        }
        Ok((person.state == Stage::Waiting && edit.state == Some(Stage::Active)).then(|| Letter::approved(&person)))
    });
    app.send_later(letter.await?.into_iter().collect());
    app.hub.recheck(&app, user);
    Ok(())
}

pub async fn remove(State(app): State<App>, _: Admin, Path(user): Path<i64>) -> Result<()> {
    me::remove(&app, user).await
}

pub async fn rules(State(app): State<App>, _: Admin) -> Result<Json<Rules>> {
    app.db.run(|db| rules::rules(db)).await.map(Json)
}

pub async fn set_rules(State(app): State<App>, _: Admin, Input(mut new): Input<Rules>) -> Result<()> {
    new.name = people::title(&new.name)?;
    new.address = new.address.trim().trim_end_matches('/').to_owned();
    let url = new.address.is_empty() || reqwest::Url::parse(&new.address).is_ok_and(|url| matches!(url.scheme(), "http" | "https"));
    if !url || new.limit >= 1 << 50 {
        return Err(Fail::with(Fault::Bad, "address"));
    }
    app.db.run(move |db| rules::save(db, "rules", &new)).await
}

pub async fn post(State(app): State<App>, _: Admin) -> Result<Json<Post>> {
    app.db.run(|db| rules::post(db)).await.map(Json)
}

pub async fn set_post(State(app): State<App>, _: Admin, Input(mut new): Input<Post>) -> Result<()> {
    new.from = new.from.trim().to_owned();
    new.host = new.host.trim().to_owned();
    if new.way != Way::None {
        need(new.from.parse::<lettre::message::Mailbox>().is_ok(), Fault::Bad)?;
        need(new.way != Way::Smtp || !new.host.is_empty() && new.port > 0, Fault::Bad)?;
    }
    let own = app.clone();
    app.db.run(move |db| rules::save_post(db, &own.key, new)).await
}

pub async fn test_post(State(app): State<App>, who: Admin) -> Result<()> {
    let person = app
        .db
        .run(move |db| {
            need(rules::post(db)?.way != Way::None, Fault::Mail)?;
            people::by_id(db, who.0.user)
        })
        .await?;
    app.send(&Letter::test(&person.email, &person.lang)).await
}
