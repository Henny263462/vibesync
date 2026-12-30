use serde_json::{Value, json};
use vibesync_keys::{Bytes, Person, Ring};
use vibesync_talk::space::Label;
use vibesync_web::Desk;

fn ask(desk: &mut Desk, job: Value) -> Value {
    let done: Value = serde_json::from_slice(&desk.run(&serde_json::to_vec(&job).unwrap())).unwrap();
    done.get("good").unwrap_or_else(|| panic!("{done}")).clone()
}

fn person() -> Person {
    Person::fresh().unwrap()
}

#[test]
fn everyone_who_stays_gets_the_new_key() {
    let (anna, ben) = (person(), person());
    let ring = Ring::fresh().unwrap();
    let label = Label { name: "Physik".into(), kind: "vibenote/notebook".into() }.seal(&ring, "s1").unwrap();
    let place = json!({ "space": "s1", "epoch": 1, "ring": ring.for_person(&anna.public(), "s1").unwrap(), "label": label });
    let mut desk = Desk::default();
    ask(&mut desk, json!({ "job": "restore", "person": Bytes(anna.secret().to_vec()) }));
    assert_eq!(ask(&mut desk, json!({ "job": "name", "place": place }))["name"], "Physik");
    let people = json!([[7, Bytes(anna.public().to_vec())], [12, Bytes(ben.public().to_vec())]]);
    let next = ask(&mut desk, json!({ "job": "rotate", "place": place, "people": people }));
    assert_eq!(next["epoch"], 2);
    let sent: Bytes = serde_json::from_value(next["rings"]["12"].clone()).unwrap();
    let grown = Ring::from_person(&ben, "s1", &sent).unwrap();
    let label: Bytes = serde_json::from_value(next["label"].clone()).unwrap();
    assert_eq!(Label::open(&grown, 2, "s1", &label).unwrap().name, "Physik");
}
