use crate::host::{Host, PASSWORD, see, until};
use vibesync::{Role, State, doc_id};

#[tokio::test(flavor = "multi_thread")]
async fn work_without_a_server_arrives_later() {
    let mut host = Host::start().await;
    let (pc, _) = host.person("anna").await;
    let space = pc.make_space("Heft", "vibenote/notebook").await.unwrap();
    pc.doc(&space, "page").unwrap().set_text("text", "Mitte").unwrap();
    let (laptop, _) = host.device("laptop");
    laptop.sign_in(&host.url, "anna@example.com", PASSWORD).await.unwrap();
    see(&laptop, &space, "page", |text| text == "Mitte").await;
    host.stop().await;
    pc.doc(&space, "page").unwrap().set_text("text", "Anfang Mitte").unwrap();
    laptop.doc(&space, "page").unwrap().set_text("text", "Mitte Ende").unwrap();
    laptop.save().unwrap();
    drop(laptop);
    host.again().await;
    let (laptop, _) = host.device("laptop");
    assert_eq!(laptop.doc(&space, "page").unwrap().text("text"), "Mitte Ende");
    see(&laptop, &space, "page", |text| text == "Anfang Mitte Ende").await;
    see(&pc, &space, "page", |text| text == "Anfang Mitte Ende").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_long_history_is_folded_and_complete() {
    let host = Host::start().await;
    let (pc, _) = host.person("anna").await;
    let space = pc.make_space("Heft", "vibenote/notebook").await.unwrap();
    until(|| async { pc.state() == State::Live }).await;
    let page = pc.doc(&space, "page").unwrap();
    let count = || -> u64 { host.db().query_row("SELECT COUNT(*) FROM changes", [], |row| row.get(0)).unwrap() };
    let db = host.db();
    page.set_text("text", "0").unwrap();
    until(|| async { pc.is_sent() }).await;
    db.execute_batch(
        "WITH RECURSIVE n(i) AS (SELECT 2 UNION ALL SELECT i + 1 FROM n WHERE i < 301)
        INSERT INTO changes SELECT space, i, doc, epoch, data FROM changes, n WHERE seq = 1;
        UPDATE spaces SET head = 301;",
    )
    .unwrap();
    page.set_text("text", "0 und 1").unwrap();
    until(|| async { count() < 5 }).await;
    page.set_text("text", "0 und 1 und 2").unwrap();
    let (laptop, _) = host.device("laptop");
    laptop.sign_in(&host.url, "anna@example.com", PASSWORD).await.unwrap();
    see(&laptop, &space, "page", |text| text == "0 und 1 und 2").await;
    let (size, real): (i64, i64) =
        db.query_row("SELECT size, (SELECT SUM(LENGTH(data)) FROM changes) FROM spaces", [], |row| Ok((row.get(0)?, row.get(1)?))).unwrap();
    assert!(size <= real, "{size} {real}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_lost_data_gets_it_back() {
    let mut host = Host::start().await;
    let (pc, _) = host.person("anna").await;
    let space = pc.make_space("Heft", "vibenote/notebook").await.unwrap();
    for page in 0..5 {
        pc.doc(&space, &format!("page {page}")).unwrap().set_text("text", &format!("Seite {page}")).unwrap();
    }
    until(|| async { pc.is_sent() }).await;
    host.stop().await;
    host.db().execute_batch("DELETE FROM changes; UPDATE spaces SET head = 0, size = 0;").unwrap();
    host.again().await;
    let (laptop, _) = host.device("laptop");
    laptop.sign_in(&host.url, "anna@example.com", PASSWORD).await.unwrap();
    see(&laptop, &space, "page 4", |text| text == "Seite 4").await;
    assert!(pc.docs(&space).unwrap().contains(&doc_id(&space, "page 0")));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restored_backup_catches_up_from_the_devices() {
    let mut host = Host::start().await;
    let (pc, _) = host.person("anna").await;
    let space = pc.make_space("Heft", "vibenote/notebook").await.unwrap();
    let page = pc.doc(&space, "page").unwrap();
    page.set_text("text", "alt").unwrap();
    until(|| async { pc.is_sent() }).await;
    let (tablet, _) = host.device("tablet");
    tablet.sign_in(&host.url, "anna@example.com", PASSWORD).await.unwrap();
    see(&tablet, &space, "page", |text| text == "alt").await;
    let raw = host.raw("anna").await;
    raw.post("/admin/backups", serde_json::json!(null)).await;
    let name = raw.get("/admin/backups").await[0]["name"].as_str().unwrap().to_owned();
    drop(tablet);
    page.set_text("text", "alt und neu").unwrap();
    until(|| async { pc.is_sent() }).await;
    drop(page);
    drop(pc);
    host.stop().await;
    for tail in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(host.data().join(format!("vibesync.db{tail}")));
    }
    std::fs::copy(host.data().join("backups").join(name), host.data().join("vibesync.db")).unwrap();
    host.again().await;
    let (tablet, _) = host.device("tablet");
    for step in 0..5 {
        tablet.doc(&space, "other").unwrap().set_text("text", &format!("Schritt {step}")).unwrap();
        until(|| async { tablet.is_sent() }).await;
    }
    let (pc, _) = host.device("anna");
    see(&pc, &space, "other", |text| text == "Schritt 4").await;
    see(&tablet, &space, "page", |text| text == "alt und neu").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_huge_page_and_large_files_get_through() {
    let host = Host::start().await;
    let (anna, _) = host.person("anna").await;
    let (ben, _) = host.person("ben").await;
    let space = anna.make_space("Heft", "vibenote/notebook").await.unwrap();
    ben.join(&anna.share_link(&space, Role::Viewer, 1, 7).await.unwrap()).await.unwrap();
    let mut seed = 7_u64;
    let mut noise = || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) as u8
    };
    let long: String = (0..6 << 20).map(|_| char::from(b' ' + noise() % 90)).collect();
    anna.doc(&space, "page").unwrap().edit(|loro| loro.get_text("text").insert(0, &long)).unwrap();
    see(&ben, &space, "page", |text| text == long).await;
    let picture: Vec<u8> = (0..9 << 20).map(|_| noise()).collect();
    let stored = anna.put_file(&space, picture.clone()).await.unwrap();
    assert_eq!((stored.parts.len(), ben.get_file(&space, &stored).await.unwrap() == picture), (3, true));
    let asked = [stored.parts.clone(), vec!["0".repeat(32)]].concat();
    assert_eq!(ben.missing_files(&space, asked).await.unwrap(), ["0".repeat(32)]);
    let mut mixed = stored.clone();
    mixed.parts.swap(0, 1);
    assert!(ben.get_file(&space, &mixed).await.is_err());
    assert_eq!(anna.put_file(&space, Vec::new()).await.unwrap().parts.len(), 0);
}
