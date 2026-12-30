use crate::codes;
use crate::db::now;
use crate::fault::{Fail, Result, need};
use crate::letters::Letter;
use crate::packed::Input;
use crate::people::{self, New};
use crate::rules::{load, post, rules};
use crate::shared::App;
use crate::tickets;
use crate::who::{Place, hash};
use axum::Json;
use axum::extract::State as Shared;
use rusqlite::Connection;
use std::time::Duration;
use vibesync_keys::{Bytes, Kdf, random};
use vibesync_talk::Fault;
use vibesync_talk::account::*;
use vibesync_talk::admin::{Entry, Way};

const HOUR: Duration = Duration::from_secs(3600);
const TEN: Duration = Duration::from_secs(600);

pub async fn about(Shared(app): Shared<App>) -> Result<Json<About>> {
    let about = app.db.run(|db| {
        let (rules, mail) = (rules(db)?, post(db)?.way != Way::None);
        let version = env!("CARGO_PKG_VERSION").into();
        Ok(About { vibesync: vibesync_talk::VERSION, version, name: rules.name, entry: rules.entry, mail, setup: people::is_empty(db)? })
    });
    about.await.map(Json)
}

enum Pass {
    Setup,
    Normal { confirmed: bool, waiting: bool },
}

fn entry(db: &Connection, email: &str, code: &str) -> Result<Pass> {
    if people::is_empty(db)? {
        let setup: Option<String> = load(db, "setup")?;
        need(setup.is_some_and(|setup| setup == codes::clean(code)), Fault::Code)?;
        return Ok(Pass::Setup);
    }
    if !code.trim().is_empty() {
        let confirmed = tickets::take(db, &codes::clean(code), email)?;
        return Ok(Pass::Normal { confirmed, waiting: false });
    }
    match rules(db)?.entry {
        Entry::Open => Ok(Pass::Normal { confirmed: false, waiting: false }),
        Entry::Request => Ok(Pass::Normal { confirmed: false, waiting: true }),
        Entry::Invite => Err(Fault::Code.into()),
        Entry::Closed => Err(Fault::Closed.into()),
    }
}

fn enter(db: &Connection, new: &Register) -> Result<(State, Vec<Letter>)> {
    let (email, name) = (people::email(&new.email)?, people::title(&new.name)?);
    let mail = post(db)?.way != Way::None;
    let must = mail && rules(db)?.confirm;
    let way = entry(db, &email, &new.code)?;
    let old = people::by_email(db, &email)?;
    if let Some(old) = old.as_ref().filter(|old| old.state != State::Confirm) {
        need(must, Fault::Taken)?;
        return Ok((State::Confirm, vec![Letter::already(old)]));
    }
    if let Some(old) = old {
        db.execute("DELETE FROM users WHERE id = ?1", [old.id])?;
    }
    let (state, admin, after) = match way {
        Pass::Setup => (State::Active, true, State::Active),
        Pass::Normal { confirmed, waiting } => {
            let after = if waiting { State::Waiting } else { State::Active };
            (if must && !confirmed { State::Confirm } else { after }, false, after)
        }
    };
    let lang = if new.lang == "de" { "de" } else { "en" };
    let id = people::add(db, &New { email: &email, name: &name, lang, state, admin }, &new.locks)?;
    if admin {
        db.execute("DELETE FROM settings WHERE name = 'setup'", [])?;
    }
    if state == State::Confirm {
        let purpose = format!("confirm-{}", people::state_name(after));
        let code = codes::make(db, id, &purpose)?;
        return Ok((state, vec![Letter::confirm(&email, lang, &code)]));
    }
    Ok((state, if state == State::Waiting { knock(db, &email)? } else { Vec::new() }))
}

fn knock(db: &Connection, email: &str) -> Result<Vec<Letter>> {
    let mut seek = db.prepare("SELECT email, lang FROM users WHERE admin AND state = 'active'")?;
    let admins = seek.query_map([], |row| Ok(Letter::request(&row.get::<_, String>(0)?, &row.get::<_, String>(1)?, email)))?;
    Ok(admins.collect::<rusqlite::Result<_>>()?)
}

pub async fn register(Shared(app): Shared<App>, place: Place, Input(new): Input<Register>) -> Result<Json<Registered>> {
    app.gate.pass("register", &place.0, 10, HOUR)?;
    people::check(&new.locks)?;
    let (state, letters) = app.db.run(move |db| enter(db, &new)).await?;
    app.send_later(letters);
    Ok(Json(Registered { state }))
}

pub async fn confirm(Shared(app): Shared<App>, place: Place, Input(input): Input<Confirm>) -> Result<Json<Registered>> {
    app.gate.pass("confirm", &place.0, 30, HOUR)?;
    let done = app.db.run(move |db| {
        let person = people::by_email(db, &people::email(&input.email)?)?.filter(|person| person.auth == hash(&input.auth));
        let Some(person) = person else { return Ok(None) };
        for after in [State::Active, State::Waiting] {
            let name = people::state_name(after);
            if person.state == State::Confirm && codes::fits(db, person.id, &format!("confirm-{name}"), &input.code)? {
                db.execute("UPDATE users SET state = ?1 WHERE id = ?2", (name, person.id))?;
                return Ok(Some((after, if after == State::Waiting { knock(db, &person.email)? } else { Vec::new() })));
            }
        }
        Ok(None)
    });
    let (state, letters) = done.await?.ok_or(Fault::Code)?;
    app.send_later(letters);
    Ok(Json(Registered { state }))
}

pub async fn start(Shared(app): Shared<App>, place: Place, Input(input): Input<Email>) -> Result<Json<Kdf>> {
    app.gate.pass("start", &place.0, 60, TEN)?;
    let email = people::email(&input.email)?;
    let mixed = hash(&[app.key.bytes(), b"salt", email.as_bytes()].concat());
    let kdf = app.db.run(move |db| {
        let row = |row: &rusqlite::Row| Ok(Kdf { salt: Bytes(row.get(0)?), memory: row.get(1)?, rounds: row.get(2)? });
        match db.query_row("SELECT salt, memory, rounds FROM users WHERE email = ?1", [email], row) {
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(Kdf::with(mixed[..16].to_vec())),
            other => Ok(other?),
        }
    });
    kdf.await.map(Json)
}

pub async fn login(Shared(app): Shared<App>, place: Place, Input(input): Input<Login>) -> Result<Json<Session>> {
    let email = people::email(&input.email)?;
    app.gate.pass("login", &place.0, 20, TEN)?;
    app.gate.pass("login-email", &email, 30, TEN)?;
    let token = Bytes(random::<32>()?.to_vec()).text();
    let session = app.db.run(move |db| {
        let person = people::by_email(db, &email)?.filter(|person| person.auth == hash(&input.auth)).ok_or(Fault::Login)?;
        if person.state != State::Active {
            return Err(Fail::with(Fault::State, people::state_name(person.state)));
        }
        let cut = |text: &str| text.chars().filter(|letter| !letter.is_control()).take(60).collect::<String>();
        let row = (person.id, hash(token.as_bytes()), cut(&input.device.name), cut(&input.device.app), now());
        db.execute("INSERT INTO devices (user, token, name, app, made, seen) VALUES (?1, ?2, ?3, ?4, ?5, ?5)", row)?;
        db.execute("UPDATE users SET seen = ?1 WHERE id = ?2", (now(), person.id))?;
        Ok(Session { token, secret: person.secret, me: people::me(db, person.id)? })
    });
    session.await.map(Json)
}

pub async fn rescue(Shared(app): Shared<App>, place: Place, Input(input): Input<Rescue>) -> Result<Json<Rescued>> {
    let email = people::email(&input.email)?;
    app.gate.pass("rescue", &place.0, 20, TEN)?;
    if let Some(locks) = &input.locks {
        people::check(locks)?;
    }
    let done = app.db.run(move |db| {
        let person = people::by_email(db, &email)?.filter(|person| person.rescue_proof == hash(&input.proof)).ok_or(Fault::Login)?;
        if let Some(locks) = input.locks {
            need(locks.public == person.public, Fault::Bad)?;
            people::relock(db, person.id, &locks)?;
            db.execute("DELETE FROM devices WHERE user = ?1", [person.id])?;
        }
        Ok((person.id, Rescued { secret: person.rescue }))
    });
    let (user, rescued) = done.await?;
    app.hub.recheck(&app, user);
    Ok(Json(rescued))
}
