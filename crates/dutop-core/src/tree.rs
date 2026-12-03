//! A completed observation for desktop navigation. Queries never touch the disk.
use crate::{
    report::EntryKind,
    scan::{
        self,
        observer::{ScanEvent, ScanObserver},
    },
};
use std::{
    ffi::OsString,
    io,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

#[derive(Debug)]
pub struct Node {
    pub name: OsString,
    pub parent: Option<usize>,
    pub kind: EntryKind,
    pub allocated: u64,
    pub complete: bool,
    children: Vec<usize>,
    folder_count: usize,
}

#[derive(Debug, Default)]
pub struct Snapshot {
    pub root: PathBuf,
    pub nodes: Vec<Node>,
    pub partial: bool,
    pub skipped: usize,
}

impl Snapshot {
    pub fn scan(root: &Path, cancel: &AtomicBool) -> io::Result<Self> {
        Self::scan_with(root, cancel, &mut |_| {})
    }

    pub fn scan_with(
        root: &Path,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(usize),
    ) -> io::Result<Self> {
        let mut builder = Builder {
            snapshot: Self::default(),
            progress,
        };
        let report = scan::scan_observed(root, cancel, &mut builder)?;
        builder.snapshot.root = report.path;
        builder.snapshot.partial = report.partial;
        builder.snapshot.skipped = report.skipped;
        // Rank once, not on every UI frame. Queries are bounded by the top limit.
        for i in 0..builder.snapshot.nodes.len() {
            if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let mut children = std::mem::take(&mut builder.snapshot.nodes[i].children);
            children.sort_unstable_by(|&a, &b| {
                let nodes = &builder.snapshot.nodes;
                (nodes[b].kind == EntryKind::Folder)
                    .cmp(&(nodes[a].kind == EntryKind::Folder))
                    .then_with(|| nodes[b].allocated.cmp(&nodes[a].allocated))
                    .then_with(|| nodes[a].name.cmp(&nodes[b].name))
            });
            builder.snapshot.nodes[i].children = children;
        }
        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        Ok(builder.snapshot)
    }

    /// Files includes links, matching the CLI's files/links panel.
    pub fn children(&self, parent: usize, kind: EntryKind, top: usize) -> Vec<usize> {
        let Some(node) = self.nodes.get(parent) else {
            return vec![];
        };
        let children = if kind == EntryKind::Folder {
            &node.children[..node.folder_count]
        } else {
            &node.children[node.folder_count..]
        };
        children.iter().take(top.clamp(1, 99)).copied().collect()
    }

    pub fn counts(&self, parent: usize) -> (usize, usize) {
        let Some(node) = self.nodes.get(parent) else {
            return (0, 0);
        };
        let dirs = node.folder_count;
        (dirs, node.children.len() - dirs)
    }

    pub fn path(&self, node: usize) -> PathBuf {
        let mut parts = Vec::new();
        let mut current = node;
        while let Some(parent) = self.nodes[current].parent {
            parts.push(&self.nodes[current].name);
            current = parent;
        }
        let mut path = self.root.clone();
        for part in parts.into_iter().rev() {
            path.push(part);
        }
        path
    }
}

struct Builder<'a> {
    snapshot: Snapshot,
    progress: &'a mut dyn FnMut(usize),
}
impl ScanObserver for Builder<'_> {
    fn observe(&mut self, event: &ScanEvent) {
        match event {
            ScanEvent::Entry(entry) => {
                // Scanner IDs are contiguous and emitted before their descendants.
                debug_assert_eq!(entry.id as usize, self.snapshot.nodes.len());
                let id = self.snapshot.nodes.len();
                let parent = entry.parent.map(|id| id as usize);
                self.snapshot.nodes.push(Node {
                    name: entry.name.clone(),
                    parent,
                    kind: entry.kind,
                    allocated: entry.allocated,
                    complete: entry.kind != EntryKind::Folder,
                    children: Vec::new(),
                    folder_count: 0,
                });
                if let Some(parent) = parent {
                    self.snapshot.nodes[parent].children.push(id);
                    self.snapshot.nodes[parent].folder_count +=
                        usize::from(entry.kind == EntryKind::Folder);
                }
                (self.progress)(self.snapshot.nodes.len());
            }
            ScanEvent::DirectoryFinished {
                id,
                allocated,
                complete,
                ..
            } => {
                let node = &mut self.snapshot.nodes[*id as usize];
                node.allocated = *allocated;
                node.complete = *complete;
            }
            ScanEvent::ReadError { .. } => {}
        }
    }
}
