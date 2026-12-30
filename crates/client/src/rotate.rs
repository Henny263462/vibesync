use crate::error::{Error, Result};
use crate::login::Login;
use std::collections::BTreeMap;
use vibesync_keys::Bytes;
use vibesync_talk::Fault;
use vibesync_talk::space::{Member, Rotate};

pub(crate) async fn members(login: &Login, space: &str) -> Result<Vec<Member>> {
    let list: Vec<Member> = login.api.get(&format!("/spaces/{space}/members")).await?;
    for member in &list {
        if !login.store.pin(member.id, &member.public)? {
            return Err(Error::KeyChanged);
        }
    }
    Ok(list)
}

pub(crate) async fn rotate(login: &Login, space: &str, remove: Option<i64>) -> Result<()> {
    let list = members(login, space).await?;
    let (grant, label, was) = {
        let spaces = login.spaces();
        let known = spaces.get(space).ok_or(Error::NoSpace)?;
        (known.grant.clone(), known.label.clone(), known.space.epoch)
    };
    let own = login.person.public();
    let trust = login.store.trust(space)?.unwrap_or_default();
    let is_behind = was < grant.ring.epoch();
    if is_behind && trust.roll_epoch != grant.ring.epoch() {
        return Err(Error::Refused(Fault::Epoch, None));
    }
    let stays = |member: &Member| {
        let is_known = if is_behind { trust.roll.contains(&member.public) } else { grant.knows(was, space, &member.public, &member.vouch) };
        Some(member.id) != remove && (member.public == own || is_known)
    };
    let (left, gone): (Vec<_>, Vec<_>) = list.into_iter().partition(stays);
    let next = grant.grown()?;
    let seat = |member: &Member| Ok((member.id, next.seat(&login.person, &member.public, space)?));
    let new = Rotate {
        was,
        epoch: next.ring.epoch(),
        remove: gone.iter().map(|member| member.id).collect(),
        seats: left.iter().map(seat).collect::<Result<BTreeMap<_, _>>>()?,
        label: label.seal(&next.ring, space)?,
    };
    login.api.tell(&format!("/spaces/{space}/rotate"), &new).await?;
    let roll: Vec<Bytes> = left.into_iter().map(|member| member.public).collect();
    let saving = login.store.save()?;
    let ring = next.seat(&login.person, &own, space)?.ring;
    saving.set_trust(space, &crate::trust::Trust { ring, roll_epoch: next.ring.epoch(), roll })?;
    saving.commit()
}
