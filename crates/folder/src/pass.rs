use crate::base::Memory;
use crate::disk::{Disk, Stamp};
use crate::kind::Kind;
use crate::mirror::Options;
use crate::names::lower;
use crate::{Error, Result, disk};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::time::Instant;
use vibesync::loro::{Frontiers, VersionVector};
use vibesync::{Doc, Role, Stored, Sync, doc_id};

pub const FILES: &str = "files";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    Full,
    Large,
    Name,
    Missing,
    Refused,
    Damaged,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Note {
    Written(String),
    Moved { from: String, to: String },
    Removed(String),
    Conflict { path: String, copy: String },
    Skipped { path: String, why: Why },
    NoFolder,
    Emptied,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Held {
    pub stored: Stored,
    pub hash: String,
    pub from: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub path: String,
    pub kind: Kind,
    #[serde(default)]
    pub gone: Option<String>,
    #[serde(default)]
    pub file: Option<Held>,
}

#[derive(Default)]
pub struct Cache {
    pub clean: BTreeSet<String>,
    pub dead: BTreeSet<String>,
    pub refused: BTreeMap<String, (Stamp, Instant, Why)>,
    pub damaged: BTreeMap<String, (String, Instant)>,
}

pub struct Pass<'a> {
    pub sync: &'a Sync,
    pub options: &'a Options,
    pub memory: &'a mut Memory,
    pub cache: &'a mut Cache,
    pub index: Doc,
    pub entries: BTreeMap<String, Entry>,
    pub disk: Disk,
    pub may_edit: bool,
    pub is_owner: bool,
    pub busy: BTreeSet<String>,
    pub again: bool,
    pub notes: Vec<Note>,
}

fn hex(data: &[u8]) -> String {
    data.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn bytes(text: &str) -> Vec<u8> {
    text.as_bytes().chunks(2).filter_map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()).collect()
}

pub fn spot(doc: &Doc) -> String {
    hex(&doc.loro().oplog_frontiers().encode())
}

pub fn frontiers(text: &str) -> Option<Frontiers> {
    (!text.is_empty()).then(|| Frontiers::decode(&bytes(text)).ok()).flatten()
}

impl<'a> Pass<'a> {
    pub fn new(sync: &'a Sync, options: &'a Options, memory: &'a mut Memory, cache: &'a mut Cache) -> Result<Option<Self>> {
        let Some(place) = sync.spaces().into_iter().find(|place| place.id == options.space && place.accepted) else { return Ok(None) };
        if memory.files.is_empty() && !sync.is_caught_up(&options.space) {
            return Ok(None);
        }
        let index = sync.doc(&options.space, "index")?;
        let (notes, busy) = (Vec::new(), BTreeSet::new());
        let (may_edit, is_owner, disk) = (place.role >= Role::Editor, place.role == Role::Owner, Disk::default());
        let mut pass = Self { sync, options, memory, cache, index, entries: BTreeMap::new(), disk, may_edit, is_owner, busy, again: false, notes };
        if !options.root.is_dir() {
            pass.notes.push(Note::NoFolder);
            return Ok(Some(pass));
        }
        pass.disk = Disk::scan(&options.root)?;
        Ok(Some(pass))
    }

    pub async fn run(&mut self) -> Result<()> {
        if !self.notes.is_empty() {
            return Ok(());
        }
        if self.disk.files.is_empty() && self.memory.files.len() > 1 {
            self.notes.push(Note::Emptied);
            return Ok(());
        }
        for path in std::mem::take(&mut self.disk.odd) {
            self.skip(&path, Why::Name);
        }
        self.entries = self.index.all(FILES);
        self.take_in().await?;
        self.entries = self.index.all(FILES);
        self.hand_out().await
    }

    pub fn skip(&mut self, path: &str, why: Why) {
        self.notes.push(Note::Skipped { path: path.into(), why });
    }

    pub fn failed(&mut self, path: &str, error: Error) -> Result<()> {
        use vibesync::Fault;
        match error {
            Error::Sync(vibesync::Error::Refused(fault, _)) if fault != Fault::Login => {
                let why = match fault {
                    Fault::Full => Why::Full,
                    Fault::Large => Why::Large,
                    Fault::Missing => Why::Missing,
                    _ => Why::Refused,
                };
                if let Some(seen) = self.disk.files.get(&lower(path)) {
                    self.cache.refused.insert(lower(path), (seen.stamp, Instant::now(), why));
                }
                self.skip(path, why);
                Ok(())
            }
            Error::Sync(vibesync::Error::Offline(_)) | Error::File(_) => {
                self.again = true;
                Ok(())
            }
            other => Err(other),
        }
    }

    pub fn doc(&self, id: &str) -> Result<Doc> {
        Ok(self.sync.doc(&self.options.space, id)?)
    }

    pub fn full(&self, path: &str) -> PathBuf {
        path.split('/').fold(self.options.root.clone(), |full, name| full.join(name))
    }

    pub fn put(&mut self, id: &str, entry: Entry) -> Result<()> {
        self.index.put(FILES, id, &entry)?;
        self.entries.insert(id.into(), entry);
        Ok(())
    }

    pub fn is_alive(&mut self, id: &str, entry: &Entry) -> Result<bool> {
        let Some(gone) = &entry.gone else { return Ok(true) };
        if self.cache.dead.contains(id) {
            return Ok(false);
        }
        if entry.kind == Kind::File {
            return Ok(entry.file.as_ref().is_some_and(|file| file.hash != *gone));
        }
        let known = VersionVector::decode(&bytes(gone)).unwrap_or_default();
        let alive = !self.doc(id)?.loro().oplog_vv().iter().all(|(peer, end)| known.get(peer).is_some_and(|own| own >= end));
        if !alive {
            self.cache.dead.insert(id.into());
        }
        Ok(alive)
    }

    pub fn ended(&self, id: &str, entry: &Entry) -> Result<String> {
        if let (Kind::File, Some(file)) = (entry.kind, &entry.file) {
            return Ok(file.hash.clone());
        }
        Ok(hex(&self.doc(id)?.loro().oplog_vv().encode()))
    }

    pub fn name_for(&self, path: &str, kind: Kind) -> Result<String> {
        let own = doc_id(&self.options.space, &format!("file/{}", lower(path)));
        let fixed = matches!(kind, Kind::Data | Kind::Ink) && !self.entries.contains_key(&own);
        if fixed { Ok(own) } else { Ok(vibesync::fresh_id().map_err(vibesync::Error::from)?) }
    }

    pub fn free_copy(&self, path: &str) -> String {
        let taken =
            |own: &str| self.disk.files.contains_key(own) || self.entries.values().any(|entry| lower(&entry.path) == own) || self.full(own).exists();
        crate::names::conflict(path, &self.options.conflict, taken)
    }

    pub fn keep_copy(&mut self, path: &str, data: &[u8]) -> Result<()> {
        let copy = self.free_copy(path);
        let stamp = disk::write(&self.options.root, &copy, data, None)?;
        self.disk.files.insert(lower(&copy), disk::Seen { path: copy.clone(), stamp });
        self.notes.push(Note::Conflict { path: path.into(), copy });
        self.again = true;
        Ok(())
    }
}
