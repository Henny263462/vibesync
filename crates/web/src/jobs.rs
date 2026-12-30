use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use vibesync_keys::{Bytes, Error, Kdf, Link, Person, Rescue, Result, Ring, Stretched, create, fingerprint, relock, rescue, stretch, unlock};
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
    Rotate { place: Place, people: BTreeMap<i64, Bytes> },
    Knock { code: String },
    Join { code: String, space: String, epoch: u32, pack: Bytes, label: Bytes },
}

impl Desk {
    fn person(&self) -> Result<&Person> {
        self.person.as_ref().ok_or(Error::Locked)
    }

    fn open(&self, place: &Place) -> Result<(Ring, Label)> {
        let ring = Ring::from_person(self.person()?, &place.space, &place.ring)?;
        let label = Label::open(&ring, place.epoch, &place.space, &place.label)?;
        Ok((ring, label))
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
            Job::Share { place, public } => json!({ "ring": self.open(&place)?.0.for_person(&public, &place.space)? }),
            Job::Link { place } => {
                let (ring, link) = (self.open(&place)?.0, Link::fresh()?);
                json!({ "id": link.id, "code": link.code(), "proof": link.proof(), "pack": link.lock(&place.space, &ring)? })
            }
            Job::Rotate { place, people } => {
                let (ring, label) = self.open(&place)?;
                let ring = ring.grown()?;
                let seal = |(id, public): (i64, Bytes)| Ok((id, ring.for_person(&public, &place.space)?));
                let rings = people.into_iter().map(seal).collect::<Result<BTreeMap<_, _>>>()?;
                json!({ "epoch": ring.epoch(), "rings": rings, "label": label.seal(&ring, &place.space)? })
            }
            Job::Knock { code } => {
                let link = Link::parse(&code)?;
                json!({ "id": link.id, "proof": link.proof() })
            }
            Job::Join { code, space, epoch, pack, label } => {
                let ring = Link::parse(&code)?.unlock(&space, &pack)?;
                let label = Label::open(&ring, epoch, &space, &label)?;
                json!({ "ring": ring.for_person(&self.person()?.public(), &space)?, "name": label.name, "kind": label.kind })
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
