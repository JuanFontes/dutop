use super::*;
use crate::{
    report::EntryKind,
    scan::observer::{ScanEvent, ScanObserver},
};
use rusqlite::{Connection, OpenFlags, params};
use rustix::fs::{FlockOperation, Mode, OFlags, flock, open};
use std::{
    ffi::OsStr,
    os::unix::{
        ffi::OsStrExt,
        fs::{DirBuilderExt, PermissionsExt},
    },
    thread,
    time::Instant,
};
use tempfile::NamedTempFile;

const APPLICATION_ID: i64 = 0x44555450;
pub(crate) const SCHEMA: i64 = 2;

pub struct Cache {
    pub(crate) config: CacheConfig,
}

pub struct GenerationWriter {
    pub(super) connection: Connection,
    pub(super) temporary: NamedTempFile,
    _lock: fs::File,
    pub(super) root: RootStamp,
    pub(super) failure: Option<CacheError>,
    pub(super) root_finished: bool,
    pub(super) last_id: u64,
}

pub(crate) fn read_connection(path: &Path) -> CacheResult<Connection> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY
        | OpenFlags::SQLITE_OPEN_NO_MUTEX
        | OpenFlags::SQLITE_OPEN_NOFOLLOW;
    let connection = Connection::open_with_flags(path, flags)?;
    let app: i64 = connection.pragma_query_value(None, "application_id", |r| r.get(0))?;
    let version: i64 = connection.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if app != APPLICATION_ID || version != SCHEMA {
        return Err(CacheError::Invalid("unknown snapshot format".into()));
    }
    Ok(connection)
}

pub(crate) fn managed(path: &Path) -> bool {
    reserved(path, "snapshot-")
}

fn reserved(path: &Path, prefix: &str) -> bool {
    path.file_name()
        .and_then(OsStr::to_str)
        .and_then(|s| s.strip_prefix(prefix))
        .and_then(|s| s.strip_suffix(".db"))
        .is_some_and(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_alphanumeric()))
}

impl Cache {
    pub fn open(mut config: CacheConfig) -> CacheResult<Self> {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&config.directory)?;
        let metadata = fs::symlink_metadata(&config.directory)?;
        if !metadata.is_dir()
            || metadata.uid() != rustix::process::geteuid().as_raw()
            || metadata.mode() & 0o077 != 0
        {
            return Err(CacheError::Invalid(
                "cache directory must be private and owned by the current user".into(),
            ));
        }
        config.directory = fs::canonicalize(&config.directory)?;
        Ok(Self { config })
    }

    fn lock(&self) -> CacheResult<fs::File> {
        let file: fs::File = open(
            self.config.directory.join("writer.lock"),
            OFlags::CREATE | OFlags::RDWR | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        )
        .map_err(io::Error::from)?
        .into();
        let start = Instant::now();
        loop {
            match flock(&file, FlockOperation::NonBlockingLockExclusive) {
                Ok(()) => return Ok(file),
                Err(e) if e == rustix::io::Errno::WOULDBLOCK => {
                    if start.elapsed() >= self.config.lock_wait {
                        return Err(CacheError::Busy);
                    }
                    thread::sleep(Duration::from_millis(5).min(self.config.lock_wait));
                }
                Err(e) => return Err(io::Error::from(e).into()),
            }
        }
    }

    pub(crate) fn snapshots(&self) -> CacheResult<Vec<(PathBuf, fs::Metadata)>> {
        let mut snapshots = Vec::new();
        for entry in fs::read_dir(&self.config.directory)? {
            let entry = entry?;
            if managed(&entry.path()) && entry.file_type()?.is_file() {
                snapshots.push((entry.path(), entry.metadata()?));
            }
        }
        snapshots.sort_by_key(|(_, m)| m.modified().unwrap_or(UNIX_EPOCH));
        Ok(snapshots)
    }

    pub fn info(&self) -> CacheResult<CacheInfo> {
        let mut info = CacheInfo {
            directory: self.config.directory.clone(),
            committed_bytes: 0,
            staging_bytes: 0,
            snapshots: 0,
        };
        for (_, metadata) in self.snapshots()? {
            info.committed_bytes = info.committed_bytes.saturating_add(metadata.len());
            info.snapshots += 1;
        }
        for entry in fs::read_dir(&self.config.directory)? {
            let entry = entry?;
            if entry.file_type()?.is_file() && reserved(&entry.path(), ".staging-") {
                info.staging_bytes += entry.metadata()?.len();
            }
        }
        Ok(info)
    }

    pub fn clear(&mut self) -> CacheResult<()> {
        let _lock = self.lock()?;
        for (path, _) in self.snapshots()? {
            fs::remove_file(path)?;
        }
        self.clean_staging()?;
        Ok(())
    }

    fn clean_staging(&self) -> CacheResult<()> {
        for entry in fs::read_dir(&self.config.directory)? {
            let entry = entry?;
            if entry.file_type()?.is_file() && reserved(&entry.path(), ".staging-") {
                fs::remove_file(entry.path())?;
            }
        }
        Ok(())
    }

    pub fn begin(
        &mut self,
        root: &RootStamp,
        started_at: SystemTime,
    ) -> CacheResult<GenerationWriter> {
        let lock = self.lock()?;
        self.clean_staging()?;
        // Recover interrupted promotion/eviction before reserving another stage.
        let mut used = self.info()?.committed_bytes;
        for (path, metadata) in self.snapshots()? {
            if used <= self.config.max_bytes {
                break;
            }
            fs::remove_file(path)?;
            used = used.saturating_sub(metadata.len());
        }
        let info = self.info()?;
        let combined_limit = self
            .config
            .max_bytes
            .saturating_add(self.config.max_staging_bytes);
        let available = self
            .config
            .max_staging_bytes
            .saturating_sub(info.staging_bytes)
            .min(
                combined_limit
                    .saturating_sub(info.committed_bytes)
                    .saturating_sub(info.staging_bytes),
            );
        if available < 32768 {
            return Err(CacheError::Budget);
        }
        let temporary = tempfile::Builder::new()
            .prefix(".staging-")
            .suffix(".db")
            .rand_bytes(6)
            .tempfile_in(&self.config.directory)?;
        fs::set_permissions(temporary.path(), fs::Permissions::from_mode(0o600))?;
        let connection = Connection::open(temporary.path())?;
        connection.execute_batch(&format!("PRAGMA page_size=4096; PRAGMA max_page_count={}; PRAGMA journal_mode=OFF; PRAGMA synchronous=OFF; PRAGMA cache_size=-1024; PRAGMA temp_store=MEMORY; PRAGMA application_id={APPLICATION_ID}; PRAGMA user_version={SCHEMA};", available / 4096))?;
        connection.execute_batch("CREATE TABLE snapshot(root BLOB NOT NULL, device BLOB NOT NULL, inode BLOB NOT NULL, birth TEXT, started TEXT NOT NULL, finished TEXT, total INTEGER, last_full TEXT); CREATE TABLE cursors(volume BLOB NOT NULL, event BLOB NOT NULL); CREATE TABLE entries(id INTEGER PRIMARY KEY, parent INTEGER, name BLOB NOT NULL, kind INTEGER NOT NULL, device BLOB NOT NULL, inode BLOB NOT NULL, allocated INTEGER NOT NULL, links BLOB NOT NULL, modified TEXT NOT NULL, changed TEXT NOT NULL, total INTEGER, done INTEGER NOT NULL DEFAULT 0, traversed INTEGER NOT NULL DEFAULT 0, last_id INTEGER, scan_order INTEGER); CREATE INDEX children ON entries(parent,name); CREATE INDEX folder_children ON entries(parent) WHERE kind=0; CREATE INDEX identities ON entries(device,inode); CREATE INDEX traversal ON entries(scan_order); BEGIN;")?;
        connection.execute(
            "INSERT INTO snapshot(root,device,inode,birth,started) VALUES(?1,?2,?3,?4,?5)",
            params![
                root.path.as_os_str().as_bytes(),
                root.identity.device.to_be_bytes().as_slice(),
                root.identity.inode.to_be_bytes().as_slice(),
                root.birth_ns.map(|n| n.to_string()),
                stamp(started_at)
            ],
        )?;
        Ok(GenerationWriter {
            connection,
            temporary,
            _lock: lock,
            root: root.clone(),
            failure: None,
            root_finished: false,
            last_id: 0,
        })
    }

    pub fn publish(
        &mut self,
        mut writer: GenerationWriter,
        report: &Report,
        finished_at: SystemTime,
    ) -> CacheResult<GenerationId> {
        if let Some(error) = writer.failure.take() {
            return Err(error);
        }
        if report.partial
            || !writer.root_finished
            || RootStamp::read(&writer.root.path)? != writer.root
        {
            return Err(CacheError::Invalid(
                "incomplete or replaced root; previous observation retained".into(),
            ));
        }
        writer.connection.execute(
            "UPDATE snapshot SET finished=?1,total=?2,last_full=coalesce(last_full,?1)",
            params![stamp(finished_at), number(report.total)?],
        )?;
        writer.connection.execute_batch("COMMIT;")?;
        writer.temporary.as_file().sync_all()?;
        let size = writer.temporary.as_file().metadata()?.len();
        if size > self.config.max_bytes {
            return Err(CacheError::Budget);
        }
        let old = self.snapshots()?;
        let mut used = self.info()?.committed_bytes;
        let id = format!(
            "snapshot-{}.db",
            writer
                .temporary
                .path()
                .file_stem()
                .unwrap()
                .to_string_lossy()
                .trim_start_matches(".staging-")
        );
        let destination = self.config.directory.join(&id);
        // The staged database is complete and closed before its name becomes visible.
        drop(writer.connection);
        writer
            .temporary
            .persist_noclobber(&destination)
            .map_err(|e| CacheError::Io(e.error))?;
        fs::File::open(&self.config.directory)?.sync_all()?;
        // Keep every previous observation until the new one has a durable name.
        // Promotion temporarily uses the already reserved staging allowance.
        for (path, metadata) in old {
            if used.saturating_add(size) <= self.config.max_bytes {
                break;
            }
            fs::remove_file(&path)?;
            used = used.saturating_sub(metadata.len());
        }
        fs::File::open(&self.config.directory)?.sync_all()?;
        Ok(id)
    }
}

impl GenerationWriter {
    pub(crate) fn error(&self) -> Option<&CacheError> {
        self.failure.as_ref()
    }

    pub(super) fn record(&mut self, event: &ScanEvent) -> CacheResult<()> {
        match event {
            ScanEvent::Entry(entry) => {
                self.last_id = entry.id;
                if entry.parent.is_none() && (entry.id != 0 || entry.identity != self.root.identity)
                {
                    return Err(CacheError::Invalid("root changed before scan".into()));
                }
                let kind = match entry.kind {
                    EntryKind::Folder => 0,
                    EntryKind::File => 1,
                    EntryKind::Link => 2,
                };
                self.connection.prepare_cached("INSERT INTO entries(id,parent,name,kind,device,inode,allocated,links,modified,changed,scan_order) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?1)")?.execute(params![number(entry.id)?, entry.parent.map(number).transpose()?, entry.name.as_bytes(), kind, entry.identity.device.to_be_bytes().as_slice(), entry.identity.inode.to_be_bytes().as_slice(), number(entry.allocated)?, entry.links.to_be_bytes().as_slice(), entry.modified_ns.to_string(), entry.changed_ns.to_string()])?;
            }
            ScanEvent::DirectoryFinished {
                id,
                allocated,
                complete,
                traversed,
            } => {
                if !complete || !traversed {
                    return Err(CacheError::Invalid(
                        "directory coverage is incomplete".into(),
                    ));
                }
                self.connection
                    .prepare_cached(
                        "UPDATE entries SET total=?1,done=1,traversed=1,last_id=?3 WHERE id=?2",
                    )?
                    .execute(params![
                        number(*allocated)?,
                        number(*id)?,
                        number(self.last_id)?
                    ])?;
                if *id == 0 {
                    self.root_finished = true;
                }
            }
            ScanEvent::ReadError { .. } => {
                return Err(CacheError::Invalid("filesystem read error".into()));
            }
        }
        Ok(())
    }
}
impl ScanObserver for GenerationWriter {
    fn observe(&mut self, event: &ScanEvent) {
        if self.failure.is_none()
            && let Err(e) = self.record(event)
        {
            self.failure = Some(e);
        }
    }
}
