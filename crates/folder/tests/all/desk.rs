use crate::host::{Host, PASSWORD, until};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use vibesync::{Role, Sync};
use vibesync_folder::{Mirror, Note, Options};

pub struct Desk {
    pub sync: Sync,
    pub root: PathBuf,
    pub mirror: Arc<Mirror>,
    pub notes: Arc<Mutex<Vec<Note>>>,
}

impl Desk {
    pub fn on(host: &Host, sync: Sync, mut events: vibesync::Events<vibesync::Event>, name: &str, space: &str) -> Self {
        let root = host.folder.path().join(format!("{name}-book"));
        std::fs::create_dir_all(&root).unwrap();
        let notes: Arc<Mutex<Vec<Note>>> = Arc::default();
        let own = notes.clone();
        let options = Options::new(space, &root, host.folder.path().join(format!("{name}-memory.json")));
        let mirror = Arc::new(Mirror::start(sync.clone(), options, move |note| own.lock().unwrap().push(note)).unwrap());
        let ear = Arc::downgrade(&mirror);
        tokio::spawn(async move {
            while let (Some(event), Some(mirror)) = (events.recv().await, ear.upgrade()) {
                mirror.hear(&event);
            }
        });
        Self { sync, root, mirror, notes }
    }

    pub async fn two(host: &Host, role: Role) -> (Self, Self, String) {
        let (anna, one) = host.person("anna").await;
        let (ben, two) = host.person("ben").await;
        let space = anna.make_space("Heft", "vibenote/notebook").await.unwrap();
        ben.join(&anna.share_link(&space, role, 1, 7).await.unwrap()).await.unwrap();
        (Self::on(host, anna, one, "anna", &space), Self::on(host, ben, two, "ben", &space), space)
    }

    pub async fn again(host: &Host, name: &str, space: &str) -> Self {
        let (sync, events) = host.device(name);
        if sync.me().is_none() {
            sync.sign_in(&host.url, "anna@example.com", PASSWORD).await.unwrap();
        }
        Self::on(host, sync, events, name, space)
    }

    pub fn put(&self, path: &str, text: impl AsRef<[u8]>) {
        let full = self.root.join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, text).unwrap();
        self.mirror.nudge();
    }

    pub fn cut(&self, path: &str) {
        std::fs::remove_file(self.root.join(path)).unwrap();
        self.mirror.nudge();
    }

    pub fn read(&self, path: &str) -> String {
        std::fs::read(self.root.join(path)).map(|data| String::from_utf8_lossy(&data).into_owned()).unwrap_or_default()
    }

    pub fn all(&self) -> BTreeMap<String, Vec<u8>> {
        let (mut folders, mut out) = (vec![self.root.clone()], BTreeMap::new());
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
                let path = entry.path();
                if entry.file_name().to_string_lossy().starts_with('.') {
                    continue;
                }
                if path.is_dir() {
                    folders.push(path);
                } else {
                    let name = path.strip_prefix(&self.root).unwrap().to_string_lossy().replace('\\', "/");
                    out.insert(name, std::fs::read(path).unwrap_or_default());
                }
            }
        }
        out
    }

    pub fn names(&self) -> Vec<String> {
        self.all().into_keys().collect()
    }

    pub async fn has(&self, path: &str, text: &str) {
        for _ in 0..1500 {
            if self.read(path) == text {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        panic!("{path} is {:?}, all: {:?}, notes: {:?}", self.read(path), self.names(), self.notes.lock().unwrap());
    }

    pub async fn alike(&self, other: &Self, check: impl Fn(&BTreeMap<String, Vec<u8>>) -> bool) {
        for _ in 0..1500 {
            let all = self.all();
            if check(&all) && all == other.all() {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        let show = |desk: &Self| {
            desk.all()
                .into_iter()
                .map(|(name, data)| format!("{name}: {}", String::from_utf8_lossy(&data[..data.len().min(300)])))
                .collect::<Vec<_>>()
        };
        panic!("{:#?}\n{:#?}\n{:?}", show(self), show(other), self.notes.lock().unwrap());
    }

    pub async fn sent(&self) {
        until(|| async { self.sync.is_sent() }).await;
    }
}
