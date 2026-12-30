use crate::host::{Host, see, until};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};
use vibesync::{Event, Role, State};

#[tokio::test(flavor = "multi_thread")]
async fn two_people_write_in_the_same_text() {
    let host = Host::start().await;
    let (anna, _) = host.person("anna").await;
    let (ben, mut heard) = host.person("ben").await;
    let space = anna.make_space("Physik", "vibenote/notebook").await.unwrap();
    let link = anna.share_link(&space, Role::Editor, 1, 7).await.unwrap();
    assert_eq!(ben.look_at_link(&link).await.unwrap().name, "Physik");
    assert_eq!(ben.join(&link).await.unwrap(), space);
    until(|| async { anna.state() == State::Live && ben.state() == State::Live }).await;
    let (one, two) = (anna.doc(&space, "page").unwrap(), ben.doc(&space, "page").unwrap());
    one.set_text("text", "Guten Tog").unwrap();
    see(&ben, &space, "page", |text| text == "Guten Tog").await;

    let start = Instant::now();
    for step in 0..20 {
        one.edit(|loro| loro.get_text("text").insert(0, &format!("a{step} "))).unwrap();
        two.edit(|loro| loro.get_text("text").insert(loro.get_text("text").len_unicode(), &format!(" b{step}"))).unwrap();
        tokio::time::sleep(Duration::from_millis(15)).await;
    }
    until(|| async { one.text("text") == two.text("text") && one.text("text").contains("b19") && two.text("text").contains("a19") }).await;
    println!("settled {:?} after the first key", start.elapsed());
    assert_eq!(one.text("text").matches(['a', 'b']).count(), 40);

    let mut changed = false;
    while let Ok(event) = heard.try_recv() {
        changed |= matches!(&event, Event::Changed { space: own, .. } if *own == space);
        assert!(!matches!(event, Event::Trouble { .. }), "{event:?}");
    }
    assert!(changed);
    until(|| async { anna.is_sent() && ben.is_sent() }).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn cursors_travel_and_stay_at_their_letter() {
    let host = Host::start().await;
    let (anna, _) = host.person("anna").await;
    let (ben, mut heard) = host.person("ben").await;
    let space = anna.make_space("Physik", "vibenote/notebook").await.unwrap();
    ben.join(&anna.share_link(&space, Role::Viewer, 1, 7).await.unwrap()).await.unwrap();
    until(|| async { anna.state() == State::Live && ben.state() == State::Live }).await;
    let page = anna.doc(&space, "page").unwrap();
    page.set_text("text", "eins zwei").unwrap();
    see(&ben, &space, "page", |text| text == "eins zwei").await;
    assert!(anna.say(&space, &page.pin("text", 5).unwrap()).unwrap());
    let said = async {
        loop {
            if let Some(Event::Said { data, user, .. }) = heard.recv().await {
                return (data, user);
            }
        }
    };
    let (pin, user) = tokio::time::timeout(Duration::from_secs(5), said).await.unwrap();
    assert_eq!(user, anna.me().unwrap().id);
    page.set_text("text", "null eins zwei").unwrap();
    see(&ben, &space, "page", |text| text.starts_with("null")).await;
    assert_eq!(ben.doc(&space, "page").unwrap().find(&pin), Some(10));
    drop((page, anna));
    let gone = async { while !matches!(heard.recv().await, Some(Event::Gone { .. })) {} };
    tokio::time::timeout(Duration::from_secs(5), gone).await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn quick_changes_to_pages_nobody_holds_arrive() {
    let host = Host::start().await;
    let (anna, _) = host.person("anna").await;
    let (laptop, _) = host.device("laptop");
    laptop.sign_in(&host.url, "anna@example.com", crate::host::PASSWORD).await.unwrap();
    let space = anna.make_space("Klasse", "x").await.unwrap();
    let writers = (0..4).map(|who| {
        let (anna, space) = (anna.clone(), space.clone());
        std::thread::spawn(move || {
            for step in 0..150 {
                let page = format!("page {}", (step + who) % 5);
                anna.doc(&space, &page).unwrap().edit(|loro| loro.get_text("text").insert(0, "x")).unwrap();
                std::thread::sleep(Duration::from_micros(step * 37 % 9000));
            }
        })
    });
    let writers: Vec<_> = writers.collect();
    tokio::task::spawn_blocking(|| writers.into_iter().for_each(|writer| writer.join().unwrap())).await.unwrap();
    let count = || (0..5).map(|page| laptop.doc(&space, &format!("page {page}")).map_or(0, |page| page.text("text").len())).sum::<usize>();
    until(|| async { count() == 600 }).await;
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Task {
    title: String,
    note: String,
    done: Option<String>,
}

#[tokio::test(flavor = "multi_thread")]
async fn records_merge_field_by_field() {
    let host = Host::start().await;
    let (anna, _) = host.person("anna").await;
    let (ben, _) = host.person("ben").await;
    let space = anna.make_space("Klasse", "vibetasks/list").await.unwrap();
    ben.join(&anna.share_link(&space, Role::Editor, 1, 7).await.unwrap()).await.unwrap();
    let (one, two) = (anna.doc(&space, "tasks").unwrap(), ben.doc(&space, "tasks").unwrap());
    let task = Task { title: "S. 42".into(), ..Task::default() };
    one.put("tasks", "1", &task).unwrap();
    one.put("tasks", "2", &task).unwrap();
    until(|| async { two.all::<Task>("tasks").len() == 2 }).await;
    one.put("tasks", "1", &Task { title: "S. 43".into(), ..task.clone() }).unwrap();
    two.put("tasks", "1", &Task { done: Some("heute".into()), ..task.clone() }).unwrap();
    one.cut("tasks", "2").unwrap();
    two.put("tasks", "2", &Task { note: "x".into(), ..task.clone() }).unwrap();
    let wanted = Task { title: "S. 43".into(), note: String::new(), done: Some("heute".into()) };
    until(|| async { one.one::<Task>("tasks", "1").as_ref() == Some(&wanted) && two.one::<Task>("tasks", "1").as_ref() == Some(&wanted) }).await;
    until(|| async { one.all::<Task>("tasks").len() == 1 && two.all::<Task>("tasks").len() == 1 }).await;
    assert!(one.put("tasks", "a/b", &task).is_err());
}
