use crate::api::Api;
use crate::doc::{Cell, Doc, Marks, doc_id};
use crate::error::{Error, Result};
use crate::store::{Spot, Store};
use crate::vault::Kept;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use tokio::sync::{Notify, mpsc::UnboundedSender};
use vibesync_keys::{Bytes, Grant, Person, Ring};
use vibesync_talk::account::Me;
use vibesync_talk::live::Up;
use vibesync_talk::space::{Label, Role, Space};

pub(crate) struct Known {
    pub space: Space,
    pub grant: Grant,
    pub label: Label,
    pub last: u64,
}

pub(crate) struct Login {
    pub api: Api,
    pub person: Person,
    pub kept: Kept,
    pub store: Arc<Store>,
    pub wake: Notify,
    pub again: Notify,
    pub order: tokio::sync::Mutex<()>,
    closed: AtomicBool,
    me: Mutex<Me>,
    spaces: Mutex<BTreeMap<String, Known>>,
    docs: Mutex<HashMap<Spot, Arc<Cell>>>,
    dirty: Mutex<BTreeSet<Spot>>,
    line: Mutex<Option<UnboundedSender<Up>>>,
}

pub(crate) fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(|broken| broken.into_inner())
}

impl Login {
    pub fn open(home: &Path, kept: Kept) -> Result<Self> {
        let person = Person::from_slice(&kept.person)?;
        let name = doc_id(&kept.server, &format!("person {}", person.public().text()));
        let store = Store::open(&home.join(format!("sync-{}.redb", &name[..12])))?;
        let login = Self {
            api: Api::new(&kept.server, Some(kept.token.clone()))?,
            person,
            dirty: Mutex::new(store.dirty()?),
            me: Mutex::new(kept.me.clone()),
            closed: AtomicBool::new(false),
            wake: Notify::new(),
            again: Notify::new(),
            order: tokio::sync::Mutex::default(),
            spaces: Mutex::default(),
            docs: Mutex::default(),
            line: Mutex::default(),
            kept,
            store,
        };
        login.learn(login.store.spaces()?)?;
        Ok(login)
    }

    pub fn me(&self) -> Me {
        held(&self.me).clone()
    }

    pub fn set_me(&self, me: Me) {
        *held(&self.me) = me;
    }

    pub fn spaces(&self) -> MutexGuard<'_, BTreeMap<String, Known>> {
        held(&self.spaces)
    }

    pub fn dirty(&self) -> MutexGuard<'_, BTreeSet<Spot>> {
        held(&self.dirty)
    }

    pub fn close(&self) {
        if !self.closed.swap(true, Ordering::AcqRel) {
            let _ = self.write(&[]);
        }
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }

    pub fn ring(&self, space: &str) -> Result<Ring> {
        self.grant(space).map(|grant| grant.ring)
    }

    pub fn grant(&self, space: &str) -> Result<Grant> {
        self.spaces().get(space).map(|known| known.grant.clone()).ok_or(Error::NoSpace)
    }

    pub fn may_edit(&self, space: &str) -> bool {
        self.spaces().get(space).is_some_and(|known| known.space.role >= Role::Editor && known.space.accepted)
    }

    pub fn touch(&self, space: &str, doc: &str) {
        self.dirty().insert((space.into(), doc.into()));
        self.wake.notify_one();
    }

    pub fn wake_all(&self) {
        self.again.notify_one();
    }

    pub fn settle(&self, spot: &Spot) -> Result<()> {
        let cell = self.cell(&spot.0, &spot.1)?;
        let mut dirty = self.dirty();
        if cell.loro.oplog_vv() == cell.marks().known {
            dirty.remove(spot);
        }
        Ok(())
    }

    pub fn cell(&self, space: &str, doc: &str) -> Result<Arc<Cell>> {
        let mut docs = held(&self.docs);
        let spot = (space.to_owned(), doc.to_owned());
        if let Some(cell) = docs.get(&spot) {
            return Ok(cell.clone());
        }
        let loaded = self.store.load(space, doc)?;
        let marks = Marks { known: loaded.known, saved: loaded.loro.oplog_vv(), tails: loaded.tails };
        let cell = Arc::new(Cell { loro: loaded.loro, marks: Mutex::new(marks) });
        docs.insert(spot, cell.clone());
        Ok(cell)
    }

    pub fn doc(self: &Arc<Self>, space: &str, name: &str) -> Result<Doc> {
        if !self.spaces().contains_key(space) {
            return Err(Error::NoSpace);
        }
        let id = doc_id(space, name);
        Ok(Doc { cell: self.cell(space, &id)?, space: space.into(), id, login: self.clone() })
    }

    pub fn tidy(&self) {
        held(&self.docs).retain(|spot, cell| Arc::get_mut(cell).is_none() || self.dirty().contains(spot));
    }

    pub fn is_sent(&self) -> bool {
        let dirty: BTreeSet<String> = self.dirty().iter().map(|(space, _)| space.clone()).collect();
        !dirty.iter().any(|space| self.may_edit(space))
    }

    pub fn cells(&self, space: &str) -> Vec<(String, Arc<Cell>)> {
        held(&self.docs).iter().filter(|((own, _), _)| own == space).map(|((_, doc), cell)| (doc.clone(), cell.clone())).collect()
    }

    pub fn set_line(&self, line: Option<UnboundedSender<Up>>) {
        *held(&self.line) = line;
    }

    pub fn say(&self, space: &str, data: &[u8]) -> Result<bool> {
        let ring = self.ring(space)?;
        let up = Up::Say { space: space.into(), epoch: ring.epoch(), data: ring.seal(&["say", space], data)? };
        Ok(held(&self.line).as_ref().is_some_and(|line| line.send(up).is_ok()))
    }

    pub fn hear(&self, space: &str, epoch: u32, data: &Bytes) -> Result<Vec<u8>> {
        Ok(self.ring(space)?.open(epoch, &["say", space], data)?)
    }

    pub fn persist(&self, sent: &[Spot]) -> Result<()> {
        if self.is_closed() { Err(Error::SignedOut) } else { self.write(sent) }
    }

    fn write(&self, sent: &[Spot]) -> Result<()> {
        let dirty: Vec<Spot> = self.dirty().iter().cloned().collect();
        if dirty.is_empty() && sent.is_empty() {
            return Ok(());
        }
        let (saving, mut saved) = (self.store.save()?, Vec::new());
        for (space, doc) in dirty.iter().chain(sent) {
            let cell = self.cell(space, doc)?;
            let now = cell.loro.oplog_vv();
            let marks = cell.marks();
            if now != marks.saved {
                let tails = saving.doc(space, doc, &cell.loro, &marks.saved, marks.tails)?;
                saved.push((cell.clone(), now, tails));
            }
            saving.known(space, doc, &marks.known)?;
            saving.dirty(space, doc, dirty.contains(&(space.clone(), doc.clone())))?;
        }
        saving.commit()?;
        for (cell, now, tails) in saved {
            let mut marks = cell.marks();
            (marks.saved, marks.tails) = (now, tails);
        }
        Ok(())
    }
}
