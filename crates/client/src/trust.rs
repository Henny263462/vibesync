use crate::error::Result;
use crate::login::{Known, Login};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use vibesync_keys::{Bytes, Grant};
use vibesync_talk::space::{Label, Role, Space};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Trust {
    pub ring: Bytes,
    pub roll_epoch: u32,
    pub roll: Vec<Bytes>,
}

enum Verdict {
    Newer(Grant),
    Older(Grant),
    False,
}

impl Login {
    fn trusted(&self, space: &str) -> Result<Option<Grant>> {
        let trust = self.store.trust(space)?;
        Ok(trust.and_then(|trust| Grant::open(&self.person, &self.person.public(), space, &trust.ring).ok()))
    }

    fn judge(&self, space: &Space, trusted: Option<Grant>) -> Verdict {
        let Ok(fresh) = Grant::open(&self.person, &space.by, &space.id, &space.ring) else { return Verdict::False };
        if (space.role == Role::Owner) != (fresh.owner == self.person.public()) {
            return Verdict::False;
        }
        match trusted {
            Some(old) if fresh.follows(&old) => Verdict::Newer(fresh),
            Some(old) if old.follows(&fresh) => Verdict::Older(old),
            Some(_) => Verdict::False,
            None => Verdict::Newer(fresh),
        }
    }

    pub fn learn(&self, list: Vec<Space>) -> Result<Vec<String>> {
        let (mut good, mut bad, mut news) = (BTreeMap::new(), Vec::new(), Vec::new());
        for space in list {
            let trusted = self.trusted(&space.id)?;
            let (grant, is_newer) = match self.judge(&space, trusted.clone()) {
                Verdict::Newer(grant) => (grant, true),
                Verdict::Older(grant) => (grant, false),
                Verdict::False => {
                    bad.push(space.id);
                    continue;
                }
            };
            let Ok(label) = Label::open(&grant.ring, space.epoch, &space.id, &space.label) else {
                bad.push(space.id);
                continue;
            };
            if is_newer && space.accepted && trusted.as_ref() != Some(&grant) {
                news.push((space.id.clone(), grant.clone()));
            }
            let last = self.store.mark(&space.id)?;
            good.insert(space.id.clone(), Known { space, grant, label, last });
        }
        let mut spaces = self.spaces();
        for (id, fresh) in &mut good {
            fresh.last = spaces.get(id).map_or(fresh.last, |known| known.last);
        }
        for id in &bad {
            if let Some(known) = spaces.remove(id) {
                good.insert(id.clone(), known);
            }
        }
        *spaces = good;
        let kept: Vec<Space> = spaces.values().map(|known| known.space.clone()).collect();
        drop(spaces);
        let saving = self.store.save()?;
        for (id, grant) in news {
            let old = saving.trust(&id)?.unwrap_or_default();
            let ring = grant.seat(&self.person, &self.person.public(), &id)?.ring;
            saving.set_trust(&id, &Trust { ring, ..old })?;
        }
        saving.spaces(&kept)?;
        saving.commit()?;
        Ok(bad)
    }
}
