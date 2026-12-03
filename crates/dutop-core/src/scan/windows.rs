//! Windows counterpart to descriptor-relative Unix traversal.
//! Validate directory identity before and after path-based enumeration/opening.
use super::Info;
use dutop_windows_fs as native;
use std::{
    ffi::{OsStr, OsString},
    fs::{self, File},
    io,
    path::Path,
    sync::atomic::AtomicBool,
};

pub(super) struct Directory(pub File);

fn metadata(file: &File) -> io::Result<Info> {
    let info = native::info(file)?;
    Ok(Info {
        identity: info.identity,
        size: info.allocated,
        links: info.links,
        folder: info.directory,
        symlink: info.reparse,
        modified_ns: info.modified_ns,
        changed_ns: info.changed_ns,
    })
}

impl Directory {
    pub fn open_root(path: &Path) -> io::Result<File> {
        let file = native::open(path)?;
        if !native::info(&file)?.directory {
            return Err(io::ErrorKind::NotADirectory.into());
        }
        Ok(file)
    }
    pub fn info(&self) -> io::Result<Info> {
        metadata(&self.0)
    }

    fn checked_path(&self) -> io::Result<std::path::PathBuf> {
        let path = native::path(&self.0)?;
        let current = native::open(&path)?;
        if metadata(&current)?.identity != self.info()?.identity || !metadata(&current)?.folder {
            return Err(io::Error::other("Directory changed during scan"));
        }
        Ok(path)
    }

    fn child(&self, name: &OsStr) -> io::Result<File> {
        let path = self.checked_path()?;
        let file = native::open(&path.join(name))?;
        if self.checked_path()? != path || native::path(&file)?.parent() != Some(path.as_path()) {
            return Err(io::Error::other("Directory changed during scan"));
        }
        Ok(file)
    }
    pub fn child_info(&self, name: &OsStr) -> io::Result<Info> {
        metadata(&self.child(name)?)
    }
    pub fn open_child(&self, name: &OsStr, expected: (u64, u128)) -> io::Result<Self> {
        let directory = Self(self.child(name)?);
        let info = directory.info()?;
        if !info.folder || info.identity != expected {
            return Err(io::Error::other("Directory changed during scan"));
        }
        Ok(directory)
    }
    pub fn children(
        &self,
        cancelled: &AtomicBool,
        skipped: &mut usize,
    ) -> io::Result<std::vec::IntoIter<OsString>> {
        let path = self.checked_path()?;
        let entries = fs::read_dir(&path)?.map(|entry| entry.map(|e| e.file_name()));
        let names = super::collect_names(entries, cancelled, skipped)?;
        if self.checked_path()? != path {
            return Err(io::Error::other("Directory changed during scan"));
        }
        Ok(names)
    }
}
