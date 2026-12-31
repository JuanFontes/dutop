use super::*;
use crate::{
    cache::{CachedReport, History},
    changes::{ChangeBatch, Coverage, RescanReason},
    refresh::reconcile::{ReconcilePlan, plan_changes},
};
use std::time::Duration;
struct Source<'a>(&'a mut dyn ChangeSource);
impl Drop for Source<'_> {
    fn drop(&mut self) {
        self.0.stop()
    }
}
fn cancelled(flag: &AtomicBool) -> io::Result<()> {
    if flag.load(Ordering::Relaxed) {
        Err(io::ErrorKind::Interrupted.into())
    } else {
        Ok(())
    }
}
fn reason(e: &io::Error) -> RescanReason {
    if e.kind() == io::ErrorKind::TimedOut {
        RescanReason::Timeout
    } else {
        RescanReason::Unsupported
    }
}
fn checkpoint(source: &mut Source<'_>, cancel: &AtomicBool) -> io::Result<ChangeBatch> {
    match source.0.checkpoint(cancel) {
        Ok(b) => Ok(b),
        Err(e) if e.kind() == io::ErrorKind::Interrupted => Err(e),
        Err(e) => Ok(ChangeBatch {
            coverage: Coverage::FullScanRequired(reason(&e)),
            ..ChangeBatch::empty(vec![])
        }),
    }
}
fn history_usable(h: &History, now: SystemTime) -> Result<(), RescanReason> {
    if h.cursors.is_empty() {
        return Err(RescanReason::MissingCursor);
    }
    if !h.single_volume {
        return Err(RescanReason::MountChanged);
    }
    if now
        .duration_since(h.last_full)
        .map_or(true, |d| d >= Duration::from_secs(86400))
    {
        return Err(RescanReason::Expired);
    }
    Ok(())
}
#[allow(clippy::too_many_arguments)]
pub(super) fn execute(
    request: &RunRequest,
    root: &RootStamp,
    mut cache: Option<&mut Cache>,
    cached: Option<CachedReport>,
    cancel: &AtomicBool,
    ui: &mut dyn UiSink,
    model: &mut Option<ProgressModel>,
    source: &mut dyn ChangeSource,
    now: SystemTime,
    mut warning: Option<String>,
) -> io::Result<RunOutcome> {
    let mut source = Source(source);
    let mut stats = ScanStats {
        kind: ScanKind::Full,
        visited_entries: 0,
        metadata_checks: 0,
        fallback: None,
    };
    let history = cached
        .as_ref()
        .and_then(|c| cache.as_ref()?.history(&c.generation).ok());
    let warm = request.mode == CacheMode::Auto
        && history
            .as_ref()
            .is_some_and(|h| history_usable(h, now).is_ok());
    if request.mode == CacheMode::Auto {
        stats.fallback = history.as_ref().and_then(|h| history_usable(h, now).err());
    }
    // Observing one's own cache writes cannot establish a quiet checkpoint. Keep
    // counting them normally, but do one bounded full observation without a cursor.
    let inside = cache
        .as_ref()
        .is_some_and(|c| c.info().is_ok_and(|i| i.directory.starts_with(&root.path)));
    let mut active = cache.is_some() && request.mode != CacheMode::Disabled && !inside;
    if active {
        let previous = if warm {
            history.as_ref().map_or(&[][..], |h| h.cursors.as_slice())
        } else {
            &[]
        };
        if let Err(e) = source.0.start(root, previous) {
            stats.fallback = Some(reason(&e));
            active = false;
            if warm && e.kind() != io::ErrorKind::Unsupported {
                source.0.stop();
                active = source.0.start(root, &[]).is_ok();
            }
        }
    }
    let mut writer = None;
    let mut report = None;
    let mut last_full = now;
    let mut initial = None;
    if active && warm && stats.fallback.is_none() {
        let mut batch = checkpoint(&mut source, cancel)?;
        match cache.as_deref().unwrap().filter_changes(
            &cached.as_ref().unwrap().generation,
            root,
            &mut batch,
            cancel,
        ) {
            Ok(n) => stats.metadata_checks += n,
            Err(e) => {
                if matches!(&e,CacheError::Io(e) if e.kind()==io::ErrorKind::Interrupted) {
                    return Err(io_error(e));
                }
                warning = Some(e.to_string());
                batch.coverage = Coverage::FullScanRequired(RescanReason::HistoryLost);
            }
        }
        let h = history.as_ref().unwrap();
        match plan_changes(&batch, root, h.hardlinks) {
            ReconcilePlan::Unchanged => {
                cancelled(cancel)?;
                if RootStamp::read(&root.path)? != *root {
                    return Err(io::Error::other("Root changed during validation"));
                }
                stats.kind = ScanKind::Unchanged;
                return Ok(RunOutcome {
                    report: cached.unwrap().report,
                    cached_at: None,
                    cache_warning: warning,
                    stats,
                });
            }
            ReconcilePlan::FullScan(r) => stats.fallback = Some(r),
            ReconcilePlan::Patch { .. } => {
                match cache.as_deref_mut().unwrap().begin_update(
                    root,
                    &cached.as_ref().unwrap().generation,
                    cancel,
                ) {
                    Ok(w) => {
                        writer = Some(w);
                        last_full = h.last_full;
                        initial = Some(batch);
                        stats.kind = ScanKind::Incremental;
                    }
                    Err(e) => {
                        if matches!(&e,CacheError::Io(e) if e.kind()==io::ErrorKind::Interrupted) {
                            return Err(io_error(e));
                        }
                        warning = Some(e.to_string());
                    }
                }
            }
        }
    }
    if writer.is_none() {
        let (r, w, n) = full_scan(
            root,
            request.depth,
            cache.as_deref_mut(),
            cancel,
            ui,
            model,
            &mut warning,
        )?;
        stats.visited_entries += n;
        report = Some(r);
        writer = w;
    }
    let mut covered = None;
    let mut fallback = false;
    if let Some(candidate) = writer
        .as_mut()
        .filter(|_| active && report.as_ref().is_none_or(|r| !r.partial))
    {
        for _ in 0..3 {
            cancelled(cancel)?;
            let mut batch = if let Some(b) = initial.take() {
                b
            } else {
                checkpoint(&mut source, cancel)?
            };
            let validation = candidate
                .filter_changes(&mut batch, cancel)
                .and_then(|n| candidate.coverage_flags().map(|flags| (n, flags)));
            let (checks, (links, single)) = match validation {
                Ok(v) => v,
                Err(e) => {
                    if matches!(&e,CacheError::Io(e) if e.kind()==io::ErrorKind::Interrupted) {
                        return Err(io_error(e));
                    }
                    warning = Some(e.to_string());
                    stats.fallback = Some(RescanReason::HistoryLost);
                    fallback = true;
                    break;
                }
            };
            stats.metadata_checks += checks;
            let plan = if single {
                plan_changes(&batch, root, links)
            } else {
                ReconcilePlan::FullScan(RescanReason::MountChanged)
            };
            match plan {
                ReconcilePlan::Unchanged => {
                    if batch.cursors.is_empty() {
                        stats.fallback = Some(RescanReason::MissingCursor);
                        fallback = true;
                    } else {
                        covered = Some(batch.cursors);
                    }
                    break;
                }
                ReconcilePlan::FullScan(r) => {
                    stats.fallback = Some(r);
                    fallback = true;
                    break;
                }
                ReconcilePlan::Patch { paths } => {
                    let result = (|| -> Result<Report, CacheError> {
                        for path in paths {
                            stats.visited_entries += candidate.replace_subtree(&path, cancel)?;
                        }
                        candidate.reconcile_at_depth(cancel, request.depth)
                    })();
                    match result {
                        Ok(r) => report = Some(r),
                        Err(e) => {
                            if matches!(&e,CacheError::Io(e) if e.kind()==io::ErrorKind::Interrupted)
                            {
                                return Err(io_error(e));
                            }
                            stats.fallback = Some(RescanReason::HistoryLost);
                            fallback = true;
                            break;
                        }
                    }
                    // Newly introduced hard links may connect to outside-root modifications.
                    if batch.outside_hardlink {
                        match candidate.coverage_flags() {
                            Ok((false, _)) => (),
                            result => {
                                if let Err(e) = result {
                                    warning = Some(e.to_string());
                                }
                                stats.fallback = Some(RescanReason::Hardlinks);
                                fallback = true;
                                break;
                            }
                        }
                    }
                }
            }
        }
        if covered.is_none() {
            fallback = true;
            stats.fallback.get_or_insert(RescanReason::Busy);
        }
    }
    if fallback {
        drop(writer.take());
        source.0.stop();
        stats.kind = ScanKind::Full;
        last_full = now;
        *model = ui
            .enabled()
            .then(|| ProgressModel::new(root.path.clone(), None));
        let (r, w, n) = full_scan(
            root,
            request.depth,
            cache.as_deref_mut(),
            cancel,
            ui,
            model,
            &mut warning,
        )?;
        report = Some(r);
        writer = w;
        stats.visited_entries += n;
    }
    cancelled(cancel)?;
    let report = report.ok_or_else(|| io::Error::other("incremental report unavailable"))?;
    if let (Some(cache), Some(mut writer)) = (cache, writer)
        && !report.partial
    {
        let result = writer
            .set_history(covered.as_deref().unwrap_or(&[]), last_full)
            .and_then(|()| {
                cache
                    .publish(writer, &report, SystemTime::now())
                    .map(|_| ())
            });
        if let Err(e) = result {
            warning = Some(e.to_string())
        }
    }
    Ok(RunOutcome {
        report,
        cached_at: None,
        cache_warning: warning,
        stats,
    })
}
