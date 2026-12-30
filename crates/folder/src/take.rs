use crate::base::Base;
use crate::disk::{Seen, hash};
use crate::kind::Kind;
use crate::names::lower;
use crate::pass::{Entry, Held, Pass, Why, frontiers, spot};
use crate::{Error, Result};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;
use vibesync::Doc;
use vibesync::loro::{ExportMode, LoroError};

const LARGEST: u64 = 256 * 1024 * 1024;
const PAST: usize = 20;
const PAUSE: Duration = Duration::from_secs(300);

fn merge(doc: &Doc, at: &str, kind: Kind, data: &[u8]) -> Result<Option<String>> {
    let main = doc.loro();
    if kind.render(main).is_some_and(|own| kind.is_same(&own, data)) {
        return Ok(Some(spot(doc)));
    }
    let Some(fork) = frontiers(at).and_then(|at| main.fork_at(&at).ok()) else { return Ok(None) };
    let before = fork.oplog_vv();
    kind.apply(&fork, data, false)?;
    let news = fork.export(ExportMode::updates(&before))?;
    doc.edit(|main| main.import(&news).map(drop).map_err(|error| LoroError::DecodeError(error.to_string().into())))?;
    let frontiers = fork.oplog_frontiers().encode();
    Ok(Some(frontiers.iter().map(|byte| format!("{byte:02x}")).collect()))
}

impl Pass<'_> {
    pub async fn take_in(&mut self) -> Result<()> {
        let mut missing = Vec::new();
        let known: BTreeSet<String> = self.memory.files.values().map(|base| lower(&base.path)).collect();
        for id in self.memory.files.keys().cloned().collect::<Vec<_>>() {
            let base = self.memory.files[&id].clone();
            let Some(seen) = self.disk.files.get(&lower(&base.path)).cloned() else {
                missing.push(id);
                continue;
            };
            if seen.path != base.path {
                self.moved(&id, &seen)?;
            }
            if seen.stamp != base.stamp {
                self.look(&id, &seen).await?;
            }
        }
        let mut fresh: BTreeMap<String, Seen> =
            self.disk.files.iter().filter(|(path, _)| !known.contains(*path)).map(|(path, seen)| (path.clone(), seen.clone())).collect();
        for id in missing {
            self.lost(&id, &mut fresh)?;
        }
        if self.may_edit {
            for seen in fresh.into_values() {
                if let Err(error) = self.add(&seen).await {
                    self.failed(&seen.path, error)?;
                }
            }
        }
        Ok(())
    }

    fn read(&mut self, seen: &Seen) -> Option<Vec<u8>> {
        if seen.stamp.size > LARGEST {
            self.skip(&seen.path, Why::Large);
            return None;
        }
        if let Some((stamp, since, why)) = self.cache.refused.get(&lower(&seen.path)).copied()
            && stamp == seen.stamp
            && since.elapsed() < PAUSE
        {
            self.skip(&seen.path, why);
            return None;
        }
        let full = self.full(&seen.path);
        let data = std::fs::read(&full).ok().filter(|_| seen.stamp.is_calm() && crate::disk::stamp(&full).is_ok_and(|now| now == seen.stamp));
        self.again |= data.is_none();
        data
    }

    fn moved(&mut self, id: &str, seen: &Seen) -> Result<()> {
        let Some(mut entry) = self.entries.get(id).cloned().filter(|_| self.may_edit) else { return Ok(()) };
        entry.path = seen.path.clone();
        entry.gone = None;
        self.put(id, entry)?;
        if let Some(base) = self.memory.files.get_mut(id) {
            (base.path, base.stamp, base.missed) = (seen.path.clone(), seen.stamp, false);
        }
        Ok(())
    }

    async fn look(&mut self, id: &str, seen: &Seen) -> Result<()> {
        let Some(data) = self.read(seen) else {
            self.busy.insert(id.into());
            return Ok(());
        };
        let new = hash(&data);
        if self.memory.files[id].hash != new {
            self.cache.clean.remove(id);
            if let Err(error) = self.changed(id, &seen.path, &data, &new).await {
                self.busy.insert(id.into());
                return self.failed(&seen.path, error);
            }
        }
        if let Some(base) = self.memory.files.get_mut(id) {
            base.stamp = seen.stamp;
        }
        Ok(())
    }

    async fn changed(&mut self, id: &str, path: &str, data: &[u8], new: &str) -> Result<()> {
        let Some(mut entry) = self.entries.get(id).cloned() else {
            self.memory.files.remove(id);
            return Ok(());
        };
        let base = self.memory.files[id].clone();
        if !self.may_edit {
            self.keep_copy(path, data)?;
            self.forget_content(id);
            return Ok(());
        }
        let kind = Kind::of(path, data);
        if kind != entry.kind {
            entry.gone = Some(self.ended(id, &entry)?);
            self.put(id, entry)?;
            self.memory.files.remove(id);
            return self.create(path, data, kind).await;
        }
        let mut at = String::new();
        if kind == Kind::File {
            let old = entry.file.clone().filter(|file| file.hash != base.hash);
            if old.is_some_and(|old| old.hash != new) {
                self.keep_copy(path, data)?;
                self.forget_content(id);
                return Ok(());
            }
            let mut from = entry.file.take().map(|file| file.from).unwrap_or_default();
            from.insert(0, base.hash.clone());
            from.truncate(PAST);
            entry.file = Some(self.upload(data, new, from).await?);
        } else {
            match merge(&self.doc(id)?, &base.at, kind, data)? {
                Some(next) => at = next,
                None => {
                    self.keep_copy(path, data)?;
                    self.forget_content(id);
                    return Ok(());
                }
            }
        }
        if entry.kind == Kind::File || entry.gone.take().is_some() {
            entry.gone = None;
            self.put(id, entry)?;
        }
        if let Some(base) = self.memory.files.get_mut(id) {
            (base.hash, base.at, base.mine) = (new.into(), at, true);
        }
        Ok(())
    }

    fn forget_content(&mut self, id: &str) {
        if let Some(base) = self.memory.files.get_mut(id) {
            (base.hash, base.at, base.mine) = (String::new(), String::new(), false);
        }
        self.cache.clean.remove(id);
    }

    async fn upload(&self, data: &[u8], hash: &str, from: Vec<String>) -> Result<Held> {
        let stored = self.sync.put_file(&self.options.space, data.to_vec()).await?;
        Ok(Held { stored, hash: hash.into(), from })
    }

    fn lost(&mut self, id: &str, fresh: &mut BTreeMap<String, Seen>) -> Result<()> {
        let base = self.memory.files[id].clone();
        let name = |path: &str| lower(path.rsplit('/').next().unwrap_or(path));
        let mut same: Vec<Seen> = fresh.values().filter(|seen| seen.stamp.size == base.stamp.size && !base.hash.is_empty()).cloned().collect();
        same.sort_by_key(|seen| name(&seen.path) != name(&base.path));
        same.retain(|seen| seen.stamp.size > 0 || name(&seen.path) == name(&base.path));
        for seen in same {
            if std::fs::read(self.full(&seen.path)).is_ok_and(|data| hash(&data) == base.hash) {
                if self.may_edit {
                    fresh.remove(&lower(&seen.path));
                    return self.moved(id, &seen);
                }
                break;
            }
        }
        if !self.may_edit {
            self.memory.files.remove(id);
            self.cache.clean.remove(id);
            return Ok(());
        }
        if !base.missed {
            if let Some(base) = self.memory.files.get_mut(id) {
                base.missed = true;
            }
            self.busy.insert(id.into());
            self.again = true;
            return Ok(());
        }
        if let Some(mut entry) = self.entries.get(id).cloned() {
            if entry.kind == Kind::File || base.at == spot(&self.doc(id)?) {
                entry.gone = Some(if entry.kind == Kind::File { base.hash.clone() } else { self.ended(id, &entry)? });
                self.put(id, entry)?;
            }
        }
        self.memory.files.remove(id);
        self.cache.clean.remove(id);
        Ok(())
    }

    async fn add(&mut self, seen: &Seen) -> Result<()> {
        let Some(data) = self.read(seen) else { return Ok(()) };
        let key = lower(&seen.path);
        let mut own = None;
        let rivals = self.entries.iter().filter(|(id, entry)| lower(&entry.path) == key && !self.memory.files.contains_key(*id));
        for (id, entry) in rivals.map(|(id, entry)| (id.clone(), entry.clone())).collect::<Vec<_>>() {
            if self.is_alive(&id, &entry)? {
                own = Some((id, entry));
                break;
            }
        }
        match own {
            Some((id, entry)) => self.adopt(&id, entry, seen, &data).await,
            None => self.create(&seen.path, &data, Kind::of(&seen.path, &data)).await,
        }
    }

    async fn adopt(&mut self, id: &str, entry: Entry, seen: &Seen, data: &[u8]) -> Result<()> {
        let mut base = Base { path: seen.path.clone(), stamp: seen.stamp, hash: hash(data), ..Base::default() };
        if entry.kind == Kind::File {
            if entry.file.is_none_or(|file| file.hash != base.hash) {
                self.keep_copy(&seen.path, data)?;
                base.hash = String::new();
            }
            self.memory.files.insert(id.into(), base);
            return Ok(());
        }
        let doc = self.doc(id)?;
        let Some(shared) = entry.kind.render(doc.loro()) else {
            self.again = true;
            return Ok(());
        };
        base.at = spot(&doc);
        if !entry.kind.is_same(&shared, data) {
            if entry.kind == Kind::Text || Kind::of(&seen.path, data) != entry.kind {
                self.keep_copy(&seen.path, data)?;
            } else {
                let mut done = Ok(());
                doc.edit(|loro| {
                    done = entry.kind.apply(loro, data, true);
                    Ok(())
                })?;
                done?;
            }
            (base.at, base.hash) = (String::new(), String::new());
        }
        self.memory.files.insert(id.into(), base);
        Ok(())
    }

    async fn create(&mut self, path: &str, data: &[u8], kind: Kind) -> Result<()> {
        let id = self.name_for(path, kind)?;
        let mut base = Base { path: path.into(), hash: hash(data), mine: true, ..Base::default() };
        base.stamp = self.disk.files.get(&lower(path)).map(|seen| seen.stamp).unwrap_or_default();
        let mut entry = Entry { path: path.into(), kind, gone: None, file: None };
        if kind == Kind::File {
            entry.file = Some(self.upload(data, &base.hash, Vec::new()).await?);
        } else {
            let (doc, mut done) = (self.doc(&id)?, Ok::<_, Error>(()));
            let fill = kind.render(doc.loro()).is_some();
            doc.edit(|loro| {
                done = kind.apply(loro, data, fill);
                Ok(())
            })?;
            done?;
            base.at = if fill { String::new() } else { spot(&doc) };
        }
        self.put(&id, entry)?;
        self.memory.files.insert(id, base);
        Ok(())
    }
}
