//! Raw observations are independent of report ranking and hard-link attribution.
use crate::report::EntryKind;
use std::ffi::OsString;

pub type NodeId = u64;

// Windows/ReFS requires the full 128-bit file ID. Unix cache blobs stay 64-bit.
#[cfg(windows)]
pub type FileIndex = u128;
#[cfg(not(windows))]
pub type FileIndex = u64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FileIdentity {
    pub device: u64,
    pub inode: FileIndex,
}

#[derive(Debug, Clone)]
pub struct ObservedEntry {
    pub id: NodeId,
    pub parent: Option<NodeId>,
    pub name: OsString,
    pub kind: EntryKind,
    pub identity: FileIdentity,
    pub allocated: u64,
    pub links: u64,
    pub modified_ns: i128,
    pub changed_ns: i128,
}

#[derive(Debug, Clone)]
pub enum ScanEvent {
    Entry(ObservedEntry),
    DirectoryFinished {
        id: NodeId,
        allocated: u64,
        complete: bool,
        traversed: bool,
    },
    ReadError {
        parent: NodeId,
        name: Option<OsString>,
    },
}

pub trait ScanObserver {
    fn observe(&mut self, event: &ScanEvent);
}

pub(super) struct Ignore;
impl ScanObserver for Ignore {
    fn observe(&mut self, _: &ScanEvent) {}
}
