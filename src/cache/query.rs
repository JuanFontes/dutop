use super::{storage::read_connection, *};
use crate::report::{Entry, EntryKind};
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
        let report = report(&connection, n, &root.path, cancel)?;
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

pub(super) fn report(
    connection: &Connection,
    root: Node,
    path: &Path,
    cancel: &AtomicBool,
) -> CacheResult<Report> {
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
        let mut statement = connection.prepare(&format!(
            "SELECT {COLUMNS} FROM entries WHERE parent=?1 ORDER BY name"
        ))?;
        let mut rows = statement.query([number(root.id)?])?;
        while let Some(row) = rows.next()? {
            cancelled(cancel)?;
            let n = node(row)?;
            let size = if n.kind == EntryKind::Folder {
                n.total.ok_or_else(invalid)?
            } else {
                n.size
            };
            let entry = Entry {
                name: n.name,
                size,
                kind: n.kind,
            };
            if n.kind == EntryKind::Folder {
                report.directories.push(entry);
            } else {
                report.files.push(entry);
            }
        }
    } else {
        struct Frame {
            pub(super) id: u64,
            name: OsString,
            total: u64,
        }
        fn finish(stack: &mut Vec<Frame>, out: &mut Report) -> CacheResult<()> {
            let frame = stack.pop().ok_or_else(invalid)?;
            if let Some(parent) = stack.last_mut() {
                sum(&mut parent.total, frame.total)?;
                if stack.len() == 1 {
                    out.directories.push(Entry {
                        name: frame.name,
                        size: frame.total,
                        kind: EntryKind::Folder,
                    });
                }
            } else {
                out.total = frame.total;
            }
            Ok(())
        }
        let root_id = root.id;
        let root_order = root.order;
        let mut stack = vec![Frame {
            id: root.id,
            name: root.name,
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
                finish(&mut stack, &mut report)?;
            }
            if stack.is_empty() {
                return Err(invalid());
            }
            if n.kind == EntryKind::Folder {
                stack.push(Frame {
                    id: n.id,
                    name: n.name,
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
            finish(&mut stack, &mut report)?;
        }
    }
    let rank = |a: &Entry, b: &Entry| b.size.cmp(&a.size).then_with(|| a.name.cmp(&b.name));
    report.directories.sort_unstable_by(rank);
    report.files.sort_unstable_by(rank);
    Ok(report)
}
