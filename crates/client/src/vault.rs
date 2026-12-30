use crate::error::Result;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use vibesync_keys::Bytes;
use vibesync_talk::account::Me;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    pub server: String,
    pub token: String,
    pub person: Bytes,
    pub me: Me,
}

pub struct Vault(PathBuf);

pub fn usual() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").or_else(|| std::env::var_os("XDG_DATA_HOME")).map(PathBuf::from);
    let base = base.or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")));
    base.unwrap_or_default().join("VibeSync").join("account.bin")
}

pub fn write(path: &Path, data: &[u8]) -> Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let part = path.with_added_extension(format!("{}.part", std::process::id()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&part)?;
    std::io::Write::write_all(&mut file, data)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&part, path)?;
    Ok(())
}

impl Vault {
    pub fn new(path: PathBuf) -> Self {
        Self(path)
    }

    pub fn load(&self) -> Option<Kept> {
        let data = guard::open(&std::fs::read(&self.0).ok()?)?;
        vibesync_talk::unpack(&data)
    }

    pub fn save(&self, kept: &Kept) -> Result<()> {
        write(&self.0, &guard::seal(&vibesync_talk::pack(kept))?)
    }

    pub fn clear(&self) {
        let _ = std::fs::remove_file(&self.0);
    }

    pub fn stamp(&self) -> Option<SystemTime> {
        std::fs::metadata(&self.0).ok()?.modified().ok()
    }
}

#[cfg(windows)]
mod guard {
    use crate::error::{Error, Result};
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData};

    fn run(data: &[u8], close: bool) -> Option<Vec<u8>> {
        let input = CRYPT_INTEGER_BLOB { cbData: data.len().try_into().ok()?, pbData: data.as_ptr().cast_mut() };
        let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
        let flags = CRYPTPROTECT_UI_FORBIDDEN;
        let done = unsafe {
            if close {
                CryptProtectData(&input, null(), null(), null(), null(), flags, &mut out)
            } else {
                CryptUnprotectData(&input, null_mut(), null(), null(), null(), flags, &mut out)
            }
        };
        if done == 0 || out.pbData.is_null() {
            return None;
        }
        let copy = unsafe { std::slice::from_raw_parts(out.pbData, out.cbData as usize) }.to_vec();
        unsafe { LocalFree(out.pbData.cast()) };
        Some(copy)
    }

    pub fn seal(data: &[u8]) -> Result<Vec<u8>> {
        run(data, true).ok_or_else(|| Error::local("Windows did not protect the account"))
    }

    pub fn open(data: &[u8]) -> Option<Vec<u8>> {
        run(data, false)
    }
}

#[cfg(not(windows))]
mod guard {
    use crate::error::Result;

    pub fn seal(data: &[u8]) -> Result<Vec<u8>> {
        Ok(data.to_vec())
    }

    pub fn open(data: &[u8]) -> Option<Vec<u8>> {
        Some(data.to_vec())
    }
}
