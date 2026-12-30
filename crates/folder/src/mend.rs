use crate::Result;
use crate::disk::hash;
use crate::pass::Pass;
use std::collections::BTreeSet;

impl Pass<'_> {
    fn parts(&self) -> Vec<String> {
        self.entries.values().filter_map(|entry| entry.file.as_ref()).flat_map(|file| file.stored.parts.clone()).collect()
    }

    pub async fn mend(&mut self) -> Result<()> {
        let space = &self.options.space;
        let missing: BTreeSet<String> = self.sync.missing_files(space, self.parts()).await?.into_iter().collect();
        let broken = |file: &crate::pass::Held| file.stored.parts.iter().any(|part| missing.contains(part));
        let broken: Vec<String> =
            self.entries.iter().filter(|(_, entry)| entry.file.as_ref().is_some_and(broken)).map(|(id, _)| id.clone()).collect();
        for id in broken {
            let (mut entry, Some(base)) = (self.entries[&id].clone(), self.memory.files.get(&id)) else { continue };
            let Some(file) = entry.file.as_mut().filter(|file| file.hash == base.hash) else { continue };
            let Some(data) = std::fs::read(self.full(&base.path)).ok().filter(|data| hash(data) == file.hash) else { continue };
            file.stored = self.sync.put_file(space, data).await?;
            self.put(&id, entry)?;
        }
        if self.is_owner && self.sync.is_sent() {
            self.sync.sweep_files(space, self.parts()).await?;
        }
        Ok(())
    }
}
