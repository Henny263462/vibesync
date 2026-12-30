use crate::db::now;
use crate::fault::Result;
use crate::who::hash;
use rusqlite::{Connection, OptionalExtension};
use vibesync_keys::random;

const LETTERS: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const LASTS: i64 = 3600;
const TRIES: i64 = 8;

pub fn letters<const N: usize>() -> Result<String> {
    Ok(random::<N>()?.iter().map(|byte| LETTERS[usize::from(byte % 32)] as char).collect())
}

pub fn clean(code: &str) -> String {
    code.chars().filter(|letter| letter.is_ascii_alphanumeric()).map(|letter| letter.to_ascii_uppercase()).collect()
}

fn mixed(user: i64, purpose: &str, code: &str) -> Vec<u8> {
    hash(format!("{user}/{purpose}/{}", clean(code)).as_bytes())
}

pub fn make(db: &Connection, user: i64, purpose: &str) -> Result<String> {
    let code = letters::<8>()?;
    let row = (user, purpose, mixed(user, purpose, &code), now() + LASTS);
    db.execute("INSERT OR REPLACE INTO codes (user, purpose, code, ends) VALUES (?1, ?2, ?3, ?4)", row)?;
    Ok(code)
}

pub fn fits(db: &Connection, user: i64, purpose: &str, code: &str) -> Result<bool> {
    let sql = "UPDATE codes SET tries = tries + 1 WHERE user = ?1 AND purpose = ?2 AND ends > ?3 AND tries < ?4 RETURNING code";
    let kept: Option<Vec<u8>> = db.query_row(sql, (user, purpose, now(), TRIES), |row| row.get(0)).optional()?;
    let fits = kept.is_some_and(|kept| kept == mixed(user, purpose, code));
    if fits {
        db.execute("DELETE FROM codes WHERE user = ?1 AND purpose = ?2", (user, purpose))?;
    }
    Ok(fits)
}
