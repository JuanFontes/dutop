//! Platform-neutral coverage. Events are hints for metadata reads, never byte deltas.
use crate::cache::RootStamp;
use std::{
    io,
    path::{Component, PathBuf},
    sync::atomic::AtomicBool,
};
#[cfg(target_os = "macos")]
mod macos;
mod unsupported;
#[cfg(target_os = "macos")]
pub use macos::NativeSource;
pub use unsupported::NativeSource as UnsupportedSource;
#[cfg(not(target_os = "macos"))]
pub use unsupported::NativeSource;
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VolumeCursor {
    pub volume_identity: Vec<u8>,
    pub event_id: u64,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RescanReason {
    Unsupported,
    HistoryLost,
    RootChanged,
    MountChanged,
    Timeout,
    Expired,
    Hardlinks,
    Busy,
    MissingCursor,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Coverage {
    Complete,
    FullScanRequired(RescanReason),
}
#[derive(Debug, Clone)]
pub struct ChangeBatch {
    pub dirty_paths: Vec<PathBuf>,
    pub recursive_paths: Vec<PathBuf>,
    pub cursors: Vec<VolumeCursor>,
    pub coverage: Coverage,
    pub outside_hardlink: bool,
}
impl ChangeBatch {
    pub fn empty(cursors: Vec<VolumeCursor>) -> Self {
        Self {
            dirty_paths: vec![],
            recursive_paths: vec![],
            cursors,
            coverage: Coverage::Complete,
            outside_hardlink: false,
        }
    }
}
pub trait ChangeSource {
    fn start(&mut self, root: &RootStamp, previous: &[VolumeCursor]) -> io::Result<()>;
    fn checkpoint(&mut self, cancelled: &AtomicBool) -> io::Result<ChangeBatch>;
    fn stop(&mut self);
}
pub struct RawChange {
    pub path: PathBuf,
    pub flags: u32,
}
pub fn normalize(
    _root: &RootStamp,
    events: Vec<RawChange>,
    cursors: Vec<VolumeCursor>,
    lost: bool,
    outside_hardlink: bool,
    mount_changed: bool,
) -> ChangeBatch {
    let mut batch = ChangeBatch::empty(cursors);
    batch.outside_hardlink = outside_hardlink;
    if lost {
        batch.coverage = Coverage::FullScanRequired(RescanReason::HistoryLost)
    }
    if mount_changed {
        batch.coverage = Coverage::FullScanRequired(RescanReason::MountChanged)
    }
    for event in events {
        if event.flags & !0x007f_ffff != 0
            || event.flags & 0xe != 0
            || event
                .path
                .components()
                .any(|p| !matches!(p, Component::Normal(_) | Component::CurDir))
        {
            batch.coverage = Coverage::FullScanRequired(RescanReason::HistoryLost);
            continue;
        }
        if event.flags & 0x20 != 0 {
            batch.coverage = Coverage::FullScanRequired(RescanReason::RootChanged);
        }
        if event.flags & 0xc0 != 0 {
            batch.coverage = Coverage::FullScanRequired(RescanReason::MountChanged);
        }
        if event.flags & 1 != 0 {
            batch.recursive_paths.push(event.path);
        } else if event.flags & !0x10 != 0 {
            batch.dirty_paths.push(event.path);
        }
    }
    batch
}
