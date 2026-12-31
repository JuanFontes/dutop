use dutop::{
    cache::{Cache, CacheConfig, RootStamp},
    changes::{ChangeBatch, Coverage, RescanReason},
    refresh::reconcile::{ReconcilePlan, plan_changes},
    scan,
};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::AtomicBool,
    time::{Duration, SystemTime},
};
fn batch(paths: &[&str]) -> ChangeBatch {
    let mut b = ChangeBatch::empty(vec![]);
    b.dirty_paths = paths.iter().map(PathBuf::from).collect();
    b
}
#[test]
fn overlapping_dirty_paths_collapse_to_minimal_subtrees() {
    let t = tempfile::tempdir().unwrap();
    let r = RootStamp::read(t.path()).unwrap();
    assert_eq!(
        plan_changes(&batch(&["a/b/x", "a/c", "z/y"]), &r, false),
        ReconcilePlan::Patch {
            paths: vec!["a".into(), "z".into()]
        }
    );
}
#[test]
fn rename_reconciles_old_and_new_parent() {
    let t = tempfile::tempdir().unwrap();
    let r = RootStamp::read(t.path()).unwrap();
    assert_eq!(
        plan_changes(&batch(&["a/file", "b/file"]), &r, false),
        ReconcilePlan::Patch {
            paths: vec!["a".into(), "b".into()]
        }
    );
    assert_eq!(
        plan_changes(&batch(&[]), &r, false),
        ReconcilePlan::Unchanged
    );
}
#[test]
fn uncertain_hardlink_coverage_forces_scan() {
    let t = tempfile::tempdir().unwrap();
    let r = RootStamp::read(t.path()).unwrap();
    let mut b = batch(&[]);
    b.outside_hardlink = true;
    assert_eq!(
        plan_changes(&b, &r, true),
        ReconcilePlan::FullScan(RescanReason::Hardlinks)
    );
    b.coverage = Coverage::FullScanRequired(RescanReason::HistoryLost);
    assert_eq!(
        plan_changes(&b, &r, false),
        ReconcilePlan::FullScan(RescanReason::HistoryLost)
    );
}
#[test]
fn event_path_outside_root_never_redirects_scan() {
    let t = tempfile::tempdir().unwrap();
    let r = RootStamp::read(t.path()).unwrap();
    for p in ["../outside", "/absolute", "a/../../foreign"] {
        assert_eq!(
            plan_changes(&batch(&[p]), &r, false),
            ReconcilePlan::FullScan(RescanReason::HistoryLost)
        );
    }
}
fn seed() -> (tempfile::TempDir, PathBuf, Cache, RootStamp, String) {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("root");
    fs::create_dir_all(root.join("a/deep")).unwrap();
    fs::create_dir_all(root.join("b")).unwrap();
    fs::write(root.join("a/deep/old"), vec![42; 16000]).unwrap();
    fs::write(root.join("b/unrelated"), vec![42; 8000]).unwrap();
    let stamp = RootStamp::read(&root).unwrap();
    let mut c = Cache::open(CacheConfig {
        directory: t.path().join("cache"),
        max_bytes: 4 * 1024 * 1024,
        max_staging_bytes: 4 * 1024 * 1024,
        lock_wait: Duration::from_millis(20),
    })
    .unwrap();
    let cancel = AtomicBool::new(false);
    let mut w = c.begin(&stamp, SystemTime::now()).unwrap();
    let report = scan::scan_observed(&root, &cancel, &mut w).unwrap();
    let id = c.publish(w, &report, SystemTime::now()).unwrap();
    (t, root, c, stamp, id)
}
fn same(a: &dutop::report::Report, b: &dutop::report::Report) {
    assert_eq!(a.total, b.total);
    assert_eq!(
        format!("{:?}", a.directories),
        format!("{:?}", b.directories)
    );
    assert_eq!(format!("{:?}", a.files), format!("{:?}", b.files));
}
#[test]
fn delete_removes_cached_descendants() {
    let (_t, root, mut c, s, id) = seed();
    fs::remove_dir_all(root.join("a/deep")).unwrap();
    fs::write(root.join("a/new"), vec![1; 32768]).unwrap();
    let cancel = AtomicBool::new(false);
    let mut w = c.begin_update(&s, &id, &cancel).unwrap();
    assert_eq!(
        w.replace_subtree(std::path::Path::new("a"), &cancel)
            .unwrap(),
        2
    );
    let report = w.reconcile(&cancel).unwrap();
    same(&report, &scan::scan(&root, &cancel).unwrap());
    c.publish(w, &report, SystemTime::now()).unwrap();
    same(&c.lookup(&s, &cancel).unwrap().report, &report);
}
#[test]
fn patched_reports_match_full_after_moves_growth_sparse_and_hardlinks() {
    let (_t, root, mut c, s, id) = seed();
    fs::rename(root.join("a/deep/old"), root.join("b/moved")).unwrap();
    fs::write(root.join("b/moved"), vec![2; 65536]).unwrap();
    fs::hard_link(root.join("b/moved"), root.join("a/linked")).unwrap();
    fs::File::create(root.join("a/sparse"))
        .unwrap()
        .set_len(32 * 1024 * 1024)
        .unwrap();
    let cancel = AtomicBool::new(false);
    let mut w = c.begin_update(&s, &id, &cancel).unwrap();
    w.replace_subtree(std::path::Path::new("a"), &cancel)
        .unwrap();
    w.replace_subtree(std::path::Path::new("b"), &cancel)
        .unwrap();
    let report = w.reconcile(&cancel).unwrap();
    same(&report, &scan::scan(&root, &cancel).unwrap());
    c.publish(w, &report, SystemTime::now()).unwrap();
    for child in ["a", "b"] {
        let r = RootStamp::read(&root.join(child)).unwrap();
        same(
            &c.lookup(&r, &cancel).unwrap().report,
            &scan::scan(&r.path, &cancel).unwrap(),
        );
    }
}
use dutop::{
    changes::{ChangeSource, VolumeCursor},
    refresh::{CacheMode, NoUi, RunRequest, ScanKind, run_with_source},
};
use std::{collections::VecDeque, io};
struct Fake {
    batches: VecDeque<ChangeBatch>,
    stops: usize,
    checkpoints: usize,
    mutate: Option<(PathBuf, Vec<u8>)>,
    busy: Option<PathBuf>,
}
impl Fake {
    fn new(batches: Vec<ChangeBatch>) -> Self {
        Self {
            batches: batches.into(),
            stops: 0,
            checkpoints: 0,
            mutate: None,
            busy: None,
        }
    }
}
impl ChangeSource for Fake {
    fn start(&mut self, _: &RootStamp, _: &[VolumeCursor]) -> io::Result<()> {
        Ok(())
    }
    fn checkpoint(&mut self, _: &AtomicBool) -> io::Result<ChangeBatch> {
        self.checkpoints += 1;
        if let Some(path) = &self.busy {
            fs::write(path, vec![7; (self.checkpoints + 1) * 4096])?;
        }
        if self.checkpoints == 2 {
            if let Some((p, data)) = self.mutate.take() {
                fs::write(p, data)?;
            }
        }
        Ok(self.batches.pop_front().unwrap_or_else(|| covered(&[], 99)))
    }
    fn stop(&mut self) {
        self.stops += 1
    }
}
fn covered(paths: &[&str], id: u64) -> ChangeBatch {
    let mut b = batch(paths);
    b.cursors = vec![VolumeCursor {
        volume_identity: b"fixture".to_vec(),
        event_id: id,
    }];
    b
}
fn config_at(c: &Cache) -> CacheConfig {
    CacheConfig {
        directory: c.info().unwrap().directory,
        max_bytes: 4 * 1024 * 1024,
        max_staging_bytes: 4 * 1024 * 1024,
        lock_wait: Duration::from_millis(20),
    }
}
fn warm(root: &std::path::Path, cfg: &CacheConfig, now: SystemTime) {
    let mut f = Fake::new(vec![covered(&[], 10)]);
    run_with_source(
        &RunRequest {
            depth: 1,
            directory: root.into(),
            mode: CacheMode::Refresh,
        },
        Some(cfg),
        &AtomicBool::new(false),
        &mut NoUi,
        &mut f,
        now,
    )
    .unwrap();
}
#[test]
fn incremental_replacement_rebuilds_the_ranking_at_the_requested_depth() {
    let (_t, root, c, _, _) = seed();
    let cfg = config_at(&c);
    let now = SystemTime::now();
    warm(&root, &cfg, now);
    fs::create_dir_all(root.join("a/new/out")).unwrap();
    fs::write(root.join("a/new/out/data"), vec![1; 1024 * 1024]).unwrap();
    let mut f = Fake::new(vec![covered(&["a/new"], 11), covered(&[], 12)]);
    let cancel = AtomicBool::new(false);
    let mut request = RunRequest {
        directory: root,
        mode: CacheMode::Auto,
        depth: 3,
    };
    let updated = run_with_source(&request, Some(&cfg), &cancel, &mut NoUi, &mut f, now).unwrap();
    assert_eq!(updated.stats.kind, ScanKind::Incremental);
    assert_eq!(updated.report.directories[0].name, "a/new/out");
    for mode in [CacheMode::CachedOnly, CacheMode::Disabled] {
        request.mode = mode;
        let result = dutop::refresh::run(&request, Some(&cfg), &cancel, &mut NoUi).unwrap();
        same(&updated.report, &result.report);
    }
}

#[test]
fn unchanged_history_avoids_descendant_traversal() {
    let (_t, root, c, _, _) = seed();
    let cfg = config_at(&c);
    let now = SystemTime::now();
    warm(&root, &cfg, now);
    let mut f = Fake::new(vec![covered(&[], 11)]);
    let out = run_with_source(
        &RunRequest {
            depth: 1,
            directory: root,
            mode: CacheMode::Auto,
        },
        Some(&cfg),
        &AtomicBool::new(false),
        &mut NoUi,
        &mut f,
        now,
    )
    .unwrap();
    assert_eq!(out.stats.kind, ScanKind::Unchanged);
    assert_eq!(out.stats.visited_entries, 0);
    assert_eq!(f.stops, 1);
}
#[test]
fn cursor_and_generation_commit_together() {
    let (_t, root, mut c, s, _) = seed();
    let cfg = config_at(&c);
    let now = SystemTime::now();
    warm(&root, &cfg, now);
    let old = c.lookup(&s, &AtomicBool::new(false)).unwrap();
    fs::write(root.join("a/new"), vec![1; 20000]).unwrap();
    let mut f = Fake::new(vec![covered(&["a/new"], 11), covered(&[], 12)]);
    let out = run_with_source(
        &RunRequest {
            depth: 1,
            directory: root.clone(),
            mode: CacheMode::Auto,
        },
        Some(&cfg),
        &AtomicBool::new(false),
        &mut NoUi,
        &mut f,
        now,
    )
    .unwrap();
    assert_eq!(out.stats.kind, ScanKind::Incremental);
    assert_eq!(out.stats.visited_entries, 4);
    same(
        &out.report,
        &scan::scan(&root, &AtomicBool::new(false)).unwrap(),
    );
    let new = c.lookup(&s, &AtomicBool::new(false)).unwrap();
    assert_ne!(new.generation, old.generation);
    assert_eq!(c.history(&new.generation).unwrap().cursors[0].event_id, 12);
    let mut w = c
        .begin_update(&s, &new.generation, &AtomicBool::new(false))
        .unwrap();
    w.set_history(
        &[VolumeCursor {
            volume_identity: vec![9],
            event_id: 999,
        }],
        now,
    )
    .unwrap();
    drop(w);
    assert_eq!(
        c.lookup(&s, &AtomicBool::new(false)).unwrap().generation,
        new.generation
    );
}
#[test]
fn changes_during_refresh_get_reconciled() {
    let (_t, root, c, _, _) = seed();
    let cfg = config_at(&c);
    let now = SystemTime::now();
    warm(&root, &cfg, now);
    fs::write(root.join("a/new"), b"a").unwrap();
    let mut f = Fake::new(vec![
        covered(&["a/new"], 11),
        covered(&["b/during"], 12),
        covered(&[], 13),
    ]);
    f.mutate = Some((root.join("b/during"), vec![4; 50000]));
    let out = run_with_source(
        &RunRequest {
            depth: 1,
            directory: root.clone(),
            mode: CacheMode::Auto,
        },
        Some(&cfg),
        &AtomicBool::new(false),
        &mut NoUi,
        &mut f,
        now,
    )
    .unwrap();
    same(
        &out.report,
        &scan::scan(&root, &AtomicBool::new(false)).unwrap(),
    );
    assert_eq!(f.checkpoints, 3);
}
#[test]
fn daily_full_reconciliation_is_enforced() {
    let (_t, root, c, _, _) = seed();
    let cfg = config_at(&c);
    let now = SystemTime::now();
    warm(&root, &cfg, now - Duration::from_secs(90000));
    let mut f = Fake::new(vec![covered(&[], 11)]);
    let out = run_with_source(
        &RunRequest {
            depth: 1,
            directory: root,
            mode: CacheMode::Auto,
        },
        Some(&cfg),
        &AtomicBool::new(false),
        &mut NoUi,
        &mut f,
        now,
    )
    .unwrap();
    assert_eq!(out.stats.kind, ScanKind::Full);
    assert!(out.stats.visited_entries > 0);
    assert_eq!(out.stats.fallback, Some(RescanReason::Expired));
}
#[test]
fn busy_tree_uses_bounded_fallback() {
    let (_t, root, c, s, _) = seed();
    let cfg = config_at(&c);
    let now = SystemTime::now();
    warm(&root, &cfg, now);
    let mut f = Fake::new(vec![covered(&["a/deep/old"], 11); 10]);
    f.busy = Some(root.join("a/deep/old"));
    let out = run_with_source(
        &RunRequest {
            depth: 1,
            directory: root,
            mode: CacheMode::Auto,
        },
        Some(&cfg),
        &AtomicBool::new(false),
        &mut NoUi,
        &mut f,
        now,
    )
    .unwrap();
    assert_eq!(out.stats.kind, ScanKind::Full);
    assert!(f.checkpoints <= 4);
    assert!(
        c.history(&c.lookup(&s, &AtomicBool::new(false)).unwrap().generation)
            .unwrap()
            .cursors
            .is_empty()
    );
}
#[test]
fn partial_patch_keeps_previous_snapshot() {
    use std::os::unix::fs::symlink;
    let (_t, root, mut c, s, id) = seed();
    let cancel = AtomicBool::new(false);
    let mut w = c.begin_update(&s, &id, &cancel).unwrap();
    fs::rename(root.join("a"), root.join("moved")).unwrap();
    symlink(root.join("b"), root.join("a")).unwrap();
    assert!(
        w.replace_subtree(std::path::Path::new("a"), &cancel)
            .is_err()
    );
    let report = scan::scan(&root, &cancel).unwrap();
    assert!(c.publish(w, &report, SystemTime::now()).is_err());
    assert_eq!(c.lookup(&s, &cancel).unwrap().generation, id);
}
#[test]
fn modifying_one_hardlink_updates_stored_occurrences_in_other_branches() {
    let (_t, root, mut c, s, _) = seed();
    fs::hard_link(root.join("a/deep/old"), root.join("b/alias")).unwrap();
    let cancel = AtomicBool::new(false);
    let mut w = c.begin(&s, SystemTime::now()).unwrap();
    let r = scan::scan_observed(&root, &cancel, &mut w).unwrap();
    let id = c.publish(w, &r, SystemTime::now()).unwrap();
    fs::write(root.join("b/alias"), vec![9; 90000]).unwrap();
    let mut w = c.begin_update(&s, &id, &cancel).unwrap();
    w.replace_subtree(std::path::Path::new("b"), &cancel)
        .unwrap();
    let r = w.reconcile(&cancel).unwrap();
    same(&r, &scan::scan(&root, &cancel).unwrap());
}
#[test]
fn replayed_events_validate_metadata_without_traversing_unchanged_directories() {
    let (_t, root, c, _, _) = seed();
    let cfg = config_at(&c);
    let now = SystemTime::now();
    warm(&root, &cfg, now);
    let mut f = Fake::new(vec![covered(&["a/deep/old", "a", "already-gone"], 11)]);
    let out = run_with_source(
        &RunRequest {
            depth: 1,
            directory: root,
            mode: CacheMode::Auto,
        },
        Some(&cfg),
        &AtomicBool::new(false),
        &mut NoUi,
        &mut f,
        now,
    )
    .unwrap();
    assert_eq!(out.stats.kind, ScanKind::Unchanged);
    assert_eq!(out.stats.visited_entries, 0);
    assert!(out.stats.metadata_checks > 0);
}
#[test]
fn snapshot_removed_during_event_validation_falls_back_to_live_scan() {
    let (_t, root, c, s, _) = seed();
    let cfg = config_at(&c);
    let now = SystemTime::now();
    warm(&root, &cfg, now);
    let cached = c.lookup(&s, &AtomicBool::new(false)).unwrap();
    struct Remove(PathBuf);
    impl ChangeSource for Remove {
        fn start(&mut self, _: &RootStamp, _: &[VolumeCursor]) -> io::Result<()> {
            Ok(())
        }
        fn checkpoint(&mut self, _: &AtomicBool) -> io::Result<ChangeBatch> {
            let _ = fs::remove_file(&self.0);
            Ok(covered(&[], 20))
        }
        fn stop(&mut self) {}
    }
    let mut source = Remove(cfg.directory.join(cached.generation));
    let result = run_with_source(
        &RunRequest {
            depth: 1,
            directory: root.clone(),
            mode: CacheMode::Auto,
        },
        Some(&cfg),
        &AtomicBool::new(false),
        &mut NoUi,
        &mut source,
        now,
    )
    .unwrap();
    same(
        &result.report,
        &scan::scan(&root, &AtomicBool::new(false)).unwrap(),
    );
    assert_eq!(result.stats.kind, ScanKind::Full);
    assert!(result.cache_warning.is_some());
}

#[test]
fn exhausted_staging_preserves_live_report_and_previous_generation() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("root");
    fs::create_dir(&root).unwrap();
    let cfg = CacheConfig {
        directory: temp.path().join("cache"),
        max_bytes: 65536,
        max_staging_bytes: 65536,
        lock_wait: Duration::from_millis(20),
    };
    let cancel = AtomicBool::new(false);
    let now = SystemTime::now();
    warm(&root, &cfg, now);
    let cache = Cache::open(cfg.clone()).unwrap();
    let stamp = RootStamp::read(&root).unwrap();
    let previous = cache.lookup(&stamp, &cancel).unwrap();
    for i in 0..250 {
        fs::write(root.join(format!("{i:04}{}", "a".repeat(100))), b"x").unwrap();
    }
    let mut source = Fake::new(vec![covered(&[], 11)]);
    let out = run_with_source(
        &RunRequest {
            depth: 1,
            directory: root.clone(),
            mode: CacheMode::Refresh,
        },
        Some(&cfg),
        &cancel,
        &mut NoUi,
        &mut source,
        now,
    )
    .unwrap();
    same(&out.report, &scan::scan(&root, &cancel).unwrap());
    assert!(!out.report.partial);
    assert!(out.cache_warning.is_some());
    assert_eq!(
        cache.lookup(&stamp, &cancel).unwrap().generation,
        previous.generation
    );
    assert_eq!(
        cache.history(&previous.generation).unwrap().cursors[0].event_id,
        10
    );
}
