use super::*;
use crate::{
    cache::CachedReport,
    scan::observer::{FileIdentity, NodeId, ScanEvent},
};
use std::{
    collections::{BTreeMap, HashSet},
    ffi::OsString,
    path::PathBuf,
    time::SystemTime,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowState {
    Cached,
    Scanning,
    Measured,
}
#[derive(Debug, Clone)]
pub struct ProgressRow {
    pub entry: Entry,
    pub state: RowState,
}
#[derive(Debug, Clone, Copy)]
pub enum Phase {
    Scanning,
    Refreshing,
}
#[derive(Debug, Clone)]
pub struct ProgressView {
    pub path: PathBuf,
    pub directories: Vec<ProgressRow>,
    pub files: Vec<ProgressRow>,
    pub known_total: u64,
    pub skipped: usize,
    pub cached_at: Option<SystemTime>,
    pub phase: Phase,
}
pub struct ProgressModel {
    view: ProgressView,
    saved_folders: BTreeMap<OsString, Vec<ProgressRow>>,
    directories: BTreeMap<OsString, ProgressRow>,
    files: BTreeMap<OsString, ProgressRow>,
    stack: Vec<(NodeId, Option<OsString>)>,
    links: HashSet<FileIdentity>,
    dirs: HashSet<FileIdentity>,
}
impl ProgressModel {
    pub fn new(path: PathBuf, cached: Option<&CachedReport>) -> Self {
        let rows = |entries: &[Entry]| {
            entries
                .iter()
                .map(|e| {
                    (
                        e.name.clone(),
                        ProgressRow {
                            entry: e.clone(),
                            state: RowState::Cached,
                        },
                    )
                })
                .collect()
        };
        let mut saved_folders = BTreeMap::<OsString, Vec<ProgressRow>>::new();
        if let Some(saved) = cached {
            for entry in &saved.report.directories {
                if let Some(first) = std::path::Path::new(&entry.name).iter().next() {
                    saved_folders
                        .entry(first.to_owned())
                        .or_default()
                        .push(ProgressRow {
                            entry: entry.clone(),
                            state: RowState::Cached,
                        });
                }
            }
        }
        Self {
            view: ProgressView {
                path,
                directories: vec![],
                files: vec![],
                known_total: cached.map_or(0, |c| c.report.total),
                skipped: 0,
                cached_at: cached.map(|c| c.observed_at),
                phase: if cached.is_some() {
                    Phase::Refreshing
                } else {
                    Phase::Scanning
                },
            },
            saved_folders,
            directories: BTreeMap::new(),
            files: cached.map_or_else(BTreeMap::new, |c| rows(&c.report.files)),
            stack: vec![],
            links: HashSet::new(),
            dirs: HashSet::new(),
        }
    }
    pub fn observe(&mut self, event: &ScanEvent, completed: &[Entry]) {
        match event {
            ScanEvent::Entry(e) => {
                if e.parent.is_none() {
                    self.view.known_total = 0;
                }
                let first = if e.kind == EntryKind::Folder {
                    self.dirs.insert(e.identity)
                } else {
                    e.links <= 1 || self.links.insert(e.identity)
                };
                let allocation = if first { e.allocated } else { 0 };
                self.view.known_total = self.view.known_total.saturating_add(allocation);
                let top = self.stack.last().and_then(|(_, name)| name.clone());
                if let Some(name) = &top
                    && let Some(row) = self.directories.get_mut(name)
                {
                    row.entry.size = row.entry.size.saturating_add(allocation);
                }
                if e.parent == Some(0) {
                    // Replace all saved descendants together, even after a type change.
                    self.saved_folders.remove(&e.name);
                    let row = ProgressRow {
                        entry: Entry {
                            name: e.name.clone(),
                            size: if e.kind == EntryKind::Folder {
                                allocation
                            } else {
                                e.allocated
                            },
                            kind: e.kind,
                        },
                        state: if e.kind == EntryKind::Folder {
                            RowState::Scanning
                        } else {
                            RowState::Measured
                        },
                    };
                    if e.kind == EntryKind::Folder {
                        self.directories.insert(e.name.clone(), row);
                        self.files.remove(&e.name);
                    } else {
                        self.files.insert(e.name.clone(), row);
                        self.directories.remove(&e.name);
                    }
                }
                if e.kind == EntryKind::Folder {
                    self.stack.push((
                        e.id,
                        if e.parent == Some(0) {
                            Some(e.name.clone())
                        } else {
                            top
                        },
                    ));
                }
            }
            ScanEvent::DirectoryFinished {
                id,
                allocated,
                complete,
                ..
            } => {
                if self.stack.last().is_some_and(|(n, _)| n == id) {
                    let (_, top) = self.stack.pop().unwrap();
                    if *complete && !completed.is_empty() {
                        if let Some(name) = top {
                            self.directories.remove(&name);
                        }
                        for entry in completed {
                            self.directories.insert(
                                entry.name.clone(),
                                ProgressRow {
                                    entry: entry.clone(),
                                    state: RowState::Measured,
                                },
                            );
                        }
                    } else if self.stack.len() == 1
                        && let Some(row) = top.and_then(|n| self.directories.get_mut(&n))
                    {
                        row.entry.size = *allocated;
                        row.state = if *complete {
                            RowState::Measured
                        } else {
                            RowState::Scanning
                        };
                    }
                }
                if *id == 0 {
                    self.saved_folders.clear();
                    self.files.retain(|_, r| r.state != RowState::Cached);
                }
            }
            ScanEvent::ReadError { .. } => self.view.skipped += 1,
        }
    }
    pub fn view(&self) -> ProgressView {
        let mut v = self.view.clone();
        v.directories = self
            .directories
            .values()
            .chain(self.saved_folders.values().flatten())
            .cloned()
            .collect();
        v.files = self.files.values().cloned().collect();
        let rank = |a: &ProgressRow, b: &ProgressRow| {
            b.entry
                .size
                .cmp(&a.entry.size)
                .then_with(|| a.entry.name.cmp(&b.entry.name))
        };
        v.directories.sort_unstable_by(rank);
        v.files.sort_unstable_by(rank);
        v
    }
}
