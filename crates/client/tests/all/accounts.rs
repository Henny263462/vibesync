use crate::host::{Host, PASSWORD, until};
use serde_json::json;
use vibesync::{AccountState, Error, Fault, Known, State};

fn refused<T>(done: Result<T, Error>, wanted: Fault) -> bool {
    done.err().and_then(|error| error.fault()) == Some(wanted)
}

#[tokio::test(flavor = "multi_thread")]
async fn the_admin_decides_who_gets_in() {
    let host = Host::start().await;
    let (guest, _) = host.device("guest");
    assert!(guest.about(&host.url).await.unwrap().setup);
    assert!(refused(guest.sign_up(host.sign_up("guest", "WRONG")).await, Fault::Code));
    let (_admin, _) = host.person("admin").await;
    let raw = host.raw("admin").await;
    let rules = |entry: &str| json!({ "name": "Test", "entry": entry, "limit": 1000 });
    raw.post("/admin/rules", rules("closed")).await;
    assert!(refused(guest.sign_up(host.sign_up("guest", "")).await, Fault::Closed));
    raw.post("/admin/rules", rules("invite")).await;
    assert!(refused(guest.sign_up(host.sign_up("guest", "")).await, Fault::Code));
    let ticket = raw.post("/admin/tickets", json!({ "uses": 1, "days": 1 })).await;
    let code = ticket["code"].as_str().unwrap();
    assert_eq!(guest.sign_up(host.sign_up("guest", &code.to_lowercase())).await.unwrap().state, AccountState::Active);
    assert!(refused(guest.sign_up(host.sign_up("other", code)).await, Fault::Code));
    raw.post("/admin/rules", rules("request")).await;
    assert_eq!(guest.sign_up(host.sign_up("dora", "")).await.unwrap().state, AccountState::Waiting);
    assert!(refused(guest.sign_in(&host.url, "dora@example.com", PASSWORD).await, Fault::State));
    let users = raw.get("/admin/users").await;
    assert_eq!((users[0]["email"].as_str(), users[0]["state"].as_str()), (Some("dora@example.com"), Some("waiting")));
    raw.post(&format!("/admin/users/{}", users[0]["id"]), json!({ "state": "active" })).await;
    guest.sign_in(&host.url, "dora@example.com", PASSWORD).await.unwrap();
    until(|| async { guest.state() == State::Live }).await;
    raw.post(&format!("/admin/users/{}", users[0]["id"]), json!({ "state": "blocked" })).await;
    until(|| async { guest.state() == State::SignedOut }).await;
    assert!(refused(guest.sign_up(host.sign_up("dora", "")).await, Fault::Taken));
    let own = users.as_array().unwrap().iter().find(|user| user["admin"] == true).unwrap()["id"].clone();
    assert_eq!(raw.send(&format!("/admin/users/{own}"), json!({ "admin": false })).await.1["error"], "last_admin");
}

#[tokio::test(flavor = "multi_thread")]
async fn passwords_change_and_the_rescue_key_opens_the_account() {
    let host = Host::start().await;
    let (pc, _) = host.device("anna");
    let rescue = pc.sign_up(host.sign_up("anna", &host.setup_code())).await.unwrap().rescue;
    assert!(refused(pc.sign_in(&host.url, "anna@example.com", "falsch").await, Fault::Login));
    assert!(refused(pc.sign_in(&host.url, "nobody@example.com", "falsch").await, Fault::Login));
    pc.sign_in(&host.url, "anna@example.com", PASSWORD).await.unwrap();
    let space = pc.make_space("Heft", "x").await.unwrap();
    let (laptop, _) = host.device("laptop");
    laptop.sign_in(&host.url, "anna@example.com", PASSWORD).await.unwrap();
    assert!(refused(pc.change_password(Known::Password("falsch".into()), "neues Passwort").await, Fault::Login));
    let newer = pc.change_password(Known::Password(PASSWORD.into()), "neues Passwort").await.unwrap();
    until(|| async { laptop.state() == State::SignedOut }).await;
    assert!(pc.me().is_some());
    assert!(refused(laptop.sign_in(&host.url, "anna@example.com", PASSWORD).await, Fault::Login));
    assert!(refused(laptop.rescue(&host.url, "anna@example.com", &rescue, "noch eins").await, Fault::Login));
    laptop.rescue(&host.url, "anna@example.com", &newer, "noch eins").await.unwrap();
    until(|| async { pc.state() == State::SignedOut }).await;
    laptop.sign_in(&host.url, "anna@example.com", "noch eins").await.unwrap();
    until(|| async { laptop.spaces().iter().any(|own| own.id == space && own.name == "Heft") }).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn apps_share_one_account() {
    let host = Host::start().await;
    let (note, _) = host.person("anna").await;
    let home = host.folder.path().join("tasks");
    let vault = host.folder.path().join("anna/account.bin");
    let setup = vibesync::Setup { app: "tasks".into(), device: "pc".into(), home, vault };
    let (tasks, _) = vibesync::Sync::open(setup).unwrap();
    assert_eq!(tasks.me().unwrap().email, "anna@example.com");
    until(|| async { tasks.state() == State::Live }).await;
    let space = note.make_space("Heft", "x").await.unwrap();
    let old = note.doc(&space, "page").unwrap();
    old.set_text("text", "vorher").unwrap();
    until(|| async { note.is_sent() }).await;
    note.sign_out().await.unwrap();
    until(|| async { tasks.state() == State::SignedOut && tasks.me().is_none() }).await;
    note.sign_in(&host.url, "anna@example.com", PASSWORD).await.unwrap();
    until(|| async { tasks.state() == State::Live }).await;
    assert!(matches!(old.set_text("text", "x"), Err(Error::SignedOut)));
    let again = note.doc(&space, "page").unwrap();
    assert_eq!(again.text("text"), "vorher");
    again.set_text("text", "nachher").unwrap();
    crate::host::see(&tasks, &space, "page", |text| text == "nachher").await;
}
