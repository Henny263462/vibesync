use crate::error::{Error, Result};
use crate::event::{Event, Trouble};
use crate::login::Login;
use crate::store::Spot;
use loro::{ExportMode, VersionVector};
use std::collections::BTreeSet;
use std::sync::atomic::Ordering;
use tokio::sync::mpsc::UnboundedSender;
use vibesync_talk::account::Me;
use vibesync_talk::change::{Change, Draft, Fold, Pulled, Push, Pushed, Weight};
use vibesync_talk::space::{Role, Space};
use vibesync_talk::{Fault, MOST_CHANGE};

const BATCH: usize = 4 * 1024 * 1024;
const MANY: u64 = 300;
const HEAVY: u64 = 1024 * 1024;

pub(crate) struct Trade<'a> {
    pub login: &'a Login,
    pub events: &'a UnboundedSender<Event>,
}

struct Sent {
    spot: Spot,
    upto: VersionVector,
}

impl Trade<'_> {
    fn tell(&self, event: Event) {
        let _ = self.events.send(event);
    }

    pub async fn refresh(&self) -> Result<()> {
        let list: Vec<Space> = self.login.api.get("/spaces").await?;
        let saving = self.login.store.save()?;
        saving.spaces(&list)?;
        saving.commit()?;
        let before = self.shape();
        self.login.learn(&list)?;
        if self.shape() != before {
            self.tell(Event::Spaces);
        }
        Ok(())
    }

    fn shape(&self) -> Vec<(String, String, u32, Role, bool, u32)> {
        let shape = |space: &Space, name: &str| (space.id.clone(), name.to_owned(), space.epoch, space.role, space.accepted, space.members);
        self.login.spaces().values().map(|known| shape(&known.space, &known.label.name)).collect()
    }

    pub async fn all(&self) -> Result<()> {
        self.login.persist(&[])?;
        let me: Me = self.login.api.get("/me").await?;
        self.refresh().await?;
        self.meet(&me.life)?;
        self.login.set_me(me);
        let behind: Vec<(String, u64, u64)> = {
            let spaces = self.login.spaces();
            let open = spaces.values().filter(|known| known.space.accepted);
            open.map(|known| (known.space.id.clone(), known.last, known.space.head)).collect()
        };
        for (space, last, head) in behind {
            if head < last {
                self.start_over(&space)?;
            }
            if head != last {
                self.pull(&space).await?;
            }
        }
        self.push().await
    }

    fn meet(&self, life: &str) -> Result<()> {
        let old = self.login.store.life()?;
        if old.as_deref() == Some(life) {
            return Ok(());
        }
        if old.is_some() {
            let spaces: Vec<String> = self.login.spaces().keys().cloned().collect();
            for space in spaces {
                self.start_over(&space)?;
            }
        }
        let saving = self.login.store.save()?;
        saving.life(life)?;
        saving.commit()
    }

    fn start_over(&self, space: &str) -> Result<()> {
        let docs = self.login.store.docs(space)?;
        let mut spots = Vec::new();
        for doc in docs {
            self.login.cell(space, &doc)?.marks().known = VersionVector::default();
            if self.login.may_edit(space) {
                self.login.dirty().insert((space.into(), doc.clone()));
            }
            spots.push((space.to_owned(), doc));
        }
        self.login.persist(&spots)?;
        self.set_last(space, 0)
    }

    fn set_last(&self, space: &str, last: u64) -> Result<()> {
        let saving = self.login.store.save()?;
        saving.mark(space, last)?;
        saving.commit()?;
        if let Some(known) = self.login.spaces().get_mut(space) {
            known.last = last;
        }
        Ok(())
    }

    fn last(&self, space: &str) -> Option<u64> {
        self.login.spaces().get(space).filter(|known| known.space.accepted).map(|known| known.last)
    }

    pub async fn pull(&self, space: &str) -> Result<()> {
        while let Some(last) = self.last(space) {
            let pulled: Pulled = self.login.api.load(&format!("/spaces/{space}/changes?since={last}")).await?;
            self.take(space, &pulled.changes, pulled.head).await?;
            if !pulled.more {
                break;
            }
        }
        Ok(())
    }

    pub async fn hear(&self, space: &str, prev: u64, changes: &[Change]) -> Result<()> {
        let (Some(last), Some(head)) = (self.last(space), changes.last().map(|change| change.seq)) else { return Ok(()) };
        if head <= last {
            Ok(())
        } else if prev == last {
            self.take(space, changes, head).await
        } else {
            self.pull(space).await
        }
    }

    async fn take(&self, space: &str, changes: &[Change], head: u64) -> Result<()> {
        let newest = changes.iter().map(|change| change.epoch).max().unwrap_or(0);
        if self.login.ring(space)?.epoch() < newest {
            self.refresh().await?;
        }
        let ring = self.login.ring(space)?;
        let mut touched = BTreeSet::new();
        for change in changes {
            let Ok(data) = ring.open(change.epoch, &["change", space, &change.doc], &change.data) else {
                self.tell(Event::Trouble { space: space.into(), what: Trouble::Unreadable });
                continue;
            };
            let cell = self.login.cell(space, &change.doc)?;
            let before = cell.loro.oplog_vv();
            match cell.loro.import(&data) {
                Ok(status) => {
                    let mut marks = cell.marks();
                    for (peer, (_, end)) in status.success.iter() {
                        marks.known.extend_to_include_end_id(loro::ID::new(*peer, *end));
                    }
                    if cell.loro.oplog_vv() != before {
                        touched.insert(change.doc.clone());
                    }
                }
                Err(_) => self.tell(Event::Trouble { space: space.into(), what: Trouble::Unreadable }),
            }
        }
        let spots: Vec<Spot> = touched.iter().map(|doc| (space.to_owned(), doc.clone())).collect();
        self.login.persist(&spots)?;
        self.set_last(space, head)?;
        for doc in touched {
            self.tell(Event::Changed { space: space.into(), doc });
        }
        Ok(())
    }

    pub async fn push(&self) -> Result<()> {
        self.login.persist(&[])?;
        let mut spaces: Vec<String> = self.login.dirty().iter().map(|(space, _)| space.clone()).collect();
        spaces.dedup();
        for space in spaces {
            if !self.login.may_edit(&space) {
                continue;
            }
            match self.push_space(&space).await {
                Err(Error::Refused(Fault::Epoch | Fault::Missing | Fault::Forbidden, _)) => {
                    self.refresh().await?;
                    if self.login.may_edit(&space) {
                        self.push_space(&space).await?;
                    }
                }
                Err(Error::Refused(Fault::Full, _)) => self.tell(Event::Trouble { space, what: Trouble::Full }),
                other => other?,
            }
        }
        self.login.tidy();
        Ok(())
    }

    async fn push_space(&self, space: &str) -> Result<()> {
        let mut skipped = BTreeSet::new();
        loop {
            let (mut drafts, mut sent, mut size) = (Vec::new(), Vec::new(), 0);
            let ring = self.login.ring(space)?;
            let docs: Vec<String> =
                self.login.dirty().iter().filter(|(own, doc)| own == space && !skipped.contains(doc)).map(|(_, doc)| doc.clone()).collect();
            for doc in docs {
                let cell = self.login.cell(space, &doc)?;
                let (upto, known) = (cell.loro.oplog_vv(), cell.marks().known.clone());
                let spot = (space.to_owned(), doc.clone());
                if upto == known {
                    self.login.settle(&spot)?;
                    self.login.persist(&[spot])?;
                    continue;
                }
                let data = cell.loro.export(ExportMode::updates(&known))?;
                if data.len() + 1024 > MOST_CHANGE {
                    match self.fold(space, &doc).await {
                        Err(Error::Refused(Fault::Large, _)) => {
                            self.tell(Event::Trouble { space: space.into(), what: Trouble::Large });
                            skipped.insert(doc);
                        }
                        done => done?,
                    }
                    continue;
                }
                size += data.len();
                drafts.push(Draft { epoch: ring.epoch(), data: ring.seal(&["change", space, &doc], &data)?, doc });
                sent.push(Sent { spot, upto });
                if size > BATCH || drafts.len() > 500 {
                    break;
                }
            }
            if drafts.is_empty() {
                return Ok(());
            }
            let pushed: Pushed = self.login.api.store(&format!("/spaces/{space}/changes"), &Push { drafts }).await?;
            self.done(space, sent, &pushed).await?;
            for weight in pushed.weights {
                if self.is_heavy(space, &weight)? {
                    match self.fold(space, &weight.doc).await {
                        Err(Error::Refused(Fault::Large | Fault::Full, _)) => {}
                        done => done?,
                    }
                }
            }
        }
    }

    async fn done(&self, space: &str, sent: Vec<Sent>, pushed: &Pushed) -> Result<()> {
        for Sent { spot, upto } in &sent {
            self.login.cell(&spot.0, &spot.1)?.marks().known.merge(upto);
            self.login.settle(spot)?;
        }
        self.login.persist(&sent.into_iter().map(|sent| sent.spot).collect::<Vec<_>>())?;
        if self.last(space) == Some(pushed.prev) { self.set_last(space, pushed.head) } else { self.pull(space).await }
    }

    fn is_heavy(&self, space: &str, weight: &Weight) -> Result<bool> {
        if weight.count > MANY {
            return Ok(true);
        }
        if weight.count < 20 || weight.bytes < HEAVY {
            return Ok(false);
        }
        let whole = self.login.cell(space, &weight.doc)?.loro.export(ExportMode::Snapshot)?;
        Ok(weight.bytes > 3 * whole.len() as u64)
    }

    async fn fold(&self, space: &str, doc: &str) -> Result<()> {
        self.pull(space).await?;
        let (Some(last), ring) = (self.last(space), self.login.ring(space)?) else { return Ok(()) };
        let cell = self.login.cell(space, doc)?;
        let upto = cell.loro.oplog_vv();
        let data = ring.seal(&["change", space, doc], &cell.loro.export(ExportMode::Snapshot)?)?;
        let fold = Fold { doc: doc.into(), upto: last, epoch: ring.epoch(), data };
        let pushed: Pushed = self.login.api.store(&format!("/spaces/{space}/fold"), &fold).await?;
        self.done(space, vec![Sent { spot: (space.into(), doc.into()), upto }], &pushed).await
    }

    pub fn note_peer(&self, peer: u64) {
        self.login.api.peer.store(peer, Ordering::Relaxed);
    }
}
