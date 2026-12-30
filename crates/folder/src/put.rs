use crate::base::Base;
use crate::disk::{self, hash};
use crate::kind::Kind;
use crate::names::{assign, is_safe, lower};
use crate::pass::{Entry, Note, Pass, Why, spot};
use crate::{Error, Result};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

const AGAIN: Duration = Duration::from_secs(600);

impl Pass<'_> {
    pub async fn hand_out(&mut self) -> Result<()> {
        let targets = self.targets()?;
        for id in self.memory.files.keys().filter(|id| !targets.contains_key(*id)).cloned().collect::<Vec<_>>() {
            self.drop_file(&id)?;
        }
        self.arrange(&targets)?;
        for (id, path) in &targets {
            if self.busy.contains(id) || self.cache.clean.contains(id) || self.memory.files.get(id).is_some_and(|base| base.path != *path) {
                continue;
            }
            let entry = self.entries[id].clone();
            let is_known = |(hash, when): &(String, Instant)| when.elapsed() < AGAIN && entry.file.as_ref().is_some_and(|file| file.hash == *hash);
            if self.cache.damaged.get(id).is_some_and(is_known) {
                continue;
            }
            let done = if entry.kind == Kind::File { self.fetch(id, path, &entry).await } else { self.render(id, path, entry.kind) };
            match done {
                Ok(true) if entry.kind != Kind::File => drop(self.cache.clean.insert(id.clone())),
                Ok(_) => {}
                Err(Error::Sync(vibesync::Error::Keys(_) | vibesync::Error::Name)) => {
                    let hash = entry.file.map(|file| file.hash).unwrap_or_default();
                    self.cache.damaged.insert(id.clone(), (hash, Instant::now()));
                    self.skip(path, Why::Damaged);
                }
                Err(error) => self.failed(path, error)?,
            }
        }
        Ok(())
    }

    fn targets(&mut self) -> Result<BTreeMap<String, String>> {
        let (mut wanted, mut odd) = (Vec::new(), Vec::new());
        for (id, entry) in self.entries.clone() {
            if !is_safe(&entry.path) || !vibesync::is_id(&id) {
                odd.push(entry.path.clone());
            } else if self.is_alive(&id, &entry)? {
                wanted.push((id.clone(), entry.path.clone()));
            }
        }
        odd.iter().for_each(|path| self.skip(path, Why::Name));
        let mut targets: BTreeMap<String, String> = assign(&wanted, &self.options.conflict).into_iter().collect();
        let clashes: Vec<(String, String)> =
            targets.iter().filter(|(id, path)| self.entries[*id].path != **path).map(|(id, path)| (id.clone(), path.clone())).collect();
        for (id, path) in clashes.iter().take(if self.may_edit { usize::MAX } else { 0 }) {
            let mut entry = self.entries[id].clone();
            let first = targets.iter().find(|(own, path)| *own != id && lower(path) == lower(&entry.path)).map(|(id, _)| id.clone());
            if first.is_some_and(|first| self.is_twin(id, &first).unwrap_or(false)) {
                entry.gone = Some(self.ended(id, &entry)?);
                targets.remove(id);
                self.put(id, entry)?;
            } else {
                self.notes.push(Note::Conflict { path: entry.path.clone(), copy: path.clone() });
                entry.path = path.clone();
                self.put(id, entry)?;
            }
        }
        Ok(targets)
    }

    fn is_twin(&self, id: &str, other: &str) -> Result<bool> {
        let (one, two) = (&self.entries[id], &self.entries[other]);
        if one.kind != two.kind {
            return Ok(false);
        }
        if one.kind == Kind::File {
            return Ok(one.file.as_ref().map(|file| &file.hash) == two.file.as_ref().map(|file| &file.hash));
        }
        let (one, two) = (one.kind.render(self.doc(id)?.loro()), two.kind.render(self.doc(other)?.loro()));
        Ok(one.is_some() && one == two)
    }

    fn is_untouched(&self, base: &Base) -> bool {
        disk::stamp(&self.full(&base.path)).is_ok_and(|now| now == base.stamp)
    }

    fn drop_file(&mut self, id: &str) -> Result<()> {
        let base = self.memory.files[id].clone();
        let full = self.full(&base.path);
        if full.exists() {
            if self.busy.contains(id) || !self.is_untouched(&base) {
                self.again = true;
                return Ok(());
            }
            if let Err(error) = (self.options.remove)(&full) {
                return self.failed(&base.path, error.into());
            }
            disk::prune(&self.options.root, &full);
            self.disk.files.remove(&lower(&base.path));
            self.notes.push(Note::Removed(base.path));
        }
        self.memory.files.remove(id);
        self.cache.clean.remove(id);
        Ok(())
    }

    fn arrange(&mut self, targets: &BTreeMap<String, String>) -> Result<()> {
        let mut movers: Vec<String> = targets
            .iter()
            .filter(|(id, path)| self.memory.files.get(*id).is_some_and(|base| base.path != **path))
            .map(|(id, _)| id.clone())
            .collect();
        movers.retain(|id| !self.busy.contains(id) && self.is_untouched(&self.memory.files[id]));
        loop {
            let before = movers.len();
            let mut left = Vec::new();
            for id in movers {
                let (from, to) = (self.memory.files[&id].path.clone(), targets[&id].clone());
                if lower(&from) != lower(&to) && self.full(&to).exists() {
                    left.push(id);
                } else if let Err(error) = disk::rename(&self.options.root, &from, &to) {
                    self.failed(&from, error)?;
                } else {
                    self.settle_move(&id, from, to);
                }
            }
            movers = left;
            if movers.is_empty() || movers.len() == before {
                break;
            }
        }
        self.trade(movers, targets)
    }

    fn settle_move(&mut self, id: &str, from: String, to: String) {
        if let Some(mut seen) = self.disk.files.remove(&lower(&from)) {
            seen.path = to.clone();
            self.disk.files.insert(lower(&to), seen);
        }
        if let Some(base) = self.memory.files.get_mut(id) {
            base.path = to.clone();
        }
        self.notes.push(Note::Moved { from, to });
    }

    fn trade(&mut self, movers: Vec<String>, targets: &BTreeMap<String, String>) -> Result<()> {
        let places: Vec<String> = movers.iter().map(|id| lower(&self.memory.files[id].path)).collect();
        if movers.is_empty() || !movers.iter().all(|id| places.contains(&lower(&targets[id]))) {
            self.again |= !movers.is_empty();
            return Ok(());
        }
        let read = |id: &String| std::fs::read(self.full(&self.memory.files[id].path));
        let all: Vec<Vec<u8>> = movers.iter().map(read).collect::<std::io::Result<_>>()?;
        for (id, data) in movers.iter().zip(all) {
            let stamp = disk::write(&self.options.root, &targets[id], &data, disk::stamp(&self.full(&targets[id])).ok())?;
            if let Some(base) = self.memory.files.get_mut(id) {
                let from = std::mem::replace(&mut base.path, targets[id].clone());
                base.stamp = stamp;
                self.notes.push(Note::Moved { from, to: targets[id].clone() });
            }
        }
        Ok(())
    }

    fn is_blocked(&mut self, id: &str, path: &str, new: impl Fn(&[u8]) -> bool) -> Result<bool> {
        let full = self.full(path);
        if !full.exists() {
            return Ok(false);
        }
        let fine = match self.memory.files.get(id) {
            Some(base) => self.is_untouched(base),
            None if self.may_edit => false,
            None => {
                let data = std::fs::read(&full)?;
                if !new(&data) {
                    self.keep_copy(path, &data)?;
                    self.again = false;
                }
                true
            }
        };
        self.again |= !fine;
        Ok(!fine)
    }

    fn write(&mut self, id: &str, path: &str, data: &[u8], at: String) -> Result<()> {
        let old = match self.memory.files.get(id) {
            Some(base) if self.full(path).exists() => Some(base.stamp),
            Some(_) => None,
            None => disk::stamp(&self.full(path)).ok(),
        };
        let stamp = disk::write(&self.options.root, path, data, old)?;
        self.disk.files.insert(lower(path), disk::Seen { path: path.into(), stamp });
        self.memory.files.insert(id.into(), Base { path: path.into(), stamp, hash: hash(data), at, ..Base::default() });
        self.notes.push(Note::Written(path.into()));
        Ok(())
    }

    fn render(&mut self, id: &str, path: &str, kind: Kind) -> Result<bool> {
        let doc = self.doc(id)?;
        let at = spot(&doc);
        let base = self.memory.files.get(id).cloned();
        if base.as_ref().is_some_and(|base| base.at == at && !base.hash.is_empty()) {
            return Ok(true);
        }
        let Some(data) = kind.render(doc.loro()) else { return Ok(false) };
        if self.is_blocked(id, path, |own| kind.is_same(own, &data))? {
            return Ok(false);
        }
        if base.is_some_and(|base| !base.hash.is_empty()) && std::fs::read(self.full(path)).is_ok_and(|own| kind.is_same(&own, &data)) {
            if let Some(base) = self.memory.files.get_mut(id) {
                base.at = at;
            }
            return Ok(true);
        }
        self.write(id, path, &data, at)?;
        Ok(true)
    }

    async fn fetch(&mut self, id: &str, path: &str, entry: &Entry) -> Result<bool> {
        let Some(file) = &entry.file else { return Ok(false) };
        let base = self.memory.files.get(id).cloned().unwrap_or_default();
        if base.hash == file.hash {
            return Ok(true);
        }
        let data = self.sync.get_file(&self.options.space, &file.stored).await?;
        if hash(&data) != file.hash {
            return Err(Error::Sync(vibesync::Error::Refused(vibesync::Fault::Missing, None)));
        }
        if self.is_blocked(id, path, |own| own == data)? {
            return Ok(false);
        }
        if base.mine && !base.hash.is_empty() && !file.from.contains(&base.hash) {
            let own = std::fs::read(self.full(path))?;
            self.keep_copy(path, &own)?;
        }
        self.write(id, path, &data, String::new())?;
        Ok(true)
    }
}
