use serde_json::{Value, json};
use vibesync_keys::{Bytes, Grant, Person};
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
    let (anna, ben, eve) = (person(), person(), person());
    let grant = Grant::fresh(&anna).unwrap();
    let label = Label { name: "Physik".into(), kind: "vibenote/notebook".into() }.seal(&grant.ring, "s1").unwrap();
    let place =
        json!({ "space": "s1", "epoch": 1, "ring": grant.seat(&anna, &anna.public(), "s1").unwrap().ring, "by": anna.public(), "label": label });
    let mut desk = Desk::default();
    ask(&mut desk, json!({ "job": "restore", "person": Bytes(anna.secret().to_vec()) }));
    assert_eq!(ask(&mut desk, json!({ "job": "name", "place": place }))["name"], "Physik");
    let vouch = grant.seat(&anna, &ben.public(), "s1").unwrap().vouch;
    let people = json!([[7, anna.public(), ""], [12, ben.public(), vouch], [13, eve.public(), vouch]]);
    let next = ask(&mut desk, json!({ "job": "rotate", "place": place, "people": people }));
    assert_eq!(next["epoch"], 2);
    assert_eq!(next["remove"], json!([13]));
    let sent: Bytes = serde_json::from_value(next["seats"]["12"]["ring"].clone()).unwrap();
    let grown = Grant::open(&ben, &anna.public(), "s1", &sent).unwrap();
    let label: Bytes = serde_json::from_value(next["label"].clone()).unwrap();
    assert_eq!(Label::open(&grown.ring, 2, "s1", &label).unwrap().name, "Physik");
}
