use crate::codes::letters;
use crate::db::now;
use crate::fault::{Fail, Result, need};
use crate::rules::{load, rules, save};
use crate::shared::App;
use crate::who::hash;
use rusqlite::{Connection, OptionalExtension, Row};
use vibesync_keys::{Bytes, Locks, fresh_id};
use vibesync_talk::Fault;
use vibesync_talk::account::{Me, State};

pub fn state_name(state: State) -> &'static str {
    match state {
        State::Confirm => "confirm",
        State::Waiting => "waiting",
        State::Active => "active",
        State::Blocked => "blocked",
    }
}

pub fn state(name: &str) -> State {
    match name {
        "confirm" => State::Confirm,
        "waiting" => State::Waiting,
        "active" => State::Active,
        _ => State::Blocked,
    }
}

pub struct Person {
    pub id: i64,
    pub email: String,
    pub name: String,
    pub lang: String,
    pub state: State,
    pub auth: Vec<u8>,
    pub public: Bytes,
    pub secret: Bytes,
    pub rescue: Bytes,
    pub rescue_proof: Vec<u8>,
}

const SEEK: &str = "SELECT id, email, name, lang, state, auth, public, secret, rescue, rescue_proof FROM users WHERE";

fn person(row: &Row) -> rusqlite::Result<Person> {
    Ok(Person {
        id: row.get(0)?,
        email: row.get(1)?,
        name: row.get(2)?,
        lang: row.get(3)?,
        state: state(&row.get::<_, String>(4)?),
        auth: row.get(5)?,
        public: Bytes(row.get(6)?),
        secret: Bytes(row.get(7)?),
        rescue: Bytes(row.get(8)?),
        rescue_proof: row.get(9)?,
    })
}

pub fn by_email(db: &Connection, email: &str) -> Result<Option<Person>> {
    Ok(db.query_row(&format!("{SEEK} email = ?1"), [email], person).optional()?)
}

pub fn by_id(db: &Connection, id: i64) -> Result<Person> {
    Ok(db.query_row(&format!("{SEEK} id = ?1"), [id], person)?)
}

pub fn email(text: &str) -> Result<String> {
    let text = text.trim().to_lowercase();
    let fine = text.len() <= 200 && !text.contains(|letter: char| letter.is_whitespace() || letter.is_control());
    let fine = fine && text.split_once('@').is_some_and(|(name, host)| !name.is_empty() && host.contains('.') && !host.contains('@'));
    if fine && text.parse::<lettre::Address>().is_ok() { Ok(text) } else { Err(Fail::with(Fault::Bad, "email")) }
}

pub fn title(text: &str) -> Result<String> {
    let text: String = text.trim().chars().filter(|letter| !letter.is_control()).take(60).collect();
    if text.is_empty() { Err(Fail::with(Fault::Bad, "name")) } else { Ok(text) }
}

pub fn check(locks: &Locks) -> Result<()> {
    let sealed = |data: &Bytes| data.len() == 73;
    let sizes = locks.auth.len() == 32 && locks.public.len() == 32 && locks.rescue_proof.len() == 32;
    need(sizes && locks.kdf.is_fine() && sealed(&locks.secret) && sealed(&locks.rescue), Fault::Bad)
}

pub struct New<'a> {
    pub email: &'a str,
    pub name: &'a str,
    pub lang: &'a str,
    pub state: State,
    pub admin: bool,
}

pub fn add(db: &Connection, new: &New, locks: &Locks) -> Result<i64> {
    let sql = "INSERT INTO users (email, name, lang, state, admin, made, salt, memory, rounds, auth, public, secret, rescue, rescue_proof)
        VALUES (?1, ?2, ?3, ?4, ?5, ?6, x'', 0, 0, x'', ?7, x'', x'', x'')";
    db.execute(sql, (new.email, new.name, new.lang, state_name(new.state), new.admin, now(), &locks.public.0))?;
    let id = db.last_insert_rowid();
    relock(db, id, locks)?;
    Ok(id)
}

pub fn relock(db: &Connection, id: i64, locks: &Locks) -> Result<()> {
    let sql = "UPDATE users SET salt = ?2, memory = ?3, rounds = ?4, auth = ?5, secret = ?6, rescue = ?7, rescue_proof = ?8 WHERE id = ?1";
    let kdf = &locks.kdf;
    let row = (id, &kdf.salt.0, kdf.memory, kdf.rounds, hash(&locks.auth), &locks.secret.0, &locks.rescue.0, hash(&locks.rescue_proof));
    db.execute(sql, row)?;
    Ok(())
}

pub fn used(db: &Connection, id: i64) -> Result<u64> {
    let sql = "SELECT (SELECT COALESCE(SUM(size), 0) FROM spaces WHERE owner = ?1)
        + (SELECT COALESCE(SUM(LENGTH(m.ring)), 0) FROM members m JOIN spaces s ON s.id = m.space WHERE s.owner = ?1)
        + (SELECT COALESCE(SUM(LENGTH(l.pack)), 0) FROM links l JOIN spaces s ON s.id = l.space WHERE s.owner = ?1)";
    Ok(db.query_row(sql, [id], |row| row.get(0))?)
}

pub fn limit(db: &Connection, id: i64) -> Result<u64> {
    let own: Option<u64> = db.query_row("SELECT most FROM users WHERE id = ?1", [id], |row| row.get(0))?;
    Ok(own.unwrap_or(rules(db)?.limit))
}

pub fn renew(db: &Connection) -> Result<String> {
    let life = fresh_id()?;
    save(db, "life", &life)?;
    Ok(life)
}

pub fn me(db: &Connection, id: i64) -> Result<Me> {
    let person = by_id(db, id)?;
    let admin = db.query_row("SELECT admin FROM users WHERE id = ?1", [id], |row| row.get(0))?;
    let life = match load(db, "life")? {
        Some(life) => life,
        None => renew(db)?,
    };
    Ok(Me { life, id, email: person.email, name: person.name, public: person.public, admin, used: used(db, id)?, limit: limit(db, id)? })
}

pub fn is_empty(db: &Connection) -> Result<bool> {
    Ok(!db.query_row("SELECT EXISTS (SELECT 1 FROM users)", [], |row| row.get::<_, bool>(0))?)
}

pub fn is_last_admin(db: &Connection, id: i64) -> Result<bool> {
    let sql = "SELECT NOT EXISTS (SELECT 1 FROM users WHERE admin AND state = 'active' AND id != ?1) AND admin FROM users WHERE id = ?1";
    Ok(db.query_row(sql, [id], |row| row.get(0))?)
}

pub async fn announce(app: &App) -> anyhow::Result<()> {
    let code = app.db.run(|db| {
        if !is_empty(db)? {
            return Ok(None);
        }
        let code = match load::<String>(db, "setup")? {
            Some(code) => code,
            None => letters::<16>()?,
        };
        save(db, "setup", &code)?;
        Ok(Some(code))
    });
    if let Some(code) = code.await.map_err(|fail| anyhow::anyhow!("{:?}", fail.fault))? {
        tracing::info!("No account yet. Open the web page and enter this setup code: {code}");
    }
    Ok(())
}
