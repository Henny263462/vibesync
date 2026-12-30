use reqwest::{Client, Method, StatusCode};
use serde_json::{Value, json};
use std::panic::Location;
use std::path::PathBuf;
use std::time::Duration;
use tempfile::TempDir;
use tokio::runtime::Runtime;
use vibesync::{AccountState, Events, Setup, SignUp, Sync};
use vibesync_server::{Config, serve};

pub const PASSWORD: &str = "richtig langes Passwort";

pub struct Host {
    pub url: String,
    pub folder: TempDir,
    server: Option<Runtime>,
}

pub struct Raw {
    web: Client,
    url: String,
    pub token: String,
}

impl Host {
    pub async fn start() -> Self {
        let _ = tracing_subscriber::fmt().with_env_filter("vibesync=debug,warn").with_writer(std::io::stderr).try_init();
        let folder = tempfile::tempdir().unwrap();
        let (url, server) = run(folder.path().join("server"), "127.0.0.1:0").await;
        Self { url, folder, server: Some(server) }
    }

    pub async fn stop(&mut self) {
        let server = self.server.take().unwrap();
        tokio::task::spawn_blocking(move || server.shutdown_timeout(Duration::from_secs(2))).await.unwrap();
    }

    pub async fn again(&mut self) {
        let address = self.url.trim_start_matches("http://").to_owned();
        self.server = Some(run(self.data(), &address).await.1);
    }

    pub fn restore(&self, backup: &str) {
        for tail in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(self.data().join(format!("vibesync.db{tail}")));
        }
        std::fs::copy(self.data().join("backups").join(backup), self.data().join("vibesync.db")).unwrap();
    }

    pub fn data(&self) -> PathBuf {
        self.folder.path().join("server")
    }

    pub fn db(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.data().join("vibesync.db")).unwrap()
    }

    pub fn device(&self, name: &str) -> (Sync, Events<vibesync::Event>) {
        let home = self.folder.path().join(name);
        let setup = Setup { app: "test".into(), device: name.into(), vault: home.join("account.bin"), home };
        Sync::open(setup).unwrap()
    }

    pub fn setup_code(&self) -> String {
        let text: String = self.db().query_row("SELECT value FROM settings WHERE name = 'setup'", [], |row| row.get(0)).unwrap();
        text.trim_matches('"').to_owned()
    }

    pub fn sign_up(&self, name: &str, code: &str) -> SignUp {
        SignUp {
            server: self.url.clone(),
            email: format!("{name}@example.com"),
            name: name.into(),
            password: PASSWORD.into(),
            lang: "de".into(),
            code: code.into(),
        }
    }

    pub async fn person(&self, name: &str) -> (Sync, Events<vibesync::Event>) {
        let (sync, events) = self.device(name);
        let code = if self.is_empty() { self.setup_code() } else { String::new() };
        let done = sync.sign_up(self.sign_up(name, &code)).await.unwrap();
        assert_eq!(done.state, AccountState::Active);
        sync.sign_in(&self.url, &format!("{name}@example.com"), PASSWORD).await.unwrap();
        if !code.is_empty() {
            self.raw(name).await.post("/admin/rules", json!({ "name": "Test", "entry": "open", "confirm": true, "limit": 1 << 30 })).await;
        }
        (sync, events)
    }

    fn is_empty(&self) -> bool {
        self.db().query_row("SELECT COUNT(*) = 0 FROM users", [], |row| row.get(0)).unwrap()
    }

    pub async fn raw(&self, name: &str) -> Raw {
        let mut raw = Raw { web: Client::new(), url: self.url.clone(), token: String::new() };
        let email = format!("{name}@example.com");
        let kdf = raw.post("/start", json!({ "email": email })).await;
        let keys = vibesync_keys::stretch(PASSWORD, &serde_json::from_value(kdf).unwrap()).unwrap();
        let auth = vibesync_keys::Bytes(keys.auth.bytes().to_vec());
        let session = raw.post("/login", json!({ "email": email, "auth": auth })).await;
        raw.token = session["token"].as_str().unwrap().to_owned();
        raw
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        if let Some(server) = self.server.take() {
            server.shutdown_background();
        }
    }
}

async fn run(data: PathBuf, address: &str) -> (String, Runtime) {
    let server = Runtime::new().unwrap();
    let address = address.to_owned();
    let listener = server.spawn(async move { tokio::net::TcpListener::bind(address).await.unwrap() }).await.unwrap();
    let listen = listener.local_addr().unwrap();
    let config = Config { data, listen, trust: None };
    server.spawn(async move { serve(listener, config).await.unwrap() });
    let url = format!("http://{listen}");
    until(|| async { reqwest::get(format!("{url}/api/about")).await.is_ok_and(|answer| answer.status().is_success()) }).await;
    (url, server)
}

impl Raw {
    pub async fn call(&self, method: Method, path: &str, body: Vec<u8>) -> (StatusCode, Vec<u8>) {
        let is_huge = body.len() > 4 << 20;
        let request = self.web.request(method, format!("{}/api{path}", self.url)).bearer_auth(&self.token).body(body);
        let answer = match request.send().await {
            Err(_) if is_huge => return (StatusCode::PAYLOAD_TOO_LARGE, Vec::new()),
            answer => answer.unwrap(),
        };
        (answer.status(), answer.bytes().await.unwrap().to_vec())
    }

    pub async fn send(&self, path: &str, body: Value) -> (StatusCode, Value) {
        let (status, data) = self.call(Method::POST, path, body.to_string().into_bytes()).await;
        (status, serde_json::from_slice(&data).unwrap_or_default())
    }

    pub async fn post(&self, path: &str, body: Value) -> Value {
        let (status, value) = self.send(path, body).await;
        assert!(status.is_success(), "{path}: {status} {value}");
        value
    }

    pub async fn get(&self, path: &str) -> Value {
        let (status, data) = self.call(Method::GET, path, Vec::new()).await;
        assert!(status.is_success(), "{path}: {status}");
        serde_json::from_slice(&data).unwrap()
    }
}

#[track_caller]
pub fn until<F: Future<Output = bool>>(check: impl Fn() -> F) -> impl Future<Output = ()> {
    wait(check, Location::caller())
}

async fn wait<F: Future<Output = bool>>(check: impl Fn() -> F, place: &Location<'_>) {
    for _ in 0..4000 {
        if check().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("nothing happened within forty seconds at {place}");
}

#[track_caller]
pub fn see(sync: &Sync, space: &str, doc: &str, wanted: impl Fn(&str) -> bool) -> impl Future<Output = ()> {
    let place = Location::caller();
    async move { wait(|| async { sync.doc(space, doc).is_ok_and(|doc| wanted(&doc.text("text"))) }, place).await }
}
