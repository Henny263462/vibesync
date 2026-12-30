use crate::fault::{Fail, Result};
use rusqlite::{Connection, Transaction, TransactionBehavior};
use std::path::Path;
use std::sync::{Arc, Mutex};

const STEPS: &[&str] = &[include_str!("schema.sql")];

#[derive(Clone)]
pub struct Db(Arc<Mutex<Connection>>);

pub fn now() -> i64 {
    jiff::Timestamp::now().as_second()
}

impl Db {
    pub fn open(path: &Path) -> anyhow::Result<Self> {
        let mut link = Connection::open(path)?;
        link.pragma_update(None, "journal_mode", "WAL")?;
        link.pragma_update(None, "synchronous", "FULL")?;
        link.pragma_update(None, "foreign_keys", true)?;
        link.pragma_update(None, "secure_delete", true)?;
        link.busy_timeout(std::time::Duration::from_secs(10))?;
        let done: usize = link.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        anyhow::ensure!(done <= STEPS.len(), "the data belongs to a newer version of VibeSync");
        for (at, step) in STEPS.iter().enumerate().skip(done) {
            let work = link.transaction()?;
            work.execute_batch(step)?;
            work.pragma_update(None, "user_version", at + 1)?;
            work.commit()?;
        }
        Ok(Self(Arc::new(Mutex::new(link))))
    }

    pub async fn run<T: Send + 'static>(&self, job: impl FnOnce(&Transaction) -> Result<T> + Send + 'static) -> Result<T> {
        let link = self.0.clone();
        let work = move || {
            let mut link = link.lock().unwrap_or_else(|broken| broken.into_inner());
            let work = link.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let out = job(&work)?;
            work.commit()?;
            Ok(out)
        };
        tokio::task::spawn_blocking(work).await.map_err(|error| Fail::inside(&error))?
    }
}
