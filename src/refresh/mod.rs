//! Policy around scanning/cache. No terminal cursor control lives here.
mod incremental;
pub mod reconcile;
use crate::changes::{ChangeSource, NativeSource, UnsupportedSource};
use crate::{
    cache::{Cache, CacheConfig, CacheError, GenerationWriter, RootStamp},
    report::{
        Report,
        folders::Folders,
        progress::{ProgressModel, ProgressView},
    },
    scan::{
        observer::{ScanEvent, ScanObserver},
        scan_observed_checked,
    },
};
use std::{
    io,
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
    time::SystemTime,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheMode {
    Auto,
    CachedOnly,
    Refresh,
    Disabled,
}
pub struct RunRequest {
    pub directory: PathBuf,
    pub depth: usize,
    pub mode: CacheMode,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanKind {
    Full,
    Incremental,
    Unchanged,
    Cached,
}
#[derive(Debug)]
pub struct ScanStats {
    pub kind: ScanKind,
    pub visited_entries: u64,
    pub metadata_checks: u64,
    pub fallback: Option<crate::changes::RescanReason>,
}
pub struct RunOutcome {
    pub stats: ScanStats,
    pub report: Report,
    pub cached_at: Option<SystemTime>,
    pub cache_warning: Option<String>,
}
pub trait UiSink {
    fn update(&mut self, view: &ProgressView);
    fn wants_update(&mut self) -> bool;
    fn enabled(&self) -> bool {
        true
    }
}
pub struct NoUi;
impl UiSink for NoUi {
    fn update(&mut self, _: &ProgressView) {}
    fn wants_update(&mut self) -> bool {
        false
    }
    fn enabled(&self) -> bool {
        false
    }
}

fn io_error(error: CacheError) -> io::Error {
    match error {
        CacheError::Io(e) => e,
        other => io::Error::other(other.to_string()),
    }
}

pub fn run(
    request: &RunRequest,
    config: Option<&CacheConfig>,
    cancelled: &AtomicBool,
    ui: &mut dyn UiSink,
) -> io::Result<RunOutcome> {
    run_with_source(
        request,
        config,
        cancelled,
        ui,
        &mut UnsupportedSource,
        SystemTime::now(),
    )
}
pub fn run_native(
    request: &RunRequest,
    config: Option<&CacheConfig>,
    cancelled: &AtomicBool,
    ui: &mut dyn UiSink,
) -> io::Result<RunOutcome> {
    #[cfg(target_os = "macos")]
    let mut source = NativeSource::default();
    #[cfg(not(target_os = "macos"))]
    let mut source = NativeSource;
    run_with_source(
        request,
        config,
        cancelled,
        ui,
        &mut source,
        SystemTime::now(),
    )
}
pub fn run_with_source(
    request: &RunRequest,
    config: Option<&CacheConfig>,
    cancelled: &AtomicBool,
    ui: &mut dyn UiSink,
    source: &mut dyn ChangeSource,
    now: SystemTime,
) -> io::Result<RunOutcome> {
    if cancelled.load(Ordering::Relaxed) {
        return Err(io::ErrorKind::Interrupted.into());
    }
    let root = RootStamp::read(&request.directory)?;
    let mut warning = None;
    let mut cache = if request.mode == CacheMode::Disabled {
        None
    } else {
        match config {
            Some(config) => match Cache::open(config.clone()) {
                Ok(c) => Some(c),
                Err(e) => {
                    warning = Some(e.to_string());
                    None
                }
            },
            None => {
                warning = Some("Cache location unavailable; scanning without caching".into());
                None
            }
        }
    };
    let cached = if matches!(request.mode, CacheMode::Auto | CacheMode::CachedOnly) {
        match cache
            .as_ref()
            .map(|c| c.lookup_at_depth(&root, cancelled, request.depth))
        {
            Some(Ok(c)) => Some(c),
            Some(Err(CacheError::Miss)) | None => None,
            Some(Err(e)) => {
                if matches!(&e,CacheError::Io(e) if e.kind()==io::ErrorKind::Interrupted) {
                    return Err(io_error(e));
                }
                warning = Some(e.to_string());
                None
            }
        }
    } else {
        None
    };
    if request.mode == CacheMode::CachedOnly {
        return cached
            .map(|c| RunOutcome {
                stats: ScanStats {
                    kind: ScanKind::Cached,
                    visited_entries: 0,
                    metadata_checks: 0,
                    fallback: None,
                },
                report: c.report,
                cached_at: Some(c.observed_at),
                cache_warning: None,
            })
            .ok_or_else(|| {
                io::Error::other(warning.unwrap_or_else(|| CacheError::Miss.to_string()))
            });
    }
    let mut model = ui
        .enabled()
        .then(|| ProgressModel::new(root.path.clone(), cached.as_ref()));
    if let Some(model) = &model {
        ui.update(&model.view());
    }
    incremental::execute(
        request,
        &root,
        cache.as_mut(),
        cached,
        cancelled,
        ui,
        &mut model,
        source,
        now,
        warning,
    )
}

fn full_scan(
    root: &RootStamp,
    depth: usize,
    cache: Option<&mut Cache>,
    cancelled: &AtomicBool,
    ui: &mut dyn UiSink,
    model: &mut Option<ProgressModel>,
    warning: &mut Option<String>,
) -> io::Result<(Report, Option<GenerationWriter>, u64)> {
    let writer = cache.and_then(|cache| match cache.begin(root, SystemTime::now()) {
        Ok(w) => Some(w),
        Err(e) => {
            *warning = Some(e.to_string());
            None
        }
    });
    struct Observer<'a> {
        folders: Folders,
        writer: Option<GenerationWriter>,
        model: &'a mut Option<ProgressModel>,
        ui: &'a mut dyn UiSink,
        visited: u64,
    }
    impl ScanObserver for Observer<'_> {
        fn observe(&mut self, event: &ScanEvent) {
            if matches!(event, ScanEvent::Entry(_)) {
                self.visited += 1;
            }
            if let Some(w) = &mut self.writer {
                w.observe(event)
            }
            let completed = self.folders.observe(event);
            if let Some(m) = self.model {
                m.observe(event, completed);
                if self.ui.wants_update() {
                    self.ui.update(&m.view());
                }
            }
        }
    }
    let mut observer = Observer {
        folders: Folders::new(depth),
        writer,
        model,
        ui,
        visited: 0,
    };
    let mut report = scan_observed_checked(&root.path, root.identity, cancelled, &mut observer)?;
    report.directories = observer.folders.ranked();
    let visited = observer.visited;
    let mut writer = observer.writer.take();
    // SQLite can roll back the whole staged transaction when it fills up.
    // Its observer failure must not turn a complete filesystem report into an
    // event-filter error, or be mistaken for a reusable candidate.
    if let Some(error) = writer.as_ref().and_then(GenerationWriter::error) {
        *warning = Some(error.to_string());
        writer = None;
    }
    if let Some(model) = model {
        ui.update(&model.view());
    }
    Ok((report, writer, visited))
}
