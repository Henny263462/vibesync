use crate::desk::Desk;
use crate::host::{Host, until};
use serde_json::json;
use vibesync::Role;
use vibesync_folder::Note;

#[tokio::test(flavor = "multi_thread")]
async fn a_viewer_changes_nothing_but_loses_nothing() {
    let host = Host::start().await;
    let (anna, ben, _) = Desk::two(&host, Role::Viewer).await;
    anna.put("A.md", "eins");
    anna.put("B.md", "zwei");
    until(|| async { ben.names().len() == 2 }).await;
    ben.put("A.md", "meins");
    ben.cut("B.md");
    ben.put("Eigenes.md", "nur hier");
    until(|| async { ben.names().len() == 4 }).await;
    assert_eq!((ben.read("A.md"), ben.read("A (conflict).md"), ben.read("B.md")), ("eins".into(), "meins".into(), "zwei".into()));
    anna.put("A.md", "eins und mehr");
    ben.has("A.md", "eins und mehr").await;
    assert_eq!(anna.names(), ["A.md", "B.md"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn hostile_paths_stay_outside() {
    let host = Host::start().await;
    let (anna, ben, space) = Desk::two(&host, Role::Editor).await;
    let index = ben.sync.doc(&space, "index").unwrap();
    let paths = ["../raus.md", "C:/raus.md", "a/../../raus.md", ".vibenote/x.md", "nul", "a\\b.md"];
    for (at, path) in paths.iter().enumerate() {
        let doc = ben.sync.doc(&space, &format!("böse {at}")).unwrap();
        doc.edit(|loro| loro.get_map("base").insert("kind", "Text")).unwrap();
        doc.set_text("text", "böse").unwrap();
        index.put("files", doc.id(), &json!({ "path": path, "kind": "text" })).unwrap();
    }
    ben.put("Gut.md", "gut");
    anna.has("Gut.md", "gut").await;
    let skipped = || anna.notes.lock().unwrap().iter().filter(|note| matches!(note, Note::Skipped { .. })).count();
    until(|| async { skipped() >= paths.len() }).await;
    assert_eq!(anna.names(), ["Gut.md"]);
    assert!(!host.folder.path().join("raus.md").exists() && !anna.root.join(".vibenote").exists());
}
