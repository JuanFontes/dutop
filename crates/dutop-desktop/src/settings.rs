use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub roots: Vec<PathBuf>,
    pub top: usize,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            roots: vec![],
            top: 10,
        }
    }
}

impl Settings {
    pub fn location() -> Option<PathBuf> {
        #[cfg(windows)]
        let root = std::env::var_os("LOCALAPPDATA").map(PathBuf::from)?;
        #[cfg(not(windows))]
        let root = std::env::var_os("HOME").map(PathBuf::from)?.join(".config");
        Some(root.join("dutop-desktop/settings.json"))
    }
    pub fn load(path: &Path) -> Self {
        let mut result: Self = fs::read(path)
            .ok()
            .filter(|data| data.len() <= 1024 * 1024)
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_default();
        result.top = result.top.clamp(1, 99);
        result.roots.truncate(12);
        result
    }
    pub fn remember(&mut self, path: PathBuf) {
        self.roots.retain(|root| root != &path);
        self.roots.insert(0, path);
        self.roots.truncate(12);
    }
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let parent = path
            .parent()
            .ok_or_else(|| io::Error::other("Settings path needs a parent"))?;
        fs::create_dir_all(parent)?;
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        file.write_all(&serde_json::to_vec_pretty(self)?)?;
        file.as_file().sync_all()?;
        file.persist(path).map_err(|e| e.error)?;
        Ok(())
    }
}
