use crate::*;

#[test]
fn password_and_rescue_key_open_the_same_person() {
    let fresh = create("ein langes Passwort").unwrap();
    let keys = stretch("ein langes Passwort", &fresh.locks.kdf).unwrap();
    assert_eq!(keys.auth.bytes(), &*fresh.locks.auth);
    assert_eq!(unlock(&keys, &fresh.locks.secret).unwrap().public(), fresh.locks.public);
    let typed = Rescue::parse(&fresh.rescue.text().to_lowercase().replace('-', " ").replace('0', "o")).unwrap();
    assert_eq!(rescue(&typed, &fresh.locks.rescue).unwrap().public(), fresh.locks.public);
    let wrong = stretch("ein anderes Passwort", &fresh.locks.kdf).unwrap();
    assert_eq!(unlock(&wrong, &fresh.locks.secret).err(), Some(Error::Locked));
    assert_ne!(keys.auth, keys.wrap);
}

#[test]
fn refuses_weak_or_absurd_settings_from_a_server() {
    let kdf = Kdf::fresh().unwrap();
    for (memory, rounds) in [(1024, 3), (64 * 1024, 1), (u32::MAX, 3), (64 * 1024, 1000)] {
        assert_eq!(stretch("x", &Kdf { memory, rounds, ..kdf.clone() }).err(), Some(Error::Weak));
    }
}

#[test]
fn a_grant_travels_only_to_the_right_person_and_space() {
    let (anna, ben, eve) = (Person::fresh().unwrap(), Person::fresh().unwrap(), Person::fresh().unwrap());
    let grant = Grant::fresh(&anna).unwrap();
    let seat = grant.seat(&anna, &ben.public(), "a").unwrap();
    assert_eq!(Grant::open(&ben, &anna.public(), "a", &seat.ring).unwrap(), grant);
    assert_eq!(Grant::open(&ben, &anna.public(), "b", &seat.ring).err(), Some(Error::Locked));
    assert_eq!(Grant::open(&eve, &anna.public(), "a", &seat.ring).err(), Some(Error::Locked));
    assert_eq!(Grant::open(&ben, &eve.public(), "a", &seat.ring).err(), Some(Error::Locked));
    assert!(anna.seal_to(&[0; 32], &["ring"], b"x").is_err());
}

#[test]
fn nobody_can_slip_in_a_key_or_a_member() {
    let (anna, ben, eve) = (Person::fresh().unwrap(), Person::fresh().unwrap(), Person::fresh().unwrap());
    let grant = Grant::fresh(&anna).unwrap();
    let forged = Grant { ring: Ring::fresh().unwrap(), ..grant.clone() };
    let seat = forged.seat(&eve, &ben.public(), "a").unwrap();
    assert_eq!(Grant::open(&ben, &eve.public(), "a", &seat.ring).err(), Some(Error::Locked));
    assert!(!forged.follows(&grant) && !Grant::fresh(&eve).unwrap().follows(&grant));
    let next = grant.grown().unwrap();
    assert!(next.follows(&grant) && !grant.follows(&next));
    let seat = grant.seat(&anna, &ben.public(), "a").unwrap();
    assert!(grant.knows(1, "a", &ben.public(), &seat.vouch));
    assert!(!grant.knows(1, "a", &eve.public(), &seat.vouch) && !next.knows(2, "a", &ben.public(), &seat.vouch));
}

#[test]
fn a_new_key_hides_new_data_from_the_old_ring() {
    let old = Ring::fresh().unwrap();
    let new = old.grown().unwrap();
    let before = old.seal(&["doc"], b"before").unwrap();
    let after = new.seal(&["doc"], b"after").unwrap();
    assert_eq!(new.open(1, &["doc"], &before).unwrap(), b"before");
    assert_eq!(new.open(2, &["doc"], &after).unwrap(), b"after");
    assert_eq!(old.open(2, &["doc"], &after).err(), Some(Error::Locked));
    assert_eq!(new.open(1, &["other"], &before).err(), Some(Error::Locked));
    assert_eq!(Ring::unpack(&new.pack()).unwrap(), new);
}

#[test]
fn a_link_carries_the_ring() {
    let grant = Grant::fresh(&Person::fresh().unwrap()).unwrap();
    let link = Link::fresh().unwrap();
    let locked = link.lock("a", &grant).unwrap();
    let read = Link::parse(&format!("https://example.com/join#{}", link.code())).unwrap();
    assert_eq!(read.unlock("a", &locked).unwrap(), grant);
    assert_eq!(read.proof(), link.proof());
    assert!(Link::parse("https://example.com/join").is_err());
}

#[test]
fn damaged_data_is_noticed() {
    let key = Key::fresh().unwrap();
    let mut data = seal(&key, &["a", "bc"], b"text").unwrap();
    assert_eq!(open(&key, &["ab", "c"], &data).err(), Some(Error::Locked));
    *data.last_mut().unwrap() ^= 1;
    assert_eq!(open(&key, &["a", "bc"], &data).err(), Some(Error::Locked));
    assert_eq!(open(&key, &[], &data[..10]).err(), Some(Error::Damaged));
}

#[test]
fn the_fingerprint_is_short_and_steady() {
    let person = Person::fresh().unwrap();
    let print = fingerprint(&person.public());
    assert_eq!((print.len(), print.split('-').count()), (29, 6));
    assert_eq!(print, fingerprint(&person.public()));
    assert!(is_id(&fresh_id().unwrap()) && !is_id("../../etc"));
}

#[test]
fn bytes_are_text_in_json_and_short_in_binary() {
    let data = Bytes(vec![200; 100]);
    let packed = rmp_serde::to_vec_named(&data).unwrap();
    assert_eq!((packed.len(), rmp_serde::from_slice::<Bytes>(&packed).unwrap()), (102, data.clone()));
    assert_eq!(Bytes::parse(&data.text()), Some(data));
}
