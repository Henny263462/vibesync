use crate::shared::App;
use axum::body::Bytes;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use tokio::sync::mpsc::{Sender, channel};
use vibesync_talk::live::Down;
use vibesync_talk::pack;

const WAITING: usize = 256;

pub struct Line {
    pub user: i64,
    pub device: i64,
    out: Sender<Bytes>,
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

    pub fn join(&self, user: i64, device: i64) -> (u64, tokio::sync::mpsc::Receiver<Bytes>) {
        let (out, incoming) = channel(WAITING);
        let peer = self.last.fetch_add(1, Ordering::Relaxed) + 1;
        self.lines().insert(peer, Line { user, device, out });
        (peer, incoming)
    }

    pub fn count(&self, user: i64) -> usize {
        self.lines().values().filter(|line| line.user == user).count()
    }

    pub fn online(&self) -> usize {
        self.lines().values().map(|line| line.user).collect::<HashSet<_>>().len()
    }

    pub fn send(&self, users: &[i64], except: Option<u64>, down: &Down) {
        let data = Bytes::from(pack(down));
        self.lines().retain(|peer, line| Some(*peer) == except || !users.contains(&line.user) || line.out.try_send(data.clone()).is_ok());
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
