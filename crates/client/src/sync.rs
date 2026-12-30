use crate::doc::Doc;
use crate::error::{Error, Result};
use crate::event::{Event, State};
use crate::login::{Login, held};
use crate::vault::{Kept, Vault};
use crate::work;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, SystemTime};
use tokio::runtime::Runtime;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::task::JoinHandle;
use vibesync_talk::account::{Device, Me};

const LOOK: Duration = Duration::from_secs(4);

#[derive(Clone, Debug)]
pub struct Setup {
    pub app: String,
    pub device: String,
    pub home: PathBuf,
    pub vault: PathBuf,
}

impl Setup {
    pub fn new(app: &str, home: impl Into<PathBuf>) -> Self {
        let device = std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")).unwrap_or_else(|_| "Computer".into());
        Self { app: app.into(), device, home: home.into(), vault: crate::vault::usual() }
    }

    pub(crate) fn device(&self) -> Device {
        Device { name: self.device.clone(), app: self.app.clone() }
    }
}

pub(crate) struct Inner {
    pub setup: Setup,
    pub vault: Vault,
    pub events: UnboundedSender<Event>,
    login: Mutex<Option<Arc<Login>>>,
    state: Mutex<State>,
    task: Mutex<Option<JoinHandle<()>>>,
    seen: Mutex<Option<SystemTime>>,
    engine: Option<Runtime>,
}

#[derive(Clone)]
pub struct Sync(pub(crate) Arc<Inner>);

impl Drop for Inner {
    fn drop(&mut self) {
        if let Some(login) = held(&self.login).take() {
            login.close();
        }
        if let Some(engine) = self.engine.take() {
            engine.shutdown_background();
        }
    }
}

impl Inner {
    pub fn set_state(&self, state: State) {
        if std::mem::replace(&mut *held(&self.state), state) != state {
            let _ = self.events.send(Event::State(state));
        }
    }

    pub fn lost(&self, login: &Arc<Login>) {
        let mut own = held(&self.login);
        if own.as_ref().is_some_and(|own| Arc::ptr_eq(own, login)) {
            login.close();
            if self.vault.load().is_some_and(|kept| kept.token == login.kept.token) {
                self.vault.clear();
            }
            *held(&self.seen) = self.vault.stamp();
            *own = None;
            drop(own);
            self.set_state(State::SignedOut);
            let _ = self.events.send(Event::Account);
        }
    }

    fn begin(self: &Arc<Self>, kept: Option<Kept>) -> Result<()> {
        if let Some(task) = held(&self.task).take() {
            task.abort();
        }
        if let Some(old) = held(&self.login).take() {
            old.close();
        }
        let Some(kept) = kept else {
            self.set_state(State::SignedOut);
            let _ = self.events.send(Event::Account);
            return Ok(());
        };
        let login = Arc::new(Login::open(&self.setup.home, kept)?);
        *held(&self.login) = Some(login.clone());
        let task = self.engine.as_ref().map(|engine| engine.spawn(work::run(Arc::downgrade(self), login)));
        *held(&self.task) = task;
        let _ = self.events.send(Event::Account);
        Ok(())
    }

    pub fn enter(self: &Arc<Self>, kept: Option<Kept>) -> Result<()> {
        match &kept {
            Some(kept) => self.vault.save(kept)?,
            None => self.vault.clear(),
        }
        *held(&self.seen) = self.vault.stamp();
        self.begin(kept)
    }

    fn look(self: &Arc<Self>) {
        let stamp = self.vault.stamp();
        if std::mem::replace(&mut *held(&self.seen), stamp) == stamp {
            return;
        }
        let kept = self.vault.load();
        let token = held(&self.login).as_ref().map(|login| login.kept.token.clone());
        if kept.as_ref().map(|kept| kept.token.clone()) != token {
            let _ = self.begin(kept);
        }
    }
}

async fn watch(inner: Weak<Inner>) {
    loop {
        tokio::time::sleep(LOOK).await;
        let Some(inner) = inner.upgrade() else { return };
        inner.look();
    }
}

impl Sync {
    pub fn open(setup: Setup) -> Result<(Self, UnboundedReceiver<Event>)> {
        let engine = tokio::runtime::Builder::new_multi_thread().worker_threads(2).thread_name("vibesync").enable_all().build()?;
        let (events, heard) = unbounded_channel();
        let vault = Vault::new(setup.vault.clone());
        let (kept, seen) = (vault.load(), Mutex::new(vault.stamp()));
        let inner = Arc::new(Inner {
            setup,
            vault,
            events,
            seen,
            login: Mutex::default(),
            state: Mutex::new(State::SignedOut),
            task: Mutex::default(),
            engine: Some(engine),
        });
        inner.begin(kept)?;
        if let Some(engine) = &inner.engine {
            engine.spawn(watch(Arc::downgrade(&inner)));
        }
        Ok((Self(inner), heard))
    }

    pub(crate) fn login(&self) -> Result<Arc<Login>> {
        held(&self.0.login).clone().ok_or(Error::SignedOut)
    }

    pub(crate) async fn run<T: Send + 'static>(&self, job: impl Future<Output = Result<T>> + Send + 'static) -> Result<T> {
        let engine = self.0.engine.as_ref().ok_or(Error::SignedOut)?;
        engine.spawn(job).await.map_err(Error::local)?
    }

    pub fn state(&self) -> State {
        *held(&self.0.state)
    }

    pub fn me(&self) -> Option<Me> {
        self.login().ok().map(|login| login.me())
    }

    pub fn server(&self) -> Option<String> {
        self.login().ok().map(|login| login.kept.server.clone())
    }

    pub fn doc(&self, space: &str, name: &str) -> Result<Doc> {
        self.login()?.doc(space, name)
    }

    pub fn docs(&self, space: &str) -> Result<Vec<String>> {
        let login = self.login()?;
        let mut docs = login.store.docs(space)?;
        docs.extend(login.cells(space).into_iter().map(|(doc, _)| doc));
        Ok(docs.into_iter().collect())
    }

    pub fn say(&self, space: &str, data: &[u8]) -> Result<bool> {
        self.login()?.say(space, data)
    }

    pub fn save(&self) -> Result<()> {
        self.login()?.persist(&[])
    }

    pub fn is_caught_up(&self, space: &str) -> bool {
        self.login().is_ok_and(|login| login.spaces().get(space).is_some_and(|known| known.last >= known.space.head))
    }

    pub fn is_sent(&self) -> bool {
        self.login().is_ok_and(|login| login.dirty().is_empty())
    }
}
