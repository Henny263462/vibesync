use crate::desk::Desk;
use crate::host::{Host, until};
use vibesync::Role;
use vibesync_folder::{Note, ink};

const LONG: &str = "# Kurven\n\nErster Absatz.\n\nZweiter Absatz.\n";

#[tokio::test(flavor = "multi_thread")]
async fn a_notebook_appears_on_the_other_computer() {
    let host = Host::start().await;
    let (anna, ben, _) = Desk::two(&host, Role::Editor).await;
    let picture: Vec<u8> = (0..300_000_u32).map(|at| (at * 7 % 251) as u8).collect();
    anna.put("notebook.json", "{\n  \"name\": \"Schule\",\n  \"order\": [\n    \"Mathe\"\n  ]\n}\n");
    anna.put("Mathe/Kurven.md", LONG);
    anna.put("Mathe/Leer.md", "");
    anna.put("Mathe/Attachments/Bild.png", &picture);
    anna.put(".vibenote/privat.json", "{}");
    ben.has("Mathe/Kurven.md", LONG).await;
    until(|| async { ben.all().get("Mathe/Attachments/Bild.png") == Some(&picture) && ben.names().len() == 4 }).await;
    anna.put("Mathe/Kurven.md", LONG.replace("Erster", "Der erste"));
    ben.has("Mathe/Kurven.md", &LONG.replace("Erster", "Der erste")).await;
    std::fs::rename(ben.root.join("Mathe"), ben.root.join("Analysis")).unwrap();
    ben.mirror.nudge();
    anna.alike(&ben, |all| all.contains_key("Analysis/Attachments/Bild.png") && all.len() == 4).await;
    assert!(!anna.root.join("Mathe").exists());
    assert_eq!(host.db().query_row("SELECT COUNT(*) FROM blobs", [], |row| row.get::<_, i64>(0)).unwrap(), 1);
    ben.cut("Analysis/Attachments/Bild.png");
    ben.cut("Analysis/Leer.md");
    anna.alike(&ben, |all| all.len() == 2).await;
    anna.put("Analysis/Leer.md", "wieder da");
    ben.has("Analysis/Leer.md", "wieder da").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn both_write_while_apart() {
    let mut host = Host::start().await;
    let (anna, ben, _) = Desk::two(&host, Role::Editor).await;
    anna.put("Kurven.md", LONG);
    anna.put("Weg.md", "wird anders");
    anna.put("Bild.png", [0, 1, 2]);
    anna.put("section.json", r##"{ "color": "#fff", "pages": [{ "dir": "Kurven.md", "level": 0 }] }"##);
    ben.has("Kurven.md", LONG).await;
    until(|| async { ben.names().len() == 4 }).await;
    anna.sent().await;
    ben.sent().await;
    host.stop().await;
    anna.put("Kurven.md", LONG.replace("Erster Absatz.", "Erster Absatz von Anna."));
    ben.put("Kurven.md", LONG.replace("Zweiter Absatz.", "Zweiter Absatz von Ben."));
    anna.put("Neu.md", "von Anna");
    ben.put("neu.md", "von Ben");
    anna.put("Gleich.md", "dasselbe");
    ben.put("Gleich.md", "dasselbe");
    anna.cut("Weg.md");
    ben.put("Weg.md", "wird doch gebraucht");
    anna.put("section.json", r##"{ "color": "#000", "pages": [{ "dir": "Neu.md", "level": 0 }, { "dir": "Kurven.md", "level": 0 }] }"##);
    ben.put("section.json", r##"{ "color": "#fff", "pages": [{ "dir": "Kurven.md", "level": 2 }], "icon": "x" }"##);
    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
    host.again().await;
    let wanted = LONG.replace("Erster Absatz.", "Erster Absatz von Anna.").replace("Zweiter Absatz.", "Zweiter Absatz von Ben.");
    anna.alike(&ben, |all| all.get("Kurven.md").is_some_and(|text| *text == wanted.as_bytes()) && all.len() == 7).await;
    let all = anna.all();
    let mut news: Vec<_> = all.iter().filter(|(name, _)| name.to_lowercase().starts_with("neu")).map(|(_, text)| text.clone()).collect();
    news.sort();
    assert_eq!(news, [b"von Anna".to_vec(), b"von Ben".to_vec()]);
    assert_eq!(anna.read("Weg.md"), "wird doch gebraucht");
    let section: serde_json::Value = serde_json::from_str(&anna.read("section.json")).unwrap();
    assert_eq!((section["color"].as_str(), section["icon"].as_str()), (Some("#000"), Some("x")));
    assert_eq!(section["pages"], serde_json::json!([{ "dir": "Neu.md", "level": 0 }, { "dir": "Kurven.md", "level": 2 }]));
}

#[tokio::test(flavor = "multi_thread")]
async fn two_new_pictures_are_both_kept() {
    let mut host = Host::start().await;
    let (anna, ben, _) = Desk::two(&host, Role::Editor).await;
    anna.put("Bild.png", [0, 1, 2]);
    until(|| async { ben.names().len() == 1 }).await;
    anna.sent().await;
    ben.sent().await;
    host.stop().await;
    anna.put("Bild.png", [255, 7]);
    ben.put("Bild.png", [255, 9]);
    tokio::time::sleep(std::time::Duration::from_millis(600)).await;
    host.again().await;
    anna.alike(&ben, |all| all.len() == 2 && all.values().any(|data| *data == [255, 7]) && all.values().any(|data| *data == [255, 9])).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn live_pages_and_drawings_reach_the_file() {
    let host = Host::start().await;
    let (anna, ben, space) = Desk::two(&host, Role::Editor).await;
    let line = |id: &str, at: u32| format!("<polyline id=\"{id}\" stroke-width=\"1\" points=\"{at},{at} 9,9\"/>");
    let head = "<svg xmlns=\"x\" data-format=\"vibenote/ink@1\" viewBox=\"4 4 6 6\" width=\"6\" height=\"6\">\n";
    anna.put("Seite.md", "Hallo");
    anna.put("Attachments/Seite.svg", format!("{head}{}\n</svg>\n", line("a", 5)));
    until(|| async { ben.mirror.page("Seite.md").is_some() && ben.mirror.page("attachments/seite.svg").is_some() }).await;
    ben.has("Seite.md", "Hallo").await;
    let (one, two) = (anna.mirror.page("Seite.md").unwrap(), ben.mirror.page("Seite.md").unwrap());
    for step in 0..10 {
        one.edit(|loro| loro.get_text("text").insert(0, &format!("{step}"))).unwrap();
        two.edit(|loro| loro.get_text("text").insert(loro.get_text("text").len_unicode(), "!")).unwrap();
        anna.mirror.edited(&one);
        ben.mirror.edited(&two);
        tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        if step == 5 {
            anna.put("Extern.md", "ein anderes Programm");
        }
    }
    anna.has("Seite.md", "9876543210Hallo!!!!!!!!!!").await;
    ben.has("Seite.md", "9876543210Hallo!!!!!!!!!!").await;
    anna.put("Seite.md", "9876543210Hallo Welt!!!!!!!!!!");
    ben.has("Seite.md", "9876543210Hallo Welt!!!!!!!!!!").await;
    until(|| async { two.text("text").contains("Welt") }).await;
    let drawing = ben.mirror.page("Attachments/Seite.svg").unwrap();
    ink::put(&drawing, "b", &line("b", 1)).unwrap();
    ben.mirror.edited(&drawing);
    let wanted = format!("{}{}\n{}\n</svg>\n", head.replace("4 4 6 6", "0 0 10 10").replace("\"6\"", "\"10\""), line("a", 5), line("b", 1));
    anna.has("Attachments/Seite.svg", &wanted).await;
    ink::cut(&drawing, "a").unwrap();
    ben.mirror.edited(&drawing);
    until(|| async { !anna.read("Attachments/Seite.svg").contains("id=\"a\"") }).await;
    assert_eq!(anna.mirror.path(one.id()), Some("Seite.md".into()));
    assert!(anna.mirror.page("SEITE.md").is_some_and(|page| page.id() == one.id()));
    assert!(anna.sync.docs(&space).unwrap().len() >= 4);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restart_and_a_full_folder_change_nothing() {
    let host = Host::start().await;
    let (anna, ben, space) = Desk::two(&host, Role::Editor).await;
    anna.put("A.md", "eins");
    anna.put("B.md", "zwei");
    anna.put("c.json", "{\"a\":1.0,\"b\":[]}");
    until(|| async { ben.names().len() == 3 }).await;
    anna.sent().await;
    ben.sent().await;
    let before = host.db().query_row("SELECT SUM(head) FROM spaces", [], |row| row.get::<_, i64>(0)).unwrap();
    let Desk { sync, root, mirror, .. } = anna;
    let mut mirror = mirror;
    let mirror = loop {
        match std::sync::Arc::try_unwrap(mirror) {
            Ok(own) => break own,
            Err(shared) => mirror = shared,
        }
        tokio::task::yield_now().await;
    };
    tokio::task::spawn_blocking(move || mirror.stop()).await.unwrap();
    drop(sync);
    std::fs::write(root.join("A.md"), "eins, im Schlaf geändert").unwrap();
    let anna = Desk::again(&host, "anna", &space).await;
    ben.has("A.md", "eins, im Schlaf geändert").await;
    let copy = host.folder.path().join("copy-book");
    std::fs::create_dir_all(&copy).unwrap();
    for (name, data) in anna.all() {
        std::fs::write(copy.join(name), data).unwrap();
    }
    std::fs::write(copy.join("B.md"), "zwei, aber anders").unwrap();
    let third = Desk::again(&host, "copy", &space).await;
    anna.alike(&third, |all| all.len() == 4 && all.get("B (conflict).md").is_some_and(|text| text == b"zwei, aber anders")).await;
    assert_eq!(anna.read("c.json"), "{\"a\":1.0,\"b\":[]}");
    let after = host.db().query_row("SELECT SUM(head) FROM spaces", [], |row| row.get::<_, i64>(0)).unwrap();
    assert!(after - before <= 4, "{before} {after}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lost_folder_does_not_delete_the_notebook() {
    let host = Host::start().await;
    let (anna, ben, _) = Desk::two(&host, Role::Editor).await;
    anna.put("A.md", "eins");
    anna.put("B.md", "zwei");
    until(|| async { ben.names().len() == 2 }).await;
    std::fs::rename(&ben.root, ben.root.with_extension("weg")).unwrap();
    ben.mirror.nudge();
    until(|| async { ben.notes.lock().unwrap().contains(&Note::NoFolder) }).await;
    std::fs::create_dir(&ben.root).unwrap();
    ben.mirror.nudge();
    until(|| async { ben.notes.lock().unwrap().contains(&Note::Emptied) }).await;
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    assert_eq!(anna.names().len(), 2);
}
