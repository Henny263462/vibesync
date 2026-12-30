use crate::host::{Host, see, until};
use vibesync::{Error, Fault, Role};

#[tokio::test(flavor = "multi_thread")]
async fn a_removed_person_gets_nothing_new() {
    let host = Host::start().await;
    let (anna, _) = host.person("anna").await;
    let (ben, _) = host.person("ben").await;
    let (cem, _) = host.person("cem").await;
    let space = anna.make_space("Heft", "vibenote/notebook").await.unwrap();
    let link = anna.share_link(&space, Role::Editor, 5, 7).await.unwrap();
    ben.join(&link).await.unwrap();
    cem.join(&link).await.unwrap();
    anna.doc(&space, "page").unwrap().set_text("text", "alle").unwrap();
    see(&ben, &space, "page", |text| text == "alle").await;
    see(&cem, &space, "page", |text| text == "alle").await;
    let old = ben.doc(&space, "page").unwrap();
    anna.remove_member(&space, ben.me().unwrap().id).await.unwrap();
    until(|| async { ben.spaces().is_empty() }).await;
    assert!(matches!(old.set_text("text", "doch"), Err(Error::ReadOnly)));
    cem.doc(&space, "page").unwrap().set_text("text", "nur zwei").unwrap();
    see(&anna, &space, "page", |text| text == "nur zwei").await;
    assert_eq!(old.text("text"), "alle");
    assert!(matches!(ben.join(&link).await, Err(Error::Refused(Fault::Code, _))));
    let epochs: i64 = host.db().query_row("SELECT MAX(epoch) FROM changes", [], |row| row.get(0)).unwrap();
    assert_eq!(epochs, 2);
    let fresh = anna.share_link(&space, Role::Viewer, 1, 7).await.unwrap();
    ben.join(&fresh).await.unwrap();
    see(&ben, &space, "page", |text| text == "nur zwei").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn people_are_invited_by_address_and_must_accept() {
    let host = Host::start().await;
    let (anna, _) = host.person("anna").await;
    let (ben, _) = host.person("ben").await;
    let space = anna.make_space("Heft", "vibenote/notebook").await.unwrap();
    anna.doc(&space, "page").unwrap().set_text("text", "hallo").unwrap();
    let found = anna.find_person("BEN@example.com ").await.unwrap();
    assert_eq!(Some(found.fingerprint.clone()), ben.fingerprint());
    anna.add_member(&space, &found, Role::Viewer).await.unwrap();
    until(|| async { ben.spaces().len() == 1 }).await;
    assert!(!ben.spaces()[0].accepted && ben.spaces()[0].name == "Heft" && ben.spaces()[0].owner == "anna@example.com");
    assert!(ben.doc(&space, "page").unwrap().text("text").is_empty());
    ben.accept_space(&space).await.unwrap();
    see(&ben, &space, "page", |text| text == "hallo").await;
    assert!(matches!(ben.doc(&space, "page").unwrap().set_text("text", "x"), Err(Error::ReadOnly)));
    anna.set_role(&space, found.id, Role::Editor).await.unwrap();
    until(|| async { ben.doc(&space, "page").unwrap().may_edit() }).await;
    ben.doc(&space, "page").unwrap().set_text("text", "hallo Anna").unwrap();
    see(&anna, &space, "page", |text| text == "hallo Anna").await;
    anna.rename_space(&space, "Buch").await.unwrap();
    until(|| async { ben.spaces()[0].name == "Buch" }).await;
    assert_eq!(anna.members(&space).await.unwrap().len(), 2);
    ben.leave_space(&space).await.unwrap();
    assert!(ben.spaces().is_empty());
    assert!(matches!(anna.leave_space(&space).await, Err(Error::Refused(Fault::Forbidden, _))));
    anna.remove_space(&space).await.unwrap();
    assert!(anna.spaces().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_server_sees_no_names_and_no_text() {
    let host = Host::start().await;
    let (anna, _) = host.person("anna").await;
    let space = anna.make_space("Geheimname", "vibenote/notebook").await.unwrap();
    anna.doc(&space, "page").unwrap().set_text("text", "Geheimtext im Heft").unwrap();
    anna.put_file(&space, b"Geheimdatei mit Inhalt".to_vec()).await.unwrap();
    until(|| async { anna.is_sent() }).await;
    let mut folders = vec![host.data()];
    let mut seen = 0;
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            if entry.path().is_dir() {
                folders.push(entry.path());
                continue;
            }
            let data = std::fs::read(entry.path()).unwrap_or_default();
            seen += data.len();
            for word in ["Geheim", "vibenote/notebook", crate::host::PASSWORD] {
                assert!(!data.windows(word.len()).any(|part| part == word.as_bytes()), "{word} in {:?}", entry.path());
            }
        }
    }
    assert!(seen > 10_000);
}
