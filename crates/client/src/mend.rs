use crate::error::{Error, Result};
use crate::event::{Event, Trouble};
use crate::login::Known;
use crate::rotate::rotate;
use crate::trade::Trade;
use loro::VersionVector;
use vibesync_talk::space::Role;

impl Trade<'_> {
    pub async fn mend(&self) -> Result<()> {
        let behind = |known: &&Known| known.space.role == Role::Owner && known.space.epoch < known.grant.ring.epoch();
        let spaces: Vec<String> = self.login.spaces().values().filter(behind).map(|known| known.space.id.clone()).collect();
        for space in spaces {
            match rotate(self.login, &space, None).await {
                Err(Error::Refused(..) | Error::KeyChanged) => self.tell(Event::Trouble { space, what: Trouble::Keys }),
                done => {
                    done?;
                    self.refresh().await?;
                }
            }
        }
        Ok(())
    }

    pub fn meet(&self, life: &str) -> Result<()> {
        let old = self.login.store.life()?;
        if old.as_deref() == Some(life) {
            return Ok(());
        }
        if old.is_some() {
            let spaces: Vec<String> = self.login.spaces().keys().cloned().collect();
            for space in spaces {
                self.start_over(&space)?;
            }
        }
        let saving = self.login.store.save()?;
        saving.life(life)?;
        saving.commit()
    }

    pub fn start_over(&self, space: &str) -> Result<()> {
        let docs = self.login.store.docs(space)?;
        let saving = self.login.store.save()?;
        docs.iter().try_for_each(|doc| saving.unread(space, doc, false))?;
        saving.commit()?;
        let mut spots = Vec::new();
        for doc in docs {
            self.login.cell(space, &doc)?.marks().known = VersionVector::default();
            if self.login.may_edit(space) {
                self.login.dirty().insert((space.into(), doc.clone()));
            }
            spots.push((space.to_owned(), doc));
        }
        self.login.persist(&spots)?;
        self.set_last(space, 0)
    }
}
