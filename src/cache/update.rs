//! Copy-on-write candidates. Only a completed candidate receives a public name.
use super::{query, storage, *};
use crate::{
    changes::VolumeCursor,
    scan::{
        self,
        observer::{ScanEvent, ScanObserver},
    },
};
use rusqlite::{OptionalExtension, params};
use std::{
    collections::HashSet,
    io::{Read, Write},
    os::unix::ffi::{OsStrExt, OsStringExt},
    sync::atomic::{AtomicBool, Ordering},
};
#[derive(Debug, Clone)]
pub struct History {
    pub cursors: Vec<VolumeCursor>,
    pub last_full: SystemTime,
    pub hardlinks: bool,
    pub single_volume: bool,
}
fn check(cancel: &AtomicBool) -> CacheResult<()> {
    if cancel.load(Ordering::Relaxed) {
        Err(io::Error::from(io::ErrorKind::Interrupted).into())
    } else {
        Ok(())
    }
}
fn invalid() -> CacheError {
    CacheError::Invalid("inconsistent incremental snapshot".into())
}
fn find(connection: &rusqlite::Connection, path: &Path) -> CacheResult<u64> {
    let mut id = 0;
    for part in path.components() {
        let std::path::Component::Normal(name) = part else {
            return Err(invalid());
        };
        id = connection.query_row(
            "SELECT id FROM entries WHERE parent=?1 AND name=?2",
            params![number(id)?, name.as_bytes()],
            |r| r.get(0),
        )?;
    }
    Ok(id)
}
fn decode_time(value: String) -> CacheResult<SystemTime> {
    let ns: u128 = value.parse().map_err(|_| invalid())?;
    UNIX_EPOCH
        .checked_add(Duration::new(
            u64::try_from(ns / 1_000_000_000).map_err(|_| invalid())?,
            (ns % 1_000_000_000) as u32,
        ))
        .ok_or_else(invalid)
}
impl Cache {
    fn generation_path(&self, id: &str) -> CacheResult<PathBuf> {
        let p = Path::new(id);
        if p.components().count() != 1 || !storage::managed(p) {
            return Err(invalid());
        }
        Ok(self.config.directory.join(p))
    }
    pub fn history(&self, id: &str) -> CacheResult<History> {
        let c = storage::read_connection(&self.generation_path(id)?)?;
        let mut stmt = c.prepare("SELECT volume,event FROM cursors")?;
        let cursors = stmt
            .query_map([], |r| {
                let bytes: Vec<u8> = r.get(1)?;
                Ok(VolumeCursor {
                    volume_identity: r.get(0)?,
                    event_id: u64::from_be_bytes(
                        bytes
                            .try_into()
                            .map_err(|_| rusqlite::Error::InvalidQuery)?,
                    ),
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let last_full =
            decode_time(c.query_row("SELECT last_full FROM snapshot", [], |r| r.get(0))?)?;
        let hardlinks = c.query_row(
            "SELECT EXISTS(SELECT 1 FROM entries WHERE kind!=0 AND links>?1)",
            [1_u64.to_be_bytes().as_slice()],
            |r| r.get(0),
        )?;
        let single_volume = c.query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM entries WHERE device!=(SELECT device FROM snapshot))",
            [],
            |r| r.get(0),
        )?;
        Ok(History {
            cursors,
            last_full,
            hardlinks,
            single_volume,
        })
    }
    pub fn begin_update(
        &mut self,
        root: &RootStamp,
        id: &str,
        cancel: &AtomicBool,
    ) -> CacheResult<GenerationWriter> {
        check(cancel)?;
        let path = self.generation_path(id)?;
        let source = storage::read_connection(&path)?;
        let base: Vec<u8> = source.query_row("SELECT root FROM snapshot", [], |r| r.get(0))?;
        let base = PathBuf::from(std::ffi::OsString::from_vec(base));
        let relative = root.path.strip_prefix(&base).map_err(|_| invalid())?;
        let node_id = find(&source, relative)?;
        let (device, inode): (Vec<u8>, Vec<u8>) = source.query_row(
            "SELECT device,inode FROM entries WHERE id=?1",
            [number(node_id)?],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        if device != root.identity.device.to_be_bytes()
            || inode != root.identity.inode.to_be_bytes()
        {
            return Err(invalid());
        }
        let mut reader: fs::File = rustix::fs::open(
            &path,
            rustix::fs::OFlags::RDONLY | rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::CLOEXEC,
            rustix::fs::Mode::empty(),
        )
        .map_err(io::Error::from)?
        .into();
        let mut writer = self.begin(root, SystemTime::now())?;
        let pages: i64 = writer
            .connection
            .pragma_query_value(None, "max_page_count", |r| r.get(0))?;
        if reader.metadata()?.len() > pages as u64 * 4096 {
            return Err(CacheError::Budget);
        }
        let old = std::mem::replace(
            &mut writer.connection,
            rusqlite::Connection::open_in_memory()?,
        );
        drop(old);
        writer.temporary.as_file_mut().set_len(0)?;
        let mut buffer = [0; 65536];
        loop {
            check(cancel)?;
            let n = reader.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            writer.temporary.as_file_mut().write_all(&buffer[..n])?;
        }
        writer.connection = rusqlite::Connection::open(writer.temporary.path())?;
        writer.connection.execute_batch(&format!("PRAGMA max_page_count={pages}; PRAGMA journal_mode=OFF; PRAGMA synchronous=OFF; PRAGMA cache_size=-1024; BEGIN;"))?;
        writer.root_finished = false;
        writer.last_id = writer
            .connection
            .query_row("SELECT max(id) FROM entries", [], |r| r.get(0))?;
        if node_id != 0 {
            writer.connection.execute("WITH RECURSIVE keep(id) AS (SELECT ?1 UNION ALL SELECT e.id FROM entries e JOIN keep k ON e.parent=k.id) DELETE FROM entries WHERE id NOT IN (SELECT id FROM keep)",[number(node_id)?])?;
            writer.connection.execute(
                "UPDATE entries SET parent=0 WHERE parent=?1",
                [number(node_id)?],
            )?;
            writer.connection.execute(
                "UPDATE entries SET id=0,parent=NULL,name=X'' WHERE id=?1",
                [number(node_id)?],
            )?;
        }
        writer.connection.execute(
            "UPDATE snapshot SET root=?1,device=?2,inode=?3,birth=?4,finished=NULL,total=NULL",
            params![
                root.path.as_os_str().as_bytes(),
                root.identity.device.to_be_bytes().as_slice(),
                root.identity.inode.to_be_bytes().as_slice(),
                root.birth_ns.map(|n| n.to_string())
            ],
        )?;
        Ok(writer)
    }
}
impl GenerationWriter {
    pub fn coverage_flags(&self) -> CacheResult<(bool, bool)> {
        let hardlinks = self.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM entries WHERE kind!=0 AND links>?1)",
            [1_u64.to_be_bytes().as_slice()],
            |r| r.get(0),
        )?;
        let single = self.connection.query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM entries WHERE device!=(SELECT device FROM snapshot))",
            [],
            |r| r.get(0),
        )?;
        Ok((hardlinks, single))
    }
    pub fn set_history(
        &mut self,
        cursors: &[VolumeCursor],
        last_full: SystemTime,
    ) -> CacheResult<()> {
        self.connection.execute("DELETE FROM cursors", [])?;
        for c in cursors {
            self.connection.execute(
                "INSERT INTO cursors(volume,event) VALUES(?1,?2)",
                params![&c.volume_identity, c.event_id.to_be_bytes().as_slice()],
            )?;
        }
        self.connection
            .execute("UPDATE snapshot SET last_full=?1", [stamp(last_full)])?;
        Ok(())
    }
    pub fn replace_subtree(&mut self, relative: &Path, cancel: &AtomicBool) -> CacheResult<u64> {
        check(cancel)?;
        let id = find(&self.connection, relative)?;
        let (parent, name): (Option<u64>, Vec<u8>) = self.connection.query_row(
            "SELECT parent,name FROM entries WHERE id=?1",
            [number(id)?],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        self.connection.execute("WITH RECURSIVE gone(id) AS (SELECT ?1 UNION ALL SELECT e.id FROM entries e JOIN gone g ON e.parent=g.id) DELETE FROM entries WHERE id IN (SELECT id FROM gone)",[number(id)?])?;
        let offset = self.last_id.checked_add(1).ok_or_else(invalid)?;
        struct Subtree<'a> {
            writer: &'a mut GenerationWriter,
            offset: u64,
            id: u64,
            parent: Option<u64>,
            name: std::ffi::OsString,
            count: u64,
        }
        impl ScanObserver for Subtree<'_> {
            fn observe(&mut self, event: &ScanEvent) {
                let mut event = event.clone();
                match &mut event {
                    ScanEvent::Entry(e) => {
                        self.count += 1;
                        if e.id == 0 {
                            e.id = self.id;
                            e.parent = self.parent;
                            e.name = self.name.clone()
                        } else {
                            e.id += self.offset;
                            e.parent = e
                                .parent
                                .map(|p| if p == 0 { self.id } else { p + self.offset })
                        }
                    }
                    ScanEvent::DirectoryFinished { id, .. } => {
                        *id = if *id == 0 { self.id } else { *id + self.offset };
                    }
                    ScanEvent::ReadError { parent, .. } => {
                        *parent = if *parent == 0 {
                            self.id
                        } else {
                            *parent + self.offset
                        };
                    }
                }
                self.writer.observe(&event);
                if let ScanEvent::Entry(e) = &event
                    && e.kind != crate::report::EntryKind::Folder
                {
                    let result=self.writer.connection.execute("UPDATE entries SET allocated=?1,links=?2,modified=?3,changed=?4 WHERE kind!=0 AND device=?5 AND inode=?6",params![number(e.allocated).unwrap_or(i64::MAX),e.links.to_be_bytes().as_slice(),e.modified_ns.to_string(),e.changed_ns.to_string(),e.identity.device.to_be_bytes().as_slice(),e.identity.inode.to_be_bytes().as_slice()]);
                    if let Err(error) = result {
                        self.writer.failure = Some(error.into());
                    }
                }
            }
        }
        let root = self.root.clone();
        let mut observer = Subtree {
            writer: self,
            offset,
            id,
            parent,
            name: std::ffi::OsString::from_vec(name),
            count: 0,
        };
        let result = scan::scan_relative_observed(&root, relative, cancel, &mut observer);
        let count = observer.count;
        match result {
            Ok(r) if !r.partial => (),
            Ok(_) => {
                self.failure = Some(invalid());
                return Err(invalid());
            }
            Err(e) => {
                self.failure = Some(invalid());
                return Err(e.into());
            }
        }
        if let Some(e) = self.failure.take() {
            self.failure = Some(invalid());
            return Err(e);
        }
        self.last_id = self
            .connection
            .query_row("SELECT max(id) FROM entries", [], |r| r.get(0))?;
        self.root_finished = false;
        Ok(count)
    }
    /// Recalculate ownership and DFS intervals from stored metadata, without
    /// touching unrelated filesystem subtrees or materializing their contents.
    pub fn reconcile(&mut self, cancel: &AtomicBool) -> CacheResult<Report> {
        self.reconcile_at_depth(cancel, 1)
    }

    pub(crate) fn reconcile_at_depth(
        &mut self,
        cancel: &AtomicBool,
        depth: usize,
    ) -> CacheResult<Report> {
        check(cancel)?;
        if self.failure.is_some() {
            return Err(invalid());
        }
        struct Frame {
            id: u64,
            last: Option<Vec<u8>>,
            total: u64,
        }
        let size: u64 =
            self.connection
                .query_row("SELECT allocated FROM entries WHERE id=0", [], |r| r.get(0))?;
        let mut stack = vec![Frame {
            id: 0,
            last: None,
            total: size,
        }];
        let mut links = HashSet::new();
        let mut directories = HashSet::from([self.root.identity]);
        let mut order = 0_u64;
        self.connection
            .execute("UPDATE entries SET scan_order=0 WHERE id=0", [])?;
        while let Some(frame) = stack.last_mut() {
            check(cancel)?;
            type StoredChild = (u64, Vec<u8>, i64, Vec<u8>, Vec<u8>, u64, Vec<u8>);
            let row:Option<StoredChild>=self.connection.prepare_cached("SELECT id,name,kind,device,inode,allocated,links FROM entries WHERE parent=?1 AND (?2 IS NULL OR name>?2) ORDER BY name LIMIT 1")?.query_row(params![number(frame.id)?,frame.last],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?))).optional()?;
            if let Some((id, name, kind, dev, ino, size, nlink)) = row {
                frame.last = Some(name);
                order = order.checked_add(1).ok_or_else(invalid)?;
                let identity = FileIdentity {
                    device: u64::from_be_bytes(dev.try_into().map_err(|_| invalid())?),
                    inode: u64::from_be_bytes(ino.try_into().map_err(|_| invalid())?),
                };
                if identity.device != self.root.identity.device {
                    return Err(invalid());
                }
                self.connection
                    .prepare_cached("UPDATE entries SET scan_order=?1 WHERE id=?2")?
                    .execute(params![number(order)?, number(id)?])?;
                if kind == 0 {
                    if !directories.insert(identity) {
                        return Err(invalid());
                    }
                    stack.push(Frame {
                        id,
                        last: None,
                        total: size,
                    })
                } else if u64::from_be_bytes(nlink.try_into().map_err(|_| invalid())?) <= 1
                    || links.insert(identity)
                {
                    frame.total = frame.total.checked_add(size).ok_or_else(invalid)?;
                }
            } else {
                let done = stack.pop().ok_or_else(invalid)?;
                self.connection
                    .prepare_cached(
                        "UPDATE entries SET total=?1,last_id=?2,done=1,traversed=1 WHERE id=?3",
                    )?
                    .execute(params![
                        number(done.total)?,
                        number(order)?,
                        number(done.id)?
                    ])?;
                if let Some(parent) = stack.last_mut() {
                    parent.total = parent.total.checked_add(done.total).ok_or_else(invalid)?;
                }
            }
        }
        self.root_finished = true;
        let root = self.connection.query_row(
            &format!("SELECT {} FROM entries WHERE id=0", query::COLUMNS),
            [],
            query::node,
        )?;
        query::report(&self.connection, root, &self.root.path, cancel, depth)
    }
}

fn filter_events(
    connection: &rusqlite::Connection,
    root: &RootStamp,
    batch: &mut crate::changes::ChangeBatch,
    cancel: &AtomicBool,
) -> CacheResult<u64> {
    if batch.coverage != crate::changes::Coverage::Complete {
        return Ok(0);
    }
    let base: Vec<u8> = connection.query_row("SELECT root FROM snapshot", [], |r| r.get(0))?;
    let base = PathBuf::from(std::ffi::OsString::from_vec(base));
    let prefix = root.path.strip_prefix(base).map_err(|_| invalid())?;
    batch.dirty_paths.sort();
    batch.dirty_paths.dedup();
    let mut keep = vec![];
    let mut checks = 0;
    for path in std::mem::take(&mut batch.dirty_paths) {
        check(cancel)?;
        checks += 1;
        let cached=find(connection,&prefix.join(&path)).and_then(|id|connection.query_row("SELECT kind,device,inode,allocated,links,modified,changed FROM entries WHERE id=?1",[number(id)?],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,Vec<u8>>(1)?,r.get::<_,Vec<u8>>(2)?,r.get::<_,u64>(3)?,r.get::<_,Vec<u8>>(4)?,r.get::<_,String>(5)?,r.get::<_,String>(6)?))).map_err(CacheError::from));
        let live = scan::relative_metadata(root, &path);
        let equal = match (cached, live) {
            (Ok((kind, device, inode, size, links, modified, changed)), Ok(e)) => {
                kind == match e.kind {
                    crate::report::EntryKind::Folder => 0,
                    crate::report::EntryKind::File => 1,
                    crate::report::EntryKind::Link => 2,
                } && device == e.identity.device.to_be_bytes()
                    && inode == e.identity.inode.to_be_bytes()
                    && size == e.allocated
                    && links == e.links.to_be_bytes()
                    && modified == e.modified_ns.to_string()
                    && changed == e.changed_ns.to_string()
            }
            (Err(CacheError::Sql(rusqlite::Error::QueryReturnedNoRows)), Err(e))
                if e.kind() == io::ErrorKind::NotFound =>
            {
                true
            }
            _ => false,
        };
        if !equal {
            keep.push(path)
        }
    }
    batch.dirty_paths = keep;
    Ok(checks)
}
impl Cache {
    pub fn filter_changes(
        &self,
        id: &str,
        root: &RootStamp,
        batch: &mut crate::changes::ChangeBatch,
        cancel: &AtomicBool,
    ) -> CacheResult<u64> {
        let c = storage::read_connection(&self.generation_path(id)?)?;
        filter_events(&c, root, batch, cancel)
    }
}
impl GenerationWriter {
    pub fn filter_changes(
        &self,
        batch: &mut crate::changes::ChangeBatch,
        cancel: &AtomicBool,
    ) -> CacheResult<u64> {
        filter_events(&self.connection, &self.root, batch, cancel)
    }
}
