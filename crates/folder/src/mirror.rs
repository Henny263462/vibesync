use crate::base::Memory;
use crate::names::lower;
use crate::pass::{Cache, Note, Pass};
use crate::{Kind, Result};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::Duration;
use tokio::sync::Notify;
use tokio::time::{sleep, timeout};
use vibesync::{Doc, Event, Sync, doc_id};

const GATHER: Duration = Duration::from_millis(120);
const SOON: Duration = Duration::from_millis(300);
const LATER: Duration = Duration::from_secs(20);
const SWEEP: u32 = 200;

pub type Remove = Box<dyn Fn(&Path) -> std::io::Result<()> + Send + std::marker::Sync>;

pub struct Options {
    pub space: String,
    pub root: PathBuf,
    pub memory: PathBuf,
    pub conflict: String,
    pub remove: Remove,
}

#[derive(Default)]
struct Shared {
    wake: Notify,
    stop: Mutex<bool>,
    stale: Mutex<BTreeSet<String>>,
    paths: Mutex<BTreeMap<String, String>>,
}

pub struct Mirror {
    sync: Sync,
    space: String,
    index: String,
    shared: Arc<Shared>,
    task: Option<JoinHandle<()>>,
}

fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(|broken| broken.into_inner())
}

impl Options {
    pub fn new(space: &str, root: impl Into<PathBuf>, memory: impl Into<PathBuf>) -> Self {
        let remove: Remove = Box::new(|path| std::fs::remove_file(path));
        Self { space: space.into(), root: root.into(), memory: memory.into(), conflict: "conflict".into(), remove }
    }
}

struct Worker {
    sync: Sync,
    options: Options,
    shared: Arc<Shared>,
    memory: Memory,
    cache: Cache,
    told: Vec<Note>,
    rounds: u32,
}

impl Worker {
    async fn round(&mut self, tell: &dyn Fn(Note)) -> Result<bool> {
        for id in std::mem::take(&mut *held(&self.shared.stale)) {
            self.cache.clean.remove(&id);
            self.cache.dead.remove(&id);
        }
        let before = self.memory.clone();
        let Some(mut pass) = Pass::new(&self.sync, &self.options, &mut self.memory, &mut self.cache)? else { return Ok(false) };
        let mut done = pass.run().await;
        let lasting = |note: &Note| matches!(note, Note::Skipped { .. } | Note::NoFolder | Note::Emptied);
        let quiet = !pass.again && done.is_ok() && pass.notes.iter().all(lasting) && self.sync.is_caught_up(&self.options.space);
        if quiet && pass.may_edit && self.rounds.is_multiple_of(SWEEP) {
            done = pass.mend().await;
        }
        self.rounds = self.rounds.wrapping_add(u32::from(quiet));
        let (again, notes) = (pass.again, std::mem::take(&mut pass.notes));
        let paths = self.memory.files.iter().map(|(id, base)| (id.clone(), base.path.clone())).collect();
        *held(&self.shared.paths) = paths;
        if self.memory != before {
            self.memory.save(&self.options.memory)?;
        }
        notes.iter().filter(|note| !lasting(note) || !self.told.contains(note)).cloned().for_each(tell);
        self.told = notes.into_iter().filter(lasting).collect();
        done.map(|()| again)
    }

    async fn run(mut self, tell: impl Fn(Note)) {
        let (mut wait, mut tries) = (Duration::ZERO, 0_u32);
        while !*held(&self.shared.stop) {
            if timeout(wait, self.shared.wake.notified()).await.is_ok() {
                sleep(GATHER).await;
            }
            let again = self.round(&tell).await.unwrap_or(false);
            tries = if again { tries + 1 } else { 0 };
            wait = if again { (SOON * (1 << tries.min(8)) / 4).min(LATER) } else { LATER };
        }
    }
}

impl Mirror {
    pub fn start(sync: Sync, options: Options, tell: impl Fn(Note) + Send + 'static) -> std::io::Result<Self> {
        let shared = Arc::new(Shared::default());
        let (space, index) = (options.space.clone(), doc_id(&options.space, "index"));
        let memory = Memory::load(&options.memory, &space);
        let worker = Worker { sync: sync.clone(), options, shared: shared.clone(), memory, cache: Cache::default(), told: Vec::new(), rounds: 0 };
        let engine = tokio::runtime::Builder::new_current_thread().enable_time().build()?;
        let task = std::thread::Builder::new().name("vibesync-folder".into()).spawn(move || engine.block_on(worker.run(tell)))?;
        Ok(Self { sync, space, index, shared, task: Some(task) })
    }

    pub fn nudge(&self) {
        self.shared.wake.notify_one();
    }

    pub fn hear(&self, event: &Event) {
        match event {
            Event::Changed { space, doc } if *space == self.space => {
                if *doc != self.index {
                    held(&self.shared.stale).insert(doc.clone());
                }
                self.nudge();
            }
            Event::Spaces | Event::State(_) => self.nudge(),
            _ => {}
        }
    }

    pub fn edited(&self, doc: &Doc) {
        held(&self.shared.stale).insert(doc.id().to_owned());
        self.nudge();
    }

    pub fn page(&self, path: &str) -> Option<Doc> {
        let wanted = lower(path);
        let id = held(&self.shared.paths).iter().find(|(_, path)| lower(path) == wanted).map(|(id, _)| id.clone())?;
        self.sync.doc(&self.space, &id).ok().filter(|doc| Kind::Text.render(doc.loro()).is_some())
    }

    pub fn path(&self, doc: &str) -> Option<String> {
        held(&self.shared.paths).get(doc).cloned()
    }

    pub fn stop(mut self) {
        self.end();
        if let Some(task) = self.task.take() {
            let _ = task.join();
        }
    }

    fn end(&self) {
        *held(&self.shared.stop) = true;
        self.shared.wake.notify_one();
    }
}

impl Drop for Mirror {
    fn drop(&mut self) {
        self.end();
    }
}
