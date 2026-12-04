//! Native allocated-space accounting with descriptor-relative traversal.
pub mod observer;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

use crate::report::{Entry, EntryKind, Report};
use observer::FileIdentity;
use observer::{NodeId, ScanEvent, ScanObserver};
use std::{
    collections::HashSet,
    ffi::OsString,
    fs, io,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};
use std::{path::PathBuf, time::UNIX_EPOCH};
#[cfg(unix)]
use unix::Directory;
#[cfg(windows)]
use windows::Directory;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RootStamp {
    pub path: PathBuf,
    pub identity: FileIdentity,
    pub birth_ns: Option<u128>,
}
impl RootStamp {
    pub fn read(path: &Path) -> io::Result<Self> {
        let path = fs::canonicalize(path)?;
        #[cfg(unix)]
        let (metadata, identity) = {
            use std::os::unix::fs::MetadataExt;

            // Reading a saved observation needs identity, not directory listing
            // permission. Reject a symlink replacement after canonicalization.
            let metadata = fs::symlink_metadata(&path)?;
            let identity = FileIdentity {
                device: metadata.dev(),
                inode: metadata.ino(),
            };
            (metadata, identity)
        };
        #[cfg(windows)]
        let (metadata, identity) = {
            let directory = Directory(Directory::open_root(&path)?);
            let info = directory.info()?;
            (
                directory.0.metadata()?,
                FileIdentity {
                    device: info.identity.0,
                    inode: info.identity.1,
                },
            )
        };
        if !metadata.is_dir() {
            return Err(io::ErrorKind::NotADirectory.into());
        }
        Ok(Self {
            path,
            identity,
            birth_ns: metadata
                .created()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_nanos()),
        })
    }
}

struct Frame {
    id: NodeId,
    skipped_before: usize,
    directory: Directory,
    name: OsString,
    children: std::vec::IntoIter<OsString>,
    total: u64,
}

fn check_cancelled(cancelled: &AtomicBool) -> io::Result<()> {
    if cancelled.load(Ordering::Relaxed) {
        Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "Scan cancelled.",
        ))
    } else {
        Ok(())
    }
}

fn collect_names(
    entries: impl Iterator<Item = io::Result<OsString>>,
    cancelled: &AtomicBool,
    skipped: &mut usize,
) -> io::Result<std::vec::IntoIter<OsString>> {
    let mut names = Vec::new();
    for entry in entries {
        check_cancelled(cancelled)?;
        match entry {
            Ok(name) => names.push(name),
            Err(_) => *skipped += 1,
        }
    }
    names.sort_unstable();
    Ok(names.into_iter())
}

fn add(total: &mut u64, bytes: u64) -> io::Result<()> {
    *total = total
        .checked_add(bytes)
        .ok_or_else(|| io::Error::other("Total exceeds supported range"))?;
    Ok(())
}

/// Retain immediate results and traversal state, never nested file contents.
/// Cancellation is checked between filesystem operations; the OS can still block I/O.
pub fn scan(path: &Path, cancelled: &AtomicBool) -> io::Result<Report> {
    scan_observed(path, cancelled, &mut observer::Ignore)
}

pub fn scan_observed(
    path: &Path,
    cancelled: &AtomicBool,
    observer: &mut dyn ScanObserver,
) -> io::Result<Report> {
    check_cancelled(cancelled)?;
    let path = fs::canonicalize(path)?;
    scan_opened_observed(&path, Directory::open_root(&path)?, cancelled, observer)
}

/// The refresh layer has already resolved a root. Reject replacements before
/// listing any children; never canonicalize that path a second time.
pub fn scan_observed_checked(
    path: &Path,
    expected: observer::FileIdentity,
    cancelled: &AtomicBool,
    observer: &mut dyn ScanObserver,
) -> io::Result<Report> {
    check_cancelled(cancelled)?;
    let root = Directory::open_root(path)?;
    let directory = Directory(root);
    if directory.info()?.identity != (expected.device, expected.inode) {
        return Err(io::Error::other("Root directory changed before scan"));
    }
    scan_opened_observed(path, directory.0, cancelled, observer)
}

/// Walk every relative component through an anchored descriptor. An event path
/// cannot escape the root or turn a nested symlink into a traversal target.
pub fn scan_relative_observed(
    root: &RootStamp,
    relative: &Path,
    cancelled: &AtomicBool,
    observer: &mut dyn ScanObserver,
) -> io::Result<Report> {
    let mut directory = Directory(Directory::open_root(&root.path)?);
    if directory.info()?.identity != (root.identity.device, root.identity.inode) {
        return Err(io::Error::other("Root directory changed before refresh"));
    }
    for component in relative.components() {
        check_cancelled(cancelled)?;
        let std::path::Component::Normal(name) = component else {
            return Err(io::ErrorKind::InvalidInput.into());
        };
        let info = directory.child_info(name)?;
        if !info.folder || info.identity.0 != root.identity.device {
            return Err(io::ErrorKind::Unsupported.into());
        }
        directory = directory.open_child(name, info.identity)?;
    }
    scan_opened_observed(&root.path.join(relative), directory.0, cancelled, observer)
}

pub fn relative_metadata(root: &RootStamp, relative: &Path) -> io::Result<observer::ObservedEntry> {
    let mut directory = Directory(Directory::open_root(&root.path)?);
    let info = directory.info()?;
    if info.identity != (root.identity.device, root.identity.inode) {
        return Err(io::Error::other("Root changed during validation"));
    }
    let mut parts = relative.components().peekable();
    if parts.peek().is_none() {
        return Ok(info.entry(0, None, OsString::new()));
    }
    while let Some(part) = parts.next() {
        let std::path::Component::Normal(name) = part else {
            return Err(io::ErrorKind::InvalidInput.into());
        };
        let info = directory.child_info(name)?;
        if parts.peek().is_none() {
            return Ok(info.entry(0, None, name.to_owned()));
        }
        if info.identity.0 != root.identity.device || !info.folder {
            return Err(io::ErrorKind::Unsupported.into());
        }
        directory = directory.open_child(name, info.identity)?;
    }
    Err(io::ErrorKind::InvalidInput.into())
}

#[cfg(all(test, unix))]
fn scan_opened(path: &Path, root: fs::File, cancelled: &AtomicBool) -> io::Result<Report> {
    scan_opened_observed(path, root, cancelled, &mut observer::Ignore)
}

fn children_observed(
    directory: &Directory,
    id: NodeId,
    cancelled: &AtomicBool,
    skipped: &mut usize,
    observer: &mut dyn ScanObserver,
) -> io::Result<std::vec::IntoIter<OsString>> {
    let before = *skipped;
    let children = directory.children(cancelled, skipped)?;
    for _ in before..*skipped {
        observer.observe(&ScanEvent::ReadError {
            parent: id,
            name: None,
        });
    }
    Ok(children)
}

fn scan_opened_observed(
    path: &Path,
    root: fs::File,
    cancelled: &AtomicBool,
    observer: &mut dyn ScanObserver,
) -> io::Result<Report> {
    check_cancelled(cancelled)?;
    let directory = Directory(root);
    let metadata = directory.info()?;
    if !metadata.folder {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    let mut report = Report {
        path: path.to_path_buf(),
        directories: Vec::new(),
        files: Vec::new(),
        total: 0,
        partial: false,
        skipped: 0,
    };
    let mut directories = HashSet::from([metadata.identity]);
    let mut links = HashSet::new();
    observer.observe(&ScanEvent::Entry(metadata.entry(0, None, OsString::new())));
    check_cancelled(cancelled)?;
    let mut next_id = 1_u64;
    let mut stack = vec![Frame {
        id: 0,
        skipped_before: 0,
        children: children_observed(&directory, 0, cancelled, &mut report.skipped, observer)?,
        directory,
        name: OsString::new(),
        total: metadata.size,
    }];
    while let Some(frame) = stack.last_mut() {
        check_cancelled(cancelled)?;
        let Some(name) = frame.children.next() else {
            let finished = stack.pop().expect("frame exists");
            observer.observe(&ScanEvent::DirectoryFinished {
                id: finished.id,
                allocated: finished.total,
                complete: report.skipped == finished.skipped_before,
                traversed: true,
            });
            if let Some(parent) = stack.last_mut() {
                add(&mut parent.total, finished.total)?;
                if stack.len() == 1 {
                    report.directories.push(Entry {
                        name: finished.name,
                        size: finished.total,
                        kind: EntryKind::Folder,
                    });
                }
            } else {
                report.total = finished.total;
            }
            continue;
        };
        let metadata = match frame.directory.child_info(&name) {
            Ok(metadata) => metadata,
            Err(_) => {
                report.skipped += 1;
                observer.observe(&ScanEvent::ReadError {
                    parent: frame.id,
                    name: Some(name),
                });
                continue;
            }
        };
        let id = next_id;
        next_id = next_id
            .checked_add(1)
            .ok_or_else(|| io::Error::other("Too many entries"))?;
        observer.observe(&ScanEvent::Entry(metadata.entry(
            id,
            Some(frame.id),
            name.clone(),
        )));
        check_cancelled(cancelled)?;
        if metadata.folder {
            let skipped_before = report.skipped;
            let first_visit = directories.insert(metadata.identity);
            let opened = if first_visit {
                frame
                    .directory
                    .open_child(&name, metadata.identity)
                    .and_then(|directory| {
                        let children = children_observed(
                            &directory,
                            id,
                            cancelled,
                            &mut report.skipped,
                            observer,
                        )?;
                        Ok((directory, children))
                    })
            } else {
                observer.observe(&ScanEvent::DirectoryFinished {
                    id,
                    allocated: 0,
                    complete: false,
                    traversed: false,
                });
                // A repeated directory is already accounted for; don't descend again.
                if stack.len() == 1 {
                    report.directories.push(Entry {
                        name,
                        size: 0,
                        kind: EntryKind::Folder,
                    });
                }
                continue;
            };
            match opened {
                Ok((directory, children)) => stack.push(Frame {
                    id,
                    skipped_before,
                    directory,
                    name,
                    children,
                    total: metadata.size,
                }),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => return Err(error),
                Err(_) => {
                    report.skipped += 1;
                    observer.observe(&ScanEvent::ReadError {
                        parent: frame.id,
                        name: Some(name.clone()),
                    });
                    observer.observe(&ScanEvent::DirectoryFinished {
                        id,
                        allocated: metadata.size,
                        complete: false,
                        traversed: false,
                    });
                    add(&mut frame.total, metadata.size)?;
                    if stack.len() == 1 {
                        report.directories.push(Entry {
                            name,
                            size: metadata.size,
                            kind: EntryKind::Folder,
                        });
                    }
                }
            }
        } else {
            if metadata.links <= 1 || links.insert(metadata.identity) {
                add(&mut frame.total, metadata.size)?;
            }
            if stack.len() == 1 {
                report.files.push(Entry {
                    name,
                    size: metadata.size,
                    kind: if metadata.symlink {
                        EntryKind::Link
                    } else {
                        EntryKind::File
                    },
                });
            }
        }
    }
    check_cancelled(cancelled)?;
    let rank = |a: &Entry, b: &Entry| b.size.cmp(&a.size).then_with(|| a.name.cmp(&b.name));
    report.directories.sort_unstable_by(rank);
    report.files.sort_unstable_by(rank);
    report.partial = report.skipped != 0;
    Ok(report)
}

pub(super) struct Info {
    pub identity: (u64, observer::FileIndex),
    pub size: u64,
    pub links: u64,
    pub folder: bool,
    pub symlink: bool,
    pub modified_ns: i128,
    pub changed_ns: i128,
}

impl Info {
    pub fn entry(
        &self,
        id: observer::NodeId,
        parent: Option<observer::NodeId>,
        name: OsString,
    ) -> observer::ObservedEntry {
        use crate::report::EntryKind;
        observer::ObservedEntry {
            id,
            parent,
            name,
            kind: if self.folder {
                EntryKind::Folder
            } else if self.symlink {
                EntryKind::Link
            } else {
                EntryKind::File
            },
            identity: observer::FileIdentity {
                device: self.identity.0,
                inode: self.identity.1,
            },
            allocated: self.size,
            links: self.links,
            modified_ns: self.modified_ns,
            changed_ns: self.changed_ns,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directory_iterator_error_keeps_readable_siblings_and_marks_partial() {
        let entries = [
            Ok(OsString::from("z")),
            Err(io::Error::from(io::ErrorKind::PermissionDenied)),
            Ok(OsString::from("a")),
        ];
        let mut skipped = 0;
        let names =
            collect_names(entries.into_iter(), &AtomicBool::new(false), &mut skipped).unwrap();
        assert_eq!(names.collect::<Vec<_>>(), ["a", "z"]);
        assert_eq!(skipped, 1);
    }

    #[cfg(unix)]
    #[test]
    fn opened_directory_stays_anchored_when_its_path_becomes_a_symlink() {
        use std::os::unix::fs::symlink;
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("original");
        let outside = temp.path().join("outside");
        fs::create_dir(&path).unwrap();
        fs::create_dir(&outside).unwrap();
        fs::write(path.join("inside"), b"inside").unwrap();
        fs::write(outside.join("foreign"), b"outside").unwrap();
        let opened = fs::File::open(&path).unwrap();
        fs::rename(&path, temp.path().join("moved")).unwrap();
        symlink(outside, &path).unwrap();
        let report = scan_opened(&path, opened, &AtomicBool::new(false)).unwrap();
        assert_eq!(
            report
                .files
                .iter()
                .map(|e| e.name.to_str().unwrap())
                .collect::<Vec<_>>(),
            ["inside"]
        );
    }
}
