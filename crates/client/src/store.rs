use crate::error::Result;
use crate::trust::Trust;
use loro::{ExportMode, LoroDoc, VersionVector};
use redb::{Database, DatabaseError, ReadableDatabase, ReadableTable, TableDefinition, WriteTransaction};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, Weak};
use std::time::Duration;
use vibesync_talk::space::Space;
use vibesync_talk::{pack, unpack};

type Pair = (&'static str, &'static str);

const DOCS: TableDefinition<Pair, &[u8]> = TableDefinition::new("docs");
const TAILS: TableDefinition<(&str, &str, u64), &[u8]> = TableDefinition::new("tails");
const KNOWN: TableDefinition<Pair, &[u8]> = TableDefinition::new("known");
const DIRTY: TableDefinition<Pair, ()> = TableDefinition::new("dirty");
const MARKS: TableDefinition<&str, u64> = TableDefinition::new("marks");
const PINS: TableDefinition<i64, &[u8]> = TableDefinition::new("pins");
const UNREAD: TableDefinition<Pair, ()> = TableDefinition::new("unread");
const TRUST: TableDefinition<&str, &[u8]> = TableDefinition::new("trust");
const NOTES: TableDefinition<&str, &[u8]> = TableDefinition::new("notes");

const TAILS_MOST: u64 = 60;
const TRIES: u32 = 100;

static OPEN: LazyLock<Mutex<HashMap<PathBuf, Weak<Store>>>> = LazyLock::new(Mutex::default);

pub type Spot = (String, String);

pub struct Store(Database);

pub struct Loaded {
    pub loro: LoroDoc,
    pub known: VersionVector,
    pub tails: u64,
}

pub struct Saving(WriteTransaction);

fn reach(path: &Path) -> Result<Database> {
    for _ in 0..TRIES {
        match Database::create(path) {
            Err(DatabaseError::DatabaseAlreadyOpen) => std::thread::sleep(Duration::from_millis(20)),
            done => return Ok(done?),
        }
    }
    Ok(Database::create(path)?)
}

impl Store {
    pub fn open(path: &Path) -> Result<Arc<Self>> {
        let mut open = OPEN.lock().unwrap_or_else(|broken| broken.into_inner());
        if let Some(store) = open.get(path).and_then(Weak::upgrade) {
            return Ok(store);
        }
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let data = reach(path)?;
        let write = data.begin_write()?;
        write.open_table(DOCS)?;
        write.open_table(TAILS)?;
        write.open_table(KNOWN)?;
        write.open_table(DIRTY)?;
        write.open_table(MARKS)?;
        write.open_table(PINS)?;
        write.open_table(TRUST)?;
        write.open_table(UNREAD)?;
        write.open_table(NOTES)?;
        write.commit()?;
        let store = Arc::new(Self(data));
        open.retain(|_, store| store.strong_count() > 0);
        open.insert(path.to_owned(), Arc::downgrade(&store));
        Ok(store)
    }

    pub fn load(&self, space: &str, doc: &str) -> Result<Loaded> {
        let read = self.0.begin_read()?;
        let loro = LoroDoc::new();
        if let Some(data) = read.open_table(DOCS)?.get((space, doc))? {
            loro.import(data.value())?;
        }
        let mut tails = 0;
        for row in read.open_table(TAILS)?.range((space, doc, 0)..=(space, doc, u64::MAX))? {
            let (key, data) = row?;
            loro.import(data.value())?;
            tails = key.value().2 + 1;
        }
        let known = read.open_table(KNOWN)?.get((space, doc))?.and_then(|data| VersionVector::decode(data.value()).ok()).unwrap_or_default();
        Ok(Loaded { loro, known, tails })
    }

    pub fn docs(&self, space: &str) -> Result<BTreeSet<String>> {
        let (read, mut out) = (self.0.begin_read()?, BTreeSet::new());
        for row in read.open_table(KNOWN)?.range((space, "")..)? {
            let key = row?.0;
            let (own, doc) = key.value();
            if own != space {
                break;
            }
            out.insert(doc.to_owned());
        }
        Ok(out)
    }

    pub fn dirty(&self) -> Result<BTreeSet<Spot>> {
        let read = self.0.begin_read()?;
        let row = |row: std::result::Result<(redb::AccessGuard<Pair>, redb::AccessGuard<()>), redb::StorageError>| {
            let key = row?.0;
            Ok((key.value().0.to_owned(), key.value().1.to_owned()))
        };
        read.open_table(DIRTY)?.iter()?.map(row).collect()
    }

    pub fn is_unread(&self, space: &str, doc: &str) -> Result<bool> {
        Ok(self.0.begin_read()?.open_table(UNREAD)?.get((space, doc))?.is_some())
    }

    pub fn mark(&self, space: &str) -> Result<u64> {
        Ok(self.0.begin_read()?.open_table(MARKS)?.get(space)?.map_or(0, |mark| mark.value()))
    }

    pub fn spaces(&self) -> Result<Vec<Space>> {
        let read = self.0.begin_read()?;
        Ok(read.open_table(NOTES)?.get("spaces")?.and_then(|data| unpack(data.value())).unwrap_or_default())
    }

    pub fn trust(&self, space: &str) -> Result<Option<Trust>> {
        Ok(self.0.begin_read()?.open_table(TRUST)?.get(space)?.and_then(|data| unpack(data.value())))
    }

    pub fn life(&self) -> Result<Option<String>> {
        let read = self.0.begin_read()?;
        Ok(read.open_table(NOTES)?.get("life")?.and_then(|data| String::from_utf8(data.value().to_vec()).ok()))
    }

    pub fn pin(&self, user: i64, public: &[u8]) -> Result<bool> {
        if let Some(old) = self.0.begin_read()?.open_table(PINS)?.get(user)? {
            return Ok(old.value() == public);
        }
        let write = self.0.begin_write()?;
        write.open_table(PINS)?.insert(user, public)?;
        write.commit()?;
        Ok(true)
    }

    pub fn save(&self) -> Result<Saving> {
        Ok(Saving(self.0.begin_write()?))
    }
}

impl Saving {
    pub fn doc(&self, space: &str, doc: &str, loro: &LoroDoc, from: &VersionVector, tails: u64) -> Result<u64> {
        let mut table = self.0.open_table(TAILS)?;
        if tails < TAILS_MOST {
            table.insert((space, doc, tails), loro.export(ExportMode::updates(from))?.as_slice())?;
            return Ok(tails + 1);
        }
        table.retain_in((space, doc, 0)..=(space, doc, u64::MAX), |_, _| false)?;
        self.0.open_table(DOCS)?.insert((space, doc), loro.export(ExportMode::Snapshot)?.as_slice())?;
        Ok(0)
    }

    pub fn known(&self, space: &str, doc: &str, known: &VersionVector) -> Result<()> {
        self.0.open_table(KNOWN)?.insert((space, doc), known.encode().as_slice())?;
        Ok(())
    }

    pub fn dirty(&self, space: &str, doc: &str, dirty: bool) -> Result<()> {
        let mut table = self.0.open_table(DIRTY)?;
        if dirty {
            table.insert((space, doc), ())?
        } else {
            table.remove((space, doc))?
        };
        Ok(())
    }

    pub fn unread(&self, space: &str, doc: &str, unread: bool) -> Result<()> {
        let mut table = self.0.open_table(UNREAD)?;
        if unread {
            table.insert((space, doc), ())?
        } else {
            table.remove((space, doc))?
        };
        Ok(())
    }

    pub fn mark(&self, space: &str, seq: u64) -> Result<()> {
        self.0.open_table(MARKS)?.insert(space, seq)?;
        Ok(())
    }

    pub fn spaces(&self, spaces: &Vec<Space>) -> Result<()> {
        self.0.open_table(NOTES)?.insert("spaces", pack(spaces).as_slice())?;
        Ok(())
    }

    pub fn trust(&self, space: &str) -> Result<Option<Trust>> {
        Ok(self.0.open_table(TRUST)?.get(space)?.and_then(|data| unpack(data.value())))
    }

    pub fn set_trust(&self, space: &str, trust: &Trust) -> Result<()> {
        self.0.open_table(TRUST)?.insert(space, pack(trust).as_slice())?;
        Ok(())
    }

    pub fn life(&self, life: &str) -> Result<()> {
        self.0.open_table(NOTES)?.insert("life", life.as_bytes())?;
        Ok(())
    }

    pub fn commit(self) -> Result<()> {
        Ok(self.0.commit()?)
    }
}
