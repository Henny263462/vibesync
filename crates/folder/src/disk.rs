use crate::Result;
use crate::names::{is_hidden, is_safe, lower};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io::{Error, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const PARTIAL: &str = ".vibesync-tmp";
const CALM: Duration = Duration::from_millis(250);
const DEEPEST: usize = 24;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stamp {
    pub size: u64,
    pub time: u64,
}

#[derive(Clone, Debug)]
pub struct Seen {
    pub path: String,
    pub stamp: Stamp,
}

#[derive(Default)]
pub struct Disk {
    pub files: BTreeMap<String, Seen>,
    pub odd: Vec<String>,
}

pub fn hash(data: &[u8]) -> String {
    Sha256::digest(data)[..16].iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn stamp(path: &Path) -> std::io::Result<Stamp> {
    let about = fs::symlink_metadata(path)?;
    if !about.is_file() {
        return Err(ErrorKind::InvalidInput.into());
    }
    let time = about.modified()?.duration_since(UNIX_EPOCH).map_or(0, |time| time.as_nanos() as u64);
    Ok(Stamp { size: about.len(), time })
}

impl Stamp {
    pub fn is_calm(self) -> bool {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        now.saturating_sub(Duration::from_nanos(self.time)) > CALM || self.time > now.as_nanos() as u64 + 1_000_000_000
    }
}

impl Disk {
    pub fn scan(root: &Path) -> Result<Self> {
        let mut disk = Self::default();
        disk.walk(root, "", 0)?;
        Ok(disk)
    }

    fn walk(&mut self, folder: &Path, at: &str, deep: usize) -> Result<()> {
        for entry in fs::read_dir(folder)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let kind = entry.file_type()?;
            if is_hidden(&name) || kind.is_symlink() {
                continue;
            }
            let path = if at.is_empty() { name } else { format!("{at}/{name}") };
            if kind.is_dir() && deep < DEEPEST {
                self.walk(&entry.path(), &path, deep + 1)?;
            } else if !is_safe(&path) || kind.is_dir() {
                self.odd.push(path);
            } else if let Ok(stamp) = stamp(&entry.path()) {
                self.files.insert(lower(&path), Seen { path, stamp });
            }
        }
        Ok(())
    }
}

fn place(root: &Path, path: &str) -> Result<PathBuf> {
    let refused = || Error::new(ErrorKind::PermissionDenied, "the path leaves the folder");
    if !is_safe(path) {
        return Err(refused().into());
    }
    let full = path.split('/').fold(root.to_owned(), |full, name| full.join(name));
    let folder = full.parent().ok_or_else(refused)?;
    let mut above = folder;
    while !above.exists() {
        above = above.parent().ok_or_else(refused)?;
    }
    let real = |path: &Path| -> std::io::Result<bool> {
        let (path, root) = (path.canonicalize()?, root.canonicalize()?);
        let inside = path.strip_prefix(root).map_err(|_| refused())?;
        Ok(inside.components().all(|part| !is_hidden(&part.as_os_str().to_string_lossy())))
    };
    if !real(above)? || (full.exists() && !real(&full)?) {
        return Err(refused().into());
    }
    fs::create_dir_all(folder)?;
    Ok(full)
}

fn swap(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut last = Ok(());
    for wait in [0, 15, 40, 90, 200] {
        std::thread::sleep(Duration::from_millis(wait));
        last = fs::rename(from, to);
        if last.is_ok() {
            break;
        }
    }
    last
}

pub fn write(root: &Path, path: &str, data: &[u8], old: Option<Stamp>) -> Result<Stamp> {
    let full = place(root, path)?;
    let name = full.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let part = full.with_file_name(format!(".{name}{PARTIAL}"));
    let mut file = fs::File::create(&part)?;
    file.write_all(data)?;
    file.sync_all()?;
    drop(file);
    let made = stamp(&part)?;
    let done = if stamp(&full).ok() == old { swap(&part, &full) } else { Err(ErrorKind::AlreadyExists.into()) };
    if let Err(error) = done {
        let _ = fs::remove_file(&part);
        return Err(error.into());
    }
    Ok(made)
}

pub fn rename(root: &Path, from: &str, to: &str) -> Result<()> {
    let (from, to) = (place(root, from)?, place(root, to)?);
    swap(&from, &to)?;
    prune(root, &from);
    Ok(())
}

pub fn prune(root: &Path, gone: &Path) {
    let mut folder = gone.parent();
    while let Some(own) = folder.filter(|own| *own != root && own.starts_with(root)) {
        if fs::remove_dir(own).is_err() {
            break;
        }
        folder = own.parent();
    }
}
