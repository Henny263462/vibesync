use crate::error::{Error, Result};
use crate::login::Login;
use loro::cursor::{Cursor, Side};
use loro::{LoroDoc, UpdateOptions, VersionVector};
use sha2::{Digest, Sha256};
use std::sync::{Arc, Mutex, MutexGuard};
use vibesync_keys::is_id;

pub(crate) struct Cell {
    pub loro: LoroDoc,
    pub marks: Mutex<Marks>,
}

pub(crate) struct Marks {
    pub known: VersionVector,
    pub saved: VersionVector,
    pub tails: u64,
}

impl Cell {
    pub fn marks(&self) -> MutexGuard<'_, Marks> {
        self.marks.lock().unwrap_or_else(|broken| broken.into_inner())
    }
}

#[derive(Clone)]
pub struct Doc {
    pub(crate) space: String,
    pub(crate) id: String,
    pub(crate) cell: Arc<Cell>,
    pub(crate) login: Arc<Login>,
}

pub fn doc_id(space: &str, name: &str) -> String {
    if is_id(name) {
        return name.to_owned();
    }
    let hash = Sha256::new().chain_update(space).chain_update("/").chain_update(name).finalize();
    hash[..16].iter().map(|byte| format!("{byte:02x}")).collect()
}

impl Doc {
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn space(&self) -> &str {
        &self.space
    }

    pub fn loro(&self) -> &LoroDoc {
        &self.cell.loro
    }

    pub fn may_edit(&self) -> bool {
        self.login.may_edit(&self.space)
    }

    pub fn touch(&self) {
        self.cell.loro.commit();
        self.login.touch(&self.space, &self.id);
    }

    pub fn edit<T>(&self, change: impl FnOnce(&LoroDoc) -> std::result::Result<T, loro::LoroError>) -> Result<T> {
        if self.login.is_closed() {
            return Err(Error::SignedOut);
        }
        if !self.may_edit() {
            return Err(Error::ReadOnly);
        }
        let done = change(&self.cell.loro);
        self.touch();
        Ok(done?)
    }

    pub fn text(&self, name: &str) -> String {
        self.cell.loro.get_text(name).to_string()
    }

    pub fn set_text(&self, name: &str, text: &str) -> Result<()> {
        self.edit(|loro| {
            let own = loro.get_text(name);
            if own.to_string() == text {
                return Ok(());
            }
            let quick = UpdateOptions { timeout_ms: Some(200.0), ..UpdateOptions::default() };
            if own.update(text, quick).is_err() {
                let _ = own.update_by_line(text, UpdateOptions::default());
            }
            Ok(())
        })
    }

    pub fn pin(&self, name: &str, at: usize) -> Option<Vec<u8>> {
        self.cell.loro.commit();
        self.cell.loro.get_text(name).get_cursor(at, Side::Middle).map(|cursor| cursor.encode())
    }

    pub fn find(&self, pin: &[u8]) -> Option<usize> {
        let cursor = Cursor::decode(pin).ok()?;
        self.cell.loro.get_cursor_pos(&cursor).ok().map(|found| found.current.pos)
    }
}
