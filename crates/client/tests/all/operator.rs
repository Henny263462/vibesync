use crate::host::{Host, PASSWORD, see, until};
use rusqlite::Connection;
use vibesync::{Event, Events, Role, Sync, Trouble};
use vibesync_keys::{Grant, Person};
use vibesync_talk::space::Label;

fn public(db: &Connection, sync: &Sync) -> Vec<u8> {
    db.query_row("SELECT public FROM users WHERE id = ?1", [sync.me().unwrap().id], |row| row.get(0)).unwrap()
}

fn invent(db: &Connection, person: &Person) -> i64 {
    let sql = "INSERT INTO users (email, name, lang, state, made, salt, memory, rounds, auth, public, secret, rescue, rescue_proof)
        SELECT 'eve@example.com', name, lang, state, made, salt, memory, rounds, auth, ?1, secret, rescue, rescue_proof FROM users LIMIT 1 RETURNING id";
    db.query_row(sql, [person.public().to_vec()], |row| row.get(0)).unwrap()
}

fn slip_in(db: &Connection, eve: &Person, id: i64, victim: &Sync, space: &str) {
    let grant = Grant::fresh(eve).unwrap().grown().unwrap();
    let seat = grant.seat(eve, &public(db, victim), space).unwrap();
    let label = Label { name: "Heft".into(), kind: "x".into() }.seal(&grant.ring, space).unwrap();
    let user = victim.me().unwrap().id;
    db.execute("UPDATE members SET ring = ?1, giver = ?2 WHERE user = ?3 AND space = ?4", (&seat.ring[..], id, user, space)).unwrap();
    db.execute("UPDATE spaces SET epoch = 2, label = ?1 WHERE id = ?2", (&label[..], space)).unwrap();
    db.execute("UPDATE settings SET value = '\"another life\"' WHERE name = 'life'", []).unwrap();
}

async fn is_warned(events: &mut Events<Event>) {
    let warned = async { while !matches!(events.recv().await, Some(Event::Trouble { what: Trouble::Keys, .. })) {} };
    tokio::time::timeout(std::time::Duration::from_secs(10), warned).await.unwrap();
}

fn written(db: &Connection) -> i64 {
    db.query_row("SELECT COUNT(*) FROM changes WHERE epoch > 1", [], |row| row.get(0)).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_forged_key_is_never_used() {
    let mut host = Host::start().await;
    let (anna, _) = host.person("anna").await;
    let (ben, _) = host.person("ben").await;
    let space = anna.make_space("Heft", "x").await.unwrap();
    ben.join(&anna.share_link(&space, Role::Editor, 1, 1).await.unwrap()).await.unwrap();
    anna.doc(&space, "page").unwrap().set_text("text", "geheim").unwrap();
    see(&ben, &space, "page", |text| text == "geheim").await;
    until(|| async { anna.is_sent() && ben.is_sent() }).await;
    drop((anna, ben));
    host.stop().await;
    let eve = Person::fresh().unwrap();
    let (db, names) = (host.db(), ["anna", "ben"]);
    let id = invent(&db, &eve);
    for name in names {
        let (sync, _) = host.device(name);
        slip_in(&db, &eve, id, &sync, &space);
    }
    host.again().await;
    for name in names {
        let (sync, mut events) = host.device(name);
        is_warned(&mut events).await;
        sync.doc(&space, "page").unwrap().set_text("text", "noch geheimer").unwrap();
        is_warned(&mut events).await;
        assert_eq!(sync.doc(&space, "page").unwrap().text("text"), "noch geheimer");
        sync.save().unwrap();
        drop(sync);
        let (_again, mut events) = host.device(name);
        is_warned(&mut events).await;
    }
    assert_eq!(written(&db), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_invented_member_gets_no_key() {
    let host = Host::start().await;
    let (anna, _) = host.person("anna").await;
    let (ben, _) = host.person("ben").await;
    let (cem, _) = host.person("cem").await;
    let space = anna.make_space("Heft", "x").await.unwrap();
    let link = anna.share_link(&space, Role::Editor, 5, 1).await.unwrap();
    ben.join(&link).await.unwrap();
    let contact = anna.find_person("cem@example.com").await.unwrap();
    anna.add_member(&space, &contact, Role::Editor).await.unwrap();
    let (db, eve) = (host.db(), Person::fresh().unwrap());
    let id = invent(&db, &eve);
    db.execute("INSERT INTO members SELECT space, ?1, role, ring, giver, vouch, 1 FROM members WHERE role != 'owner' LIMIT 1", [id]).unwrap();
    anna.remove_member(&space, ben.me().unwrap().id).await.unwrap();
    let left: i64 = db.query_row("SELECT COUNT(*) FROM members WHERE user = ?1", [id], |row| row.get(0)).unwrap();
    assert_eq!((left, anna.members(&space).await.unwrap().len()), (0, 2));
    cem.accept_space(&space).await.unwrap();
    anna.doc(&space, "page").unwrap().set_text("text", "ohne Ben").unwrap();
    see(&cem, &space, "page", |text| text == "ohne Ben").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_backup_from_before_a_new_key_heals() {
    let mut host = Host::start().await;
    let (anna, _) = host.person("anna").await;
    let (ben, _) = host.person("ben").await;
    let (cem, _) = host.person("cem").await;
    let space = anna.make_space("Heft", "x").await.unwrap();
    let link = anna.share_link(&space, Role::Editor, 5, 1).await.unwrap();
    ben.join(&link).await.unwrap();
    cem.join(&link).await.unwrap();
    let raw = host.raw("anna").await;
    raw.post("/admin/backups", serde_json::json!(null)).await;
    let name = raw.get("/admin/backups").await[0]["name"].as_str().unwrap().to_owned();
    let gone = ben.me().unwrap().id;
    anna.remove_member(&space, gone).await.unwrap();
    anna.doc(&space, "page").unwrap().set_text("text", "nach Ben").unwrap();
    see(&cem, &space, "page", |text| text == "nach Ben").await;
    drop((anna, cem));
    host.stop().await;
    host.restore(&name);
    host.again().await;
    let (cem, _) = host.device("cem");
    cem.doc(&space, "page").unwrap().set_text("text", "nach Ben und Cem").unwrap();
    let (anna, _) = host.device("anna");
    see(&anna, &space, "page", |text| text == "nach Ben und Cem").await;
    let still: i64 = host.db().query_row("SELECT COUNT(*) FROM members WHERE user = ?1", [gone], |row| row.get(0)).unwrap();
    assert_eq!(still, 0);
    let (tablet, _) = host.device("tablet");
    tablet.sign_in(&host.url, "anna@example.com", PASSWORD).await.unwrap();
    see(&tablet, &space, "page", |text| text == "nach Ben und Cem").await;
}
