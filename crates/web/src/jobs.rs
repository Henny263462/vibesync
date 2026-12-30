use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use vibesync_keys::{Bytes, Error, Grant, Kdf, Link, Person, Rescue, Result, Stretched, create, fingerprint, relock, rescue, stretch, unlock};
use vibesync_talk::space::Label;

#[derive(Default)]
pub struct Desk {
    person: Option<Person>,
    stretched: Option<Stretched>,
    rescue: Option<Rescue>,
}

#[derive(Deserialize)]
pub struct Place {
    space: String,
    epoch: u32,
    ring: Bytes,
    by: Bytes,
    label: Bytes,
}

#[derive(Deserialize)]
#[serde(tag = "job", rename_all = "snake_case")]
pub enum Job {
    Create { password: String },
    Stretch { password: String, kdf: Kdf },
    Unlock { secret: Bytes },
    Rescue { text: String },
    Rescued { secret: Bytes },
    Relock { password: String },
    Keep {},
    Restore { person: Bytes },
    Forget {},
    Print { public: Bytes },
    Name { place: Place },
    Share { place: Place, public: Bytes },
    Link { place: Place },
    Rotate { place: Place, people: Vec<(i64, Bytes, Bytes)> },
    Knock { code: String },
    Join { code: String, space: String, epoch: u32, pack: Bytes, label: Bytes },
}

impl Desk {
    fn person(&self) -> Result<&Person> {
        self.person.as_ref().ok_or(Error::Locked)
    }

    fn open(&self, place: &Place) -> Result<(Grant, Label)> {
        let grant = Grant::open(self.person()?, &place.by, &place.space, &place.ring)?;
        let label = Label::open(&grant.ring, place.epoch, &place.space, &place.label)?;
        if grant.ring.epoch() == place.epoch { Ok((grant, label)) } else { Err(Error::Locked) }
    }

    fn work(&mut self, job: Job) -> Result<Value> {
        Ok(match job {
            Job::Create { password } => {
                let fresh = create(&password)?;
                self.person = Some(fresh.person);
                json!({ "locks": fresh.locks, "rescue": fresh.rescue.text() })
            }
            Job::Stretch { password, kdf } => {
                let keys = stretch(&password, &kdf)?;
                let auth = Bytes(keys.auth.bytes().to_vec());
                self.stretched = Some(keys);
                json!({ "auth": auth })
            }
            Job::Unlock { secret } => {
                let keys = self.stretched.take().ok_or(Error::Locked)?;
                self.person = Some(unlock(&keys, &secret)?);
                json!({})
            }
            Job::Rescue { text } => {
                let key = Rescue::parse(&text)?;
                let proof = Bytes(key.proof().bytes().to_vec());
                self.rescue = Some(key);
                json!({ "proof": proof })
            }
            Job::Rescued { secret } => {
                self.person = Some(rescue(self.rescue.as_ref().ok_or(Error::Locked)?, &secret)?);
                json!({})
            }
            Job::Relock { password } => {
                let fresh = relock(self.person()?.clone(), &password)?;
                json!({ "locks": fresh.locks, "rescue": fresh.rescue.text() })
            }
            Job::Keep {} => json!({ "person": Bytes(self.person()?.secret().to_vec()) }),
            Job::Restore { person } => {
                self.person = Some(Person::from_slice(&person)?);
                json!({})
            }
            Job::Forget {} => {
                *self = Self::default();
                json!({})
            }
            Job::Print { public } => json!({ "print": fingerprint(&public) }),
            Job::Name { place } => json!(self.open(&place)?.1),
            Job::Share { place, public } => json!({ "seat": self.open(&place)?.0.seat(self.person()?, &public, &place.space)? }),
            Job::Link { place } => {
                let (grant, link) = (self.open(&place)?.0, Link::fresh()?);
                json!({ "id": link.id, "code": link.code(), "proof": link.proof(), "pack": link.lock(&place.space, &grant)? })
            }
            Job::Rotate { place, people } => {
                let (grant, label) = self.open(&place)?;
                let (next, own) = (grant.grown()?, self.person()?);
                let (mut seats, mut strangers) = (BTreeMap::new(), Vec::new());
                for (id, public, vouch) in people {
                    if public == own.public() || grant.knows(place.epoch, &place.space, &public, &vouch) {
                        seats.insert(id, next.seat(own, &public, &place.space)?);
                    } else {
                        strangers.push(id);
                    }
                }
                let label = label.seal(&next.ring, &place.space)?;
                json!({ "was": place.epoch, "epoch": next.ring.epoch(), "seats": seats, "remove": strangers, "label": label })
            }
            Job::Knock { code } => {
                let link = Link::parse(&code)?;
                json!({ "id": link.id, "proof": link.proof() })
            }
            Job::Join { code, space, epoch, pack, label } => {
                let grant = Link::parse(&code)?.unlock(&space, &pack)?;
                let label = Label::open(&grant.ring, epoch, &space, &label)?;
                json!({ "seat": grant.seat(self.person()?, &self.person()?.public(), &space)?, "name": label.name, "kind": label.kind })
            }
        })
    }

    pub fn run(&mut self, input: &[u8]) -> Vec<u8> {
        let done = match serde_json::from_slice(input) {
            Ok(job) => self.work(job).map_err(|error| format!("{error:?}")),
            Err(error) => Err(error.to_string()),
        };
        serde_json::to_vec(&done.map_or_else(|error| json!({ "error": error }), |good| json!({ "good": good }))).unwrap_or_default()
    }
}
