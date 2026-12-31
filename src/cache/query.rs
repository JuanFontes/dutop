use super::{storage::read_connection, *};
use crate::report::{Entry, EntryKind, folders::Folders};
use rusqlite::{Connection, OptionalExtension, Row, params};
use std::{
    collections::HashSet,
    ffi::OsString,
    os::unix::ffi::{OsStrExt, OsStringExt},
    sync::atomic::{AtomicBool, Ordering},
};

pub(super) struct Node {
    pub(super) id: u64,
    parent: Option<u64>,
    name: OsString,
    kind: EntryKind,
    identity: FileIdentity,
    size: u64,
    links: u64,
    total: Option<u64>,
    last: Option<u64>,
    order: u64,
}
pub(super) const COLUMNS: &str =
    "id,parent,name,kind,device,inode,allocated,links,total,last_id,scan_order";
fn invalid() -> CacheError {
    CacheError::Invalid("invalid snapshot metadata".into())
}
fn blob(row: &Row<'_>, i: usize) -> rusqlite::Result<u64> {
    let bytes: Vec<u8> = row.get(i)?;
    let bytes: [u8; 8] = bytes
        .try_into()
        .map_err(|_| rusqlite::Error::InvalidQuery)?;
    Ok(u64::from_be_bytes(bytes))
}
pub(super) fn node(row: &Row<'_>) -> rusqlite::Result<Node> {
    Ok(Node {
        id: row.get(0)?,
        parent: row.get(1)?,
        name: OsString::from_vec(row.get(2)?),
        kind: match row.get::<_, i64>(3)? {
            0 => EntryKind::Folder,
            1 => EntryKind::File,
            2 => EntryKind::Link,
            _ => return Err(rusqlite::Error::InvalidQuery),
        },
        identity: FileIdentity {
            device: blob(row, 4)?,
            inode: blob(row, 5)?,
        },
        size: row.get(6)?,
        links: blob(row, 7)?,
        total: row.get(8)?,
        last: row.get(9)?,
        order: row.get(10)?,
    })
}
fn cancelled(flag: &AtomicBool) -> CacheResult<()> {
    if flag.load(Ordering::Relaxed) {
        Err(io::Error::from(io::ErrorKind::Interrupted).into())
    } else {
        Ok(())
    }
}
fn sum(total: &mut u64, size: u64) -> CacheResult<()> {
    *total = total.checked_add(size).ok_or_else(invalid)?;
    Ok(())
}

impl Cache {
    pub fn lookup(&self, root: &RootStamp, cancel: &AtomicBool) -> CacheResult<CachedReport> {
        self.lookup_at_depth(root, cancel, 1)
    }

    pub(crate) fn lookup_at_depth(
        &self,
        root: &RootStamp,
        cancel: &AtomicBool,
        depth: usize,
    ) -> CacheResult<CachedReport> {
        cancelled(cancel)?;
        let mut best: Option<(u128, PathBuf, Connection, Node)> = None;
        let mut failure = None;
        for (path, _) in self.snapshots()? {
            cancelled(cancel)?;
            let connection = match read_connection(&path) {
                Ok(c) => c,
                Err(e) => {
                    failure = Some(e);
                    continue;
                }
            };
            let candidate = (|| -> CacheResult<Option<(u128, Node)>> {
                let (base, birth, finished): (Vec<u8>, Option<String>, Option<String>) = connection
                    .query_row("SELECT root,birth,finished FROM snapshot", [], |r| {
                        Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                    })?;
                let base = PathBuf::from(OsString::from_vec(base));
                let relative = match root.path.strip_prefix(&base) {
                    Ok(p) => p,
                    Err(_) => return Ok(None),
                };
                let mut current: Node = connection.query_row(
                    &format!("SELECT {COLUMNS} FROM entries WHERE id=0"),
                    [],
                    node,
                )?;
                for component in relative.components() {
                    cancelled(cancel)?;
                    let Some(child) = connection
                        .query_row(
                            &format!("SELECT {COLUMNS} FROM entries WHERE parent=?1 AND name=?2"),
                            params![number(current.id)?, component.as_os_str().as_bytes()],
                            node,
                        )
                        .optional()?
                    else {
                        return Ok(None);
                    };
                    current = child;
                }
                if current.kind != EntryKind::Folder
                    || current.identity != root.identity
                    || current.last.is_none()
                {
                    return Ok(None);
                }
                if current.id == 0 && birth != root.birth_ns.map(|n| n.to_string()) {
                    return Ok(None);
                }
                let finished: u128 = finished
                    .ok_or_else(invalid)?
                    .parse()
                    .map_err(|_| invalid())?;
                Ok(Some((finished, current)))
            })();
            match candidate {
                Ok(Some((time, n))) if best.as_ref().is_none_or(|(old, _, _, _)| time > *old) => {
                    best = Some((time, path, connection, n))
                }
                Ok(_) => (),
                Err(e) => failure = Some(e),
            }
        }
        let Some((time, path, connection, n)) = best else {
            return Err(failure.unwrap_or(CacheError::Miss));
        };
        let report = report(&connection, n, &root.path, cancel, depth)?;
        let seconds = u64::try_from(time / 1_000_000_000).map_err(|_| invalid())?;
        let observed_at = UNIX_EPOCH
            .checked_add(Duration::new(seconds, (time % 1_000_000_000) as u32))
            .ok_or_else(invalid)?;
        // Access age is eviction metadata, never the observation/freshness timestamp.
        if let Ok(file) = fs::File::open(&path) {
            let _ = file.set_modified(SystemTime::now());
        }
        Ok(CachedReport {
            report,
            generation: path.file_name().unwrap().to_string_lossy().into_owned(),
            observed_at,
        })
    }
}

fn component(name: &std::ffi::OsStr) -> CacheResult<()> {
    if Path::new(name).file_name() != Some(name) || name.as_bytes().contains(&0) {
        return Err(invalid());
    }
    Ok(())
}

// Reuse stored totals down to the requested depth. Each query reads one
// directory's children, without opening any live paths or loading file rows.
fn cached_branch(
    children: &mut rusqlite::Statement<'_>,
    root: Node,
    folders: &mut Folders,
    depth: usize,
    cancel: &AtomicBool,
) -> CacheResult<()> {
    enum Step {
        Enter {
            id: u64,
            name: OsString,
            total: u64,
            order: u64,
        },
        Leave(u64),
    }
    let mut pending = vec![Step::Enter {
        id: root.id,
        name: root.name,
        total: root.total.ok_or_else(invalid)?,
        order: root.order,
    }];
    let mut level = 0;
    while let Some(step) = pending.pop() {
        cancelled(cancel)?;
        match step {
            Step::Leave(total) => {
                folders.leave(total, true);
                level -= 1;
            }
            Step::Enter {
                id,
                name,
                total,
                order,
            } => {
                component(&name)?;
                folders.enter(&name);
                level += 1;
                pending.push(Step::Leave(total));
                if level >= depth || total == 0 {
                    continue;
                }
                let mut rows = children.query([number(id)?])?;
                let mut remaining = total;
                while let Some(row) = rows.next()? {
                    cancelled(cancel)?;
                    let child_order = row.get(3)?;
                    if child_order <= order {
                        return Err(invalid());
                    }
                    let size = row.get(2)?;
                    remaining = remaining.checked_sub(size).ok_or_else(invalid)?;
                    pending.push(Step::Enter {
                        id: row.get(0)?,
                        name: OsString::from_vec(row.get(1)?),
                        total: size,
                        order: child_order,
                    });
                }
            }
        }
    }
    Ok(())
}

pub(super) fn report(
    connection: &Connection,
    root: Node,
    path: &Path,
    cancel: &AtomicBool,
    depth: usize,
) -> CacheResult<Report> {
    let mut folders = Folders::new(depth);
    let mut report = Report {
        path: path.to_owned(),
        directories: Vec::new(),
        files: Vec::new(),
        total: root.total.ok_or_else(invalid)?,
        partial: false,
        skipped: 0,
    };
    let last = root.last.ok_or_else(invalid)?;
    let shared: bool = root.id != 0 && connection.query_row("SELECT EXISTS(SELECT 1 FROM entries WHERE scan_order BETWEEN ?1 AND ?2 AND kind!=0 AND links > ?3)", params![number(root.order)?, number(last)?, 1_u64.to_be_bytes().as_slice()], |r|r.get(0))?;
    if !shared {
        let mut children = connection
            .prepare("SELECT id,name,total,scan_order FROM entries WHERE parent=?1 AND kind=0")?;
        let mut statement = connection.prepare(&format!(
            "SELECT {COLUMNS} FROM entries WHERE parent=?1 ORDER BY name"
        ))?;
        let mut rows = statement.query([number(root.id)?])?;
        while let Some(row) = rows.next()? {
            cancelled(cancel)?;
            let n = node(row)?;
            if n.kind == EntryKind::Folder {
                cached_branch(&mut children, n, &mut folders, depth, cancel)?;
            } else {
                report.files.push(Entry {
                    name: n.name,
                    size: n.size,
                    kind: n.kind,
                });
            }
        }
    } else {
        struct Frame {
            pub(super) id: u64,
            total: u64,
        }
        fn finish(
            stack: &mut Vec<Frame>,
            out: &mut Report,
            folders: &mut Folders,
        ) -> CacheResult<()> {
            let frame = stack.pop().ok_or_else(invalid)?;
            if let Some(parent) = stack.last_mut() {
                sum(&mut parent.total, frame.total)?;
                folders.leave(frame.total, true);
            } else {
                out.total = frame.total;
            }
            Ok(())
        }
        let root_id = root.id;
        let root_order = root.order;
        let mut stack = vec![Frame {
            id: root.id,
            total: root.size,
        }];
        let mut links = HashSet::new();
        let mut statement = connection.prepare(&format!(
            "SELECT {COLUMNS} FROM entries WHERE scan_order>?1 AND scan_order<=?2 ORDER BY scan_order"
        ))?;
        let mut rows = statement.query(params![number(root_order)?, number(last)?])?;
        while let Some(row) = rows.next()? {
            cancelled(cancel)?;
            let n = node(row)?;
            while stack.last().is_some_and(|f| Some(f.id) != n.parent) {
                finish(&mut stack, &mut report, &mut folders)?;
            }
            if stack.is_empty() {
                return Err(invalid());
            }
            if n.kind == EntryKind::Folder {
                component(&n.name)?;
                folders.enter(&n.name);
                stack.push(Frame {
                    id: n.id,
                    total: n.size,
                });
            } else {
                if n.links <= 1 || links.insert(n.identity) {
                    sum(&mut stack.last_mut().unwrap().total, n.size)?;
                }
                if n.parent == Some(root_id) {
                    report.files.push(Entry {
                        name: n.name,
                        size: n.size,
                        kind: n.kind,
                    });
                }
            }
        }
        while !stack.is_empty() {
            finish(&mut stack, &mut report, &mut folders)?;
        }
    }
    let rank = |a: &Entry, b: &Entry| b.size.cmp(&a.size).then_with(|| a.name.cmp(&b.name));
    report.directories = folders.ranked();
    report.files.sort_unstable_by(rank);
    Ok(report)
}
