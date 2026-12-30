use crate::shared::App;
use axum::body::Bytes;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc::{Receiver, Sender, channel};
use vibesync_talk::live::Down;
use vibesync_talk::pack;

const WAITING: usize = 256;
const HEAVY: usize = 8 * 1024 * 1024;
const LARGE: usize = 256 * 1024;

pub struct Line {
    pub user: i64,
    pub device: i64,
    out: Sender<Bytes>,
    load: Arc<AtomicUsize>,
}

impl Line {
    fn take(&self, data: Bytes) -> bool {
        let size = data.len();
        self.load.fetch_add(size, Ordering::Relaxed) + size <= HEAVY && self.out.try_send(data).is_ok()
    }
}

#[derive(Default)]
pub struct Hub {
    lines: Mutex<HashMap<u64, Line>>,
    last: AtomicU64,
}

impl Hub {
    fn lines(&self) -> std::sync::MutexGuard<'_, HashMap<u64, Line>> {
        self.lines.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    pub fn join(&self, user: i64, device: i64) -> (u64, Receiver<Bytes>, Arc<AtomicUsize>) {
        let (out, incoming) = channel(WAITING);
        let load = Arc::new(AtomicUsize::new(0));
        let peer = self.last.fetch_add(1, Ordering::Relaxed) + 1;
        self.lines().insert(peer, Line { user, device, out, load: load.clone() });
        (peer, incoming, load)
    }

    pub fn count(&self, user: i64) -> usize {
        self.lines().values().filter(|line| line.user == user).count()
    }

    pub fn online(&self) -> usize {
        self.lines().values().map(|line| line.user).collect::<HashSet<_>>().len()
    }

    pub fn send(&self, users: &[i64], except: Option<u64>, down: &Down) {
        let mut data = Bytes::from(pack(down));
        if data.len() > LARGE {
            data = pack(&Down::Spaces {}).into();
        }
        self.lines().retain(|peer, line| Some(*peer) == except || !users.contains(&line.user) || line.take(data.clone()));
    }

    pub fn spaces_changed(&self, users: &[i64]) {
        self.send(users, None, &Down::Spaces {});
    }

    pub async fn leave(&self, app: &App, peer: u64, said: HashSet<String>) {
        self.lines().remove(&peer);
        for space in said {
            if let Ok(users) = app.db.run(move |db| crate::members::ids(db, &space)).await {
                self.send(&users, None, &Down::Gone { peer });
            }
        }
    }

    pub fn recheck(&self, app: &App, user: i64) {
        let app = app.clone();
        tokio::spawn(async move {
            let still = app.db.run(move |db| {
                let mut seek = db.prepare("SELECT d.id FROM devices d JOIN users u ON u.id = d.user WHERE u.id = ?1 AND u.state = 'active'")?;
                Ok(seek.query_map([user], |row| row.get::<_, i64>(0))?.collect::<rusqlite::Result<HashSet<_>>>()?)
            });
            if let Ok(still) = still.await {
                app.hub.lines().retain(|_, line| line.user != user || still.contains(&line.device));
            }
        });
    }
}
