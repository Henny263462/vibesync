use crate::error::{Error, Result};
use crate::login::Login;
use crate::sync::Sync;
use crate::trade::Trade;
use std::collections::BTreeMap;
use std::sync::Arc;
use vibesync_keys::{Bytes, Link, Ring, fingerprint, fresh_id};
use vibesync_talk::Fault;
use vibesync_talk::account::Email;
use vibesync_talk::space::*;

const TRIES: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub role: Role,
    pub accepted: bool,
    pub members: u32,
    pub owner: String,
    pub size: u64,
}

#[derive(Clone, Debug)]
pub struct Contact {
    pub id: i64,
    pub name: String,
    pub fingerprint: String,
    public: Bytes,
}

impl Sync {
    pub fn spaces(&self) -> Vec<Place> {
        let Ok(login) = self.login() else { return Vec::new() };
        let spaces = login.spaces();
        let place = |known: &crate::login::Known| Place {
            id: known.space.id.clone(),
            name: known.label.name.clone(),
            kind: known.label.kind.clone(),
            role: known.space.role,
            accepted: known.space.accepted,
            members: known.space.members,
            owner: known.space.owner.clone(),
            size: known.space.size,
        };
        spaces.values().map(place).collect()
    }

    async fn on<T: Send + 'static, F>(&self, job: impl FnOnce(Arc<Login>) -> F) -> Result<T>
    where
        F: Future<Output = Result<T>> + Send + 'static,
    {
        self.run(job(self.login()?)).await
    }

    async fn then_refresh<T: Send + 'static, F>(&self, job: impl FnOnce(Arc<Login>) -> F) -> Result<T>
    where
        F: Future<Output = Result<T>> + Send + 'static,
    {
        let (login, events) = (self.login()?, self.0.events.clone());
        let job = job(login.clone());
        self.run(async move {
            let done = job.await?;
            Trade { login: &login, events: &events }.refresh().await?;
            Ok(done)
        })
        .await
    }

    pub async fn make_space(&self, name: &str, kind: &str) -> Result<String> {
        let label = Label { name: name.into(), kind: kind.into() };
        self.then_refresh(|login| async move {
            let (id, ring) = (fresh_id()?, Ring::fresh()?);
            let new = NewSpace { ring: ring.for_person(&login.person.public(), &id)?, label: label.seal(&ring, &id)?, id: id.clone() };
            login.api.tell("/spaces", &new).await?;
            Ok(id)
        })
        .await
    }

    pub async fn rename_space(&self, space: &str, name: &str) -> Result<()> {
        let (space, name) = (space.to_owned(), name.to_owned());
        self.then_refresh(|login| async move {
            let (ring, kind) = {
                let spaces = login.spaces();
                let known = spaces.get(&space).ok_or(Error::NoSpace)?;
                (known.ring.clone(), known.label.kind.clone())
            };
            let relabel = Relabel { epoch: ring.epoch(), label: Label { name, kind }.seal(&ring, &space)? };
            login.api.tell(&format!("/spaces/{space}/label"), &relabel).await
        })
        .await
    }

    pub async fn remove_space(&self, space: &str) -> Result<()> {
        let path = format!("/spaces/{space}");
        self.then_refresh(|login| async move { login.api.delete(&path).await }).await
    }

    pub async fn leave_space(&self, space: &str) -> Result<()> {
        let path = format!("/spaces/{space}/leave");
        self.then_refresh(|login| async move { login.api.tell(&path, &()).await }).await
    }

    pub async fn accept_space(&self, space: &str) -> Result<()> {
        let path = format!("/spaces/{space}/accept");
        self.then_refresh(|login| async move { login.api.tell(&path, &()).await }).await?;
        self.login()?.wake_all();
        Ok(())
    }

    pub async fn members(&self, space: &str) -> Result<Vec<Member>> {
        let space = space.to_owned();
        self.on(|login| async move { members(&login, &space).await }).await
    }

    pub async fn find_person(&self, email: &str) -> Result<Contact> {
        let ask = Email { email: email.into() };
        self.on(|login| async move {
            let found: Found = login.api.ask("/find", &ask).await?;
            if !login.store.pin(found.id, &found.public)? {
                return Err(Error::KeyChanged);
            }
            Ok(Contact { id: found.id, name: found.name, fingerprint: fingerprint(&found.public), public: found.public })
        })
        .await
    }

    pub async fn add_member(&self, space: &str, person: &Contact, role: Role) -> Result<()> {
        let (space, person) = (space.to_owned(), person.clone());
        self.then_refresh(|login| async move {
            let ring = login.ring(&space)?;
            let add = Add { user: person.id, role, epoch: ring.epoch(), ring: ring.for_person(&person.public, &space)? };
            login.api.tell(&format!("/spaces/{space}/members"), &add).await
        })
        .await
    }

    pub async fn set_role(&self, space: &str, user: i64, role: Role) -> Result<()> {
        let path = format!("/spaces/{space}/members/{user}");
        self.on(|login| async move { login.api.tell(&path, &SetRole { role }).await }).await
    }

    pub async fn remove_member(&self, space: &str, user: i64) -> Result<()> {
        let space = space.to_owned();
        for _ in 0..TRIES {
            let own = space.clone();
            match self.then_refresh(|login| async move { rotate(&login, &own, Some(user)).await }).await {
                Err(Error::Refused(Fault::Epoch, _)) => self.then_refresh(|_| async { Ok(()) }).await?,
                other => return other,
            }
        }
        Err(Error::Refused(Fault::Epoch, None))
    }

    pub async fn share_link(&self, space: &str, role: Role, uses: u32, days: u32) -> Result<String> {
        let space = space.to_owned();
        self.on(|login| async move {
            let (ring, link) = (login.ring(&space)?, Link::fresh()?);
            let (pack, proof) = (link.lock(&space, &ring)?, link.proof());
            let new = NewLink { id: link.id.clone(), proof, role, epoch: ring.epoch(), pack, uses, days };
            login.api.tell(&format!("/spaces/{space}/links"), &new).await?;
            Ok(format!("{}/join#{}", login.api.base, link.code()))
        })
        .await
    }

    pub async fn links(&self, space: &str) -> Result<Vec<Shared>> {
        let path = format!("/spaces/{space}/links");
        self.on(|login| async move { login.api.get(&path).await }).await
    }

    pub async fn cut_link(&self, space: &str, link: &str) -> Result<()> {
        let path = format!("/spaces/{space}/links/{link}");
        self.on(|login| async move { login.api.delete(&path).await }).await
    }

    pub async fn look_at_link(&self, link: &str) -> Result<Label> {
        let link = Link::parse(link)?;
        self.on(|login| async move { Ok(offer(&login, &link).await?.2) }).await
    }

    pub async fn join(&self, link: &str) -> Result<String> {
        let link = Link::parse(link)?;
        let joined = self.then_refresh(|login| async move {
            let (offered, ring, _) = offer(&login, &link).await?;
            let own = ring.for_person(&login.person.public(), &offered.space)?;
            let _: Offered = login.api.ask("/knock", &Knock { id: link.id.clone(), proof: link.proof(), ring: Some(own) }).await?;
            Ok(offered.space)
        });
        let space = joined.await?;
        self.login()?.wake_all();
        Ok(space)
    }
}

async fn offer(login: &Login, link: &Link) -> Result<(Offered, Ring, Label)> {
    let offered: Offered = login.api.ask("/knock", &Knock { id: link.id.clone(), proof: link.proof(), ring: None }).await?;
    let ring = link.unlock(&offered.space, &offered.pack)?;
    let label = Label::open(&ring, offered.epoch, &offered.space, &offered.label)?;
    Ok((offered, ring, label))
}

async fn members(login: &Login, space: &str) -> Result<Vec<Member>> {
    let list: Vec<Member> = login.api.get(&format!("/spaces/{space}/members")).await?;
    for member in &list {
        if !login.store.pin(member.id, &member.public)? {
            return Err(Error::KeyChanged);
        }
    }
    Ok(list)
}

async fn rotate(login: &Login, space: &str, remove: Option<i64>) -> Result<()> {
    let left = members(login, space).await?.into_iter().filter(|member| Some(member.id) != remove);
    let (ring, label) = {
        let spaces = login.spaces();
        let known = spaces.get(space).ok_or(Error::NoSpace)?;
        (known.ring.grown()?, known.label.clone())
    };
    let seal = |member: Member| Ok((member.id, ring.for_person(&member.public, space)?));
    let rings = left.map(seal).collect::<Result<BTreeMap<_, _>>>()?;
    let label = label.seal(&ring, space)?;
    login.api.tell(&format!("/spaces/{space}/rotate"), &Rotate { epoch: ring.epoch(), remove, rings, label }).await
}
