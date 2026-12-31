//! Select disjoint folder rows from a depth-first stream of directory totals.
use super::{Entry, EntryKind};
use crate::scan::observer::ScanEvent;
use std::{ffi::OsStr, path::PathBuf};

struct Branch {
    start: usize,
    covered: u64,
}

pub(crate) struct Folders {
    depth: usize,
    level: usize,
    path: PathBuf,
    stack: Vec<Branch>,
    rows: Vec<Entry>,
}

impl Folders {
    pub fn new(depth: usize) -> Self {
        Self {
            depth: depth.max(1),
            level: 0,
            path: PathBuf::new(),
            stack: Vec::new(),
            rows: Vec::new(),
        }
    }

    pub fn enter(&mut self, name: &OsStr) {
        self.level += 1;
        if self.level <= self.depth {
            self.path.push(name);
            self.stack.push(Branch {
                start: self.rows.len(),
                covered: 0,
            });
        }
    }

    // A parent's direct files and metadata remain in the full scan total.
    // Compare against the rows actually retained so small omissions cannot
    // compound at successive levels. Never split a partially read branch.
    pub fn leave(&mut self, total: u64, complete: bool) -> &[Entry] {
        self.level -= 1;
        if self.level >= self.depth {
            return &[];
        }
        let branch = self.stack.pop().expect("balanced folder stream");
        let covered = if complete && total > 0 && branch.covered >= total - total / 10 {
            branch.covered
        } else {
            self.rows.truncate(branch.start);
            self.rows.push(Entry {
                name: self.path.as_os_str().to_owned(),
                size: total,
                kind: EntryKind::Folder,
            });
            total
        };
        self.path.pop();
        if let Some(parent) = self.stack.last_mut() {
            parent.covered += covered;
            &[]
        } else {
            &self.rows[branch.start..]
        }
    }

    /// Only completed first-level branches can be committed to a live preview.
    pub fn observe(&mut self, event: &ScanEvent) -> &[Entry] {
        match event {
            ScanEvent::Entry(e) if e.parent.is_some() && e.kind == EntryKind::Folder => {
                self.enter(&e.name);
            }
            ScanEvent::DirectoryFinished {
                id,
                allocated,
                complete,
                ..
            } if *id != 0 => {
                return self.leave(*allocated, *complete);
            }
            _ => {}
        }
        &[]
    }

    pub fn ranked(mut self) -> Vec<Entry> {
        self.rows
            .sort_unstable_by(|a, b| b.size.cmp(&a.size).then_with(|| a.name.cmp(&b.name)));
        self.rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_at_ninety_percent_only_on_complete_positive_totals() {
        for (total, child, complete, expected) in [
            (100, 90, true, "a/b"),
            (101, 90, true, "a"),
            (100, 89, true, "a"),
            (0, 0, true, "a"),
            (100, 100, false, "a"),
            (u64::MAX, u64::MAX, true, "a/b"),
        ] {
            let mut folders = Folders::new(3);
            folders.enter(OsStr::new("a"));
            folders.enter(OsStr::new("b"));
            folders.leave(child, true);
            folders.leave(total, complete);
            let rows = folders.ranked();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].name, expected);
            assert_eq!(rows[0].size, if expected == "a" { total } else { child });
        }
    }

    #[test]
    fn coverage_is_measured_across_the_retained_paths() {
        let mut folders = Folders::new(3);
        for name in ["z", "a"] {
            folders.enter(OsStr::new(name));
            folders.enter(OsStr::new("b"));
            folders.enter(OsStr::new("c"));
            folders.leave(81, true);
            folders.leave(90, true);
            folders.leave(100, true);
        }
        let rows = folders.ranked();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].name, "a");
        assert_eq!(rows[1].name, "z");
    }
}
