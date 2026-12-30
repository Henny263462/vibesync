use crate::host::{Host, see, until};
use reqwest::Method;
use serde_json::json;
use sha2::{Digest, Sha256};
use vibesync::{Event, Role, Trouble};
use vibesync_talk::change::{Draft, Fold, Push};
use vibesync_talk::{Bytes, pack};

fn push(doc: &str, epoch: u32) -> Vec<u8> {
    pack(&Push { drafts: vec![Draft { doc: doc.into(), epoch, data: Bytes(vec![1; 50]) }] })
}

fn name(data: &[u8]) -> String {
    Sha256::digest(data)[..16].iter().map(|byte| format!("{byte:02x}")).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn strangers_and_viewers_are_kept_out() {
    let host = Host::start().await;
    let (anna, _) = host.person("anna").await;
    let (ben, _) = host.person("ben").await;
    let _eve = host.person("eve").await;
    let space = anna.make_space("Heft", "x").await.unwrap();
    ben.join(&anna.share_link(&space, Role::Viewer, 1, 7).await.unwrap()).await.unwrap();
    let stored = anna.put_file(&space, vec![1, 2, 3]).await.unwrap();
    let (ben, eve, doc) = (host.raw("ben").await, host.raw("eve").await, "a".repeat(32));
    let changes = format!("/spaces/{space}/changes");
    let status = async |raw: &crate::host::Raw, method, path: &str, body| raw.call(method, path, body).await.0.as_u16();
    for (method, path, body) in [
        (Method::GET, format!("{changes}?since=0"), Vec::new()),
        (Method::POST, changes.clone(), push(&doc, 1)),
        (Method::GET, format!("/spaces/{space}/members"), Vec::new()),
        (Method::GET, format!("/spaces/{space}/blobs/{}", stored.parts[0]), Vec::new()),
        (Method::DELETE, format!("/spaces/{space}"), Vec::new()),
        (Method::POST, format!("/spaces/{space}/accept"), Vec::new()),
    ] {
        assert_eq!(status(&eve, method, &path, body).await, 404, "{path}");
    }
    assert_eq!(status(&ben, Method::GET, &format!("{changes}?since=0"), Vec::new()).await, 200);
    assert_eq!(status(&ben, Method::POST, &changes, push(&doc, 1)).await, 403);
    let fold = pack(&Fold { doc: doc.clone(), upto: 0, epoch: 1, data: Bytes(vec![1; 50]) });
    assert_eq!(status(&ben, Method::POST, &format!("/spaces/{space}/fold"), fold).await, 403);
    assert_eq!(status(&ben, Method::DELETE, &format!("/spaces/{space}"), Vec::new()).await, 403);
    assert_eq!(status(&ben, Method::GET, "/admin/users", Vec::new()).await, 403);
    let me = ben.get("/me").await["id"].clone();
    assert_eq!(ben.send(&format!("/spaces/{space}/members/{me}"), json!({ "role": "editor" })).await.0.as_u16(), 403);
    let nobody = host.raw("ben").await;
    nobody.post("/me/logout", json!(null)).await;
    assert_eq!(status(&nobody, Method::GET, "/me", Vec::new()).await, 401);
}

#[tokio::test(flavor = "multi_thread")]
async fn odd_requests_are_refused() {
    let host = Host::start().await;
    let (anna, _) = host.person("anna").await;
    let space = anna.make_space("Heft", "x").await.unwrap();
    let raw = host.raw("anna").await;
    let changes = format!("/spaces/{space}/changes");
    let status = async |method, path: &str, body| raw.call(method, path, body).await.0.as_u16();
    assert_eq!(status(Method::POST, &changes, push("../../x", 1)).await, 400);
    assert_eq!(status(Method::POST, &changes, push(&"a".repeat(32), 2)).await, 409);
    assert_eq!(status(Method::POST, &changes, vec![0xc1; 20]).await, 400);
    assert_eq!(status(Method::PUT, &format!("/spaces/{space}/blobs/{}", "0".repeat(32)), vec![1]).await, 400);
    assert_eq!(status(Method::PUT, &format!("/spaces/{space}/blobs/{}", "0".repeat(32)), vec![1; 5 << 20]).await, 413);
    assert_eq!(status(Method::GET, "/spaces/..%2F..%2Fserver.key/blobs/x", Vec::new()).await, 400);
    assert_eq!(status(Method::GET, "/admin/backups/..%2Fvibesync.db", Vec::new()).await, 404);
    assert_eq!(status(Method::GET, "/nothing", Vec::new()).await, 404);
    let big = json!({ "email": "a@b.de", "name": "x".repeat(400_000) });
    assert_eq!(raw.send("/find", big).await.0.as_u16(), 413);
    let web = reqwest::get(format!("{}/people", host.url)).await.unwrap();
    assert!(web.headers()["content-security-policy"].to_str().unwrap().contains("default-src 'none'"));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_limit_holds_and_garbage_does_not_stop_anyone() {
    let host = Host::start().await;
    let (anna, mut heard) = host.person("anna").await;
    let space = anna.make_space("Heft", "x").await.unwrap();
    let raw = host.raw("anna").await;
    raw.call(Method::POST, &format!("/spaces/{space}/changes"), push(&"a".repeat(32), 1)).await;
    anna.doc(&space, "page").unwrap().set_text("text", "geht").unwrap();
    until(|| async { anna.is_sent() }).await;
    see(&anna, &space, "page", |text| text == "geht").await;
    let id = anna.me().unwrap().id;
    raw.post(&format!("/admin/users/{id}"), json!({ "limit": 2000 })).await;
    assert_eq!(anna.put_file(&space, vec![1; 5000]).await.err().and_then(|error| error.fault()), Some(vibesync::Fault::Full));
    let long: String = (0..3000_u32).map(|at| char::from_u32(0x4e00 + at * 7 % 9000).unwrap()).collect();
    anna.doc(&space, "page").unwrap().set_text("text", &long).unwrap();
    let mut troubles = Vec::new();
    while troubles.len() < 2 {
        let event = tokio::time::timeout(std::time::Duration::from_secs(5), heard.recv()).await.unwrap().unwrap();
        if let Event::Trouble { what, .. } = event {
            troubles.push(what);
        }
    }
    assert_eq!(troubles, [Trouble::Unreadable, Trouble::Full]);
    raw.post(&format!("/admin/users/{id}"), json!({ "limit": null })).await;
    anna.doc(&space, "page").unwrap().set_text("text", "kurz").unwrap();
    until(|| async { anna.is_sent() }).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn many_uploads_at_once_stay_within_the_limit() {
    let host = Host::start().await;
    let (anna, _) = host.person("anna").await;
    let space = anna.make_space("Heft", "x").await.unwrap();
    let raw = host.raw("anna").await;
    raw.post(&format!("/admin/users/{}", anna.me().unwrap().id), json!({ "limit": 5 << 20 })).await;
    let upload = async |at: u8| {
        let data = vec![at; 1 << 20];
        let blob = name(&data);
        raw.call(Method::PUT, &format!("/spaces/{space}/blobs/{blob}"), data).await.0.as_u16()
    };
    let all = futures_util::future::join_all((0..30).map(upload)).await;
    assert_eq!((all.iter().filter(|status| **status == 200).count(), all.iter().filter(|status| **status == 507).count()), (4, 26), "{all:?}");
    let files = std::fs::read_dir(host.data().join("blobs").join(&space)).unwrap().count();
    assert_eq!(files, 4);
    let used: i64 = host.db().query_row("SELECT size FROM spaces", [], |row| row.get(0)).unwrap();
    assert_eq!(used, 4 << 20);
}
