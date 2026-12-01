//! Per-user, disposable observations. A cached result never proves freshness.
mod query;
mod storage;
mod update;
use crate::{report::Report, scan::observer::FileIdentity};
use std::{
    env, fmt, fs, io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
pub use storage::{Cache, GenerationWriter};
pub use update::History;

pub type CacheResult<T> = Result<T, CacheError>;
pub type GenerationId = String;

#[derive(Debug)]
pub enum CacheError {
    Miss,
    Invalid(String),
    Busy,
    Budget,
    Io(io::Error),
    Sql(rusqlite::Error),
}
impl fmt::Display for CacheError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Miss => write!(
                f,
                "No compatible cached observation; run dutop without --cached first"
            ),
            Self::Invalid(s) => write!(f, "Unusable cache: {s}"),
            Self::Busy => write!(f, "Cache writer is busy; scanning without caching"),
            Self::Budget => write!(
                f,
                "Cache size limit reached; this observation was not saved"
            ),
            Self::Io(e) => write!(f, "Cache: {e}"),
            Self::Sql(e) => write!(f, "Cache database: {e}"),
        }
    }
}
impl std::error::Error for CacheError {}
impl From<io::Error> for CacheError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}
impl From<rusqlite::Error> for CacheError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Sql(e)
    }
}

#[derive(Debug, Clone)]
pub struct CacheConfig {
    pub directory: PathBuf,
    pub max_bytes: u64,
    pub max_staging_bytes: u64,
    pub lock_wait: Duration,
}
impl CacheConfig {
    pub fn discover() -> io::Result<Self> {
        let home = || {
            env::var_os("HOME")
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
                .ok_or_else(|| io::Error::other("HOME is unavailable"))
        };
        #[cfg(target_os = "macos")]
        let directory = home()?.join("Library/Caches/dutop");
        #[cfg(not(target_os = "macos"))]
        let directory = match env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
        {
            Some(path) => path,
            None => home()?.join(".cache"),
        }
        .join("dutop");
        Ok(Self {
            directory,
            max_bytes: 256 * 1024 * 1024,
            max_staging_bytes: 256 * 1024 * 1024,
            lock_wait: Duration::from_millis(200),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RootStamp {
    pub path: PathBuf,
    pub identity: FileIdentity,
    pub birth_ns: Option<u128>,
}
impl RootStamp {
    pub fn read(path: &Path) -> io::Result<Self> {
        let path = fs::canonicalize(path)?;
        let metadata = fs::metadata(&path)?;
        if !metadata.is_dir() {
            return Err(io::ErrorKind::NotADirectory.into());
        }
        Ok(Self {
            path,
            identity: FileIdentity {
                device: metadata.dev(),
                inode: metadata.ino(),
            },
            birth_ns: metadata
                .created()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_nanos()),
        })
    }
}

#[derive(Debug)]
pub struct CacheInfo {
    pub directory: PathBuf,
    pub committed_bytes: u64,
    pub staging_bytes: u64,
    pub snapshots: usize,
}

#[derive(Debug)]
pub struct CachedReport {
    pub report: Report,
    pub generation: GenerationId,
    pub observed_at: SystemTime,
}

pub(crate) fn stamp(time: SystemTime) -> String {
    time.duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
        .to_string()
}
pub(crate) fn number(n: u64) -> CacheResult<i64> {
    i64::try_from(n).map_err(|_| CacheError::Invalid("allocation outside SQLite range".into()))
}
