mod support;
use dutop::{
    cache::{Cache, CacheConfig, RootStamp},
    scan::scan_observed,
};
use std::{
    fs,
    os::unix::fs::symlink,
    sync::atomic::AtomicBool,
    time::{Duration, SystemTime},
};

fn config(directory: &std::path::Path) -> CacheConfig {
    CacheConfig {
        directory: directory.join("cache"),
        max_bytes: 256 * 1024 * 1024,
        max_staging_bytes: 256 * 1024 * 1024,
        lock_wait: Duration::from_millis(20),
    }
}

#[test]
fn uncommitted_generation_is_invisible_and_drop_discards_staging() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    support::file(root.path(), "folder/data", 8192);
    let mut cache = Cache::open(config(tmp.path())).unwrap();
    let mut writer = cache
        .begin(&RootStamp::read(root.path()).unwrap(), SystemTime::now())
        .unwrap();
    let report = scan_observed(root.path(), &AtomicBool::new(false), &mut writer).unwrap();
    assert_eq!(cache.info().unwrap().snapshots, 0);
    drop(writer);
    assert_eq!(cache.info().unwrap().staging_bytes, 0);
    let mut writer = cache
        .begin(&RootStamp::read(root.path()).unwrap(), SystemTime::now())
        .unwrap();
    scan_observed(root.path(), &AtomicBool::new(false), &mut writer).unwrap();
    cache.publish(writer, &report, SystemTime::now()).unwrap();
    assert_eq!(cache.info().unwrap().snapshots, 1);
}

#[test]
fn partial_preserves_previous_generation() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    support::file(root.path(), "data", 8192);
    let mut cache = Cache::open(config(tmp.path())).unwrap();
    for partial in [false, true] {
        let mut writer = cache
            .begin(&RootStamp::read(root.path()).unwrap(), SystemTime::now())
            .unwrap();
        let mut report = scan_observed(root.path(), &AtomicBool::new(false), &mut writer).unwrap();
        report.partial = partial;
        assert_eq!(
            cache.publish(writer, &report, SystemTime::now()).is_err(),
            partial
        );
        assert_eq!(cache.info().unwrap().snapshots, 1);
    }
}

#[test]
fn failed_publication_does_not_evict_previous_observation() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let mut cfg = config(tmp.path());
    let stamp = RootStamp::read(root.path()).unwrap();
    let mut cache = Cache::open(cfg.clone()).unwrap();
    let mut writer = cache.begin(&stamp, SystemTime::now()).unwrap();
    let report = scan_observed(root.path(), &AtomicBool::new(false), &mut writer).unwrap();
    let previous = cache.publish(writer, &report, SystemTime::now()).unwrap();
    cfg.max_bytes = cache.info().unwrap().committed_bytes;
    let mut cache = Cache::open(cfg.clone()).unwrap();
    let mut writer = cache.begin(&stamp, SystemTime::now()).unwrap();
    scan_observed(root.path(), &AtomicBool::new(false), &mut writer).unwrap();
    let staged = fs::read_dir(&cfg.directory)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .find(|name| name.to_string_lossy().starts_with(".staging-"))
        .unwrap();
    let destination = cfg.directory.join(staged.to_string_lossy().replacen(
        ".staging-",
        "snapshot-",
        1,
    ));
    fs::create_dir(destination).unwrap(); // A publication failure after successful staging.
    assert!(cache.publish(writer, &report, SystemTime::now()).is_err());
    assert_eq!(
        cache
            .lookup(&stamp, &AtomicBool::new(false))
            .unwrap()
            .generation,
        previous
    );
}

#[test]
fn budget_rejects_oversized_generation_and_evicts_oldest() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let mut cfg = config(tmp.path());
    cfg.max_bytes = 1024;
    let mut cache = Cache::open(cfg.clone()).unwrap();
    let mut writer = cache
        .begin(&RootStamp::read(root.path()).unwrap(), SystemTime::now())
        .unwrap();
    let report = scan_observed(root.path(), &AtomicBool::new(false), &mut writer).unwrap();
    assert!(cache.publish(writer, &report, SystemTime::now()).is_err());
    assert_eq!(cache.info().unwrap().snapshots, 0);
    cfg.max_bytes = 256 * 1024 * 1024;
    let mut cache = Cache::open(cfg.clone()).unwrap();
    let mut writer = cache
        .begin(&RootStamp::read(root.path()).unwrap(), SystemTime::now())
        .unwrap();
    let report = scan_observed(root.path(), &AtomicBool::new(false), &mut writer).unwrap();
    cache.publish(writer, &report, SystemTime::now()).unwrap();
    cfg.max_bytes = cache.info().unwrap().committed_bytes;
    let second = tempfile::tempdir().unwrap();
    let mut cache = Cache::open(cfg.clone()).unwrap();
    let mut writer = cache
        .begin(&RootStamp::read(second.path()).unwrap(), SystemTime::now())
        .unwrap();
    let report = scan_observed(second.path(), &AtomicBool::new(false), &mut writer).unwrap();
    cache.publish(writer, &report, SystemTime::now()).unwrap();
    assert_eq!(cache.info().unwrap().snapshots, 1);
    assert!(cache.info().unwrap().committed_bytes <= cfg.max_bytes);
}

#[test]
fn busy_writer_is_reported_without_hiding_committed_data() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let mut first = Cache::open(config(tmp.path())).unwrap();
    let _writer = first
        .begin(&RootStamp::read(root.path()).unwrap(), SystemTime::now())
        .unwrap();
    let mut second = Cache::open(config(tmp.path())).unwrap();
    assert!(
        second
            .begin(&RootStamp::read(root.path()).unwrap(), SystemTime::now())
            .is_err()
    );
    assert_eq!(second.info().unwrap().snapshots, 0);
}

#[test]
fn cache_clear_never_follows_foreign_symlinks_or_removes_unknown_files() {
    let tmp = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("keep"), b"keep").unwrap();
    let cfg = config(tmp.path());
    let mut cache = Cache::open(cfg.clone()).unwrap();
    symlink(
        outside.path().join("keep"),
        cfg.directory.join("snapshot-foreign.db"),
    )
    .unwrap();
    fs::write(cfg.directory.join("other.txt"), b"keep too").unwrap();
    cache.clear().unwrap();
    assert_eq!(fs::read(outside.path().join("keep")).unwrap(), b"keep");
    assert!(cfg.directory.join("other.txt").exists());
    assert!(Cache::open(config(outside.path()).clone()).is_ok());
}

#[test]
fn storage_preserves_raw_names_and_unsigned_file_identities() {
    use dutop::scan::observer::{ScanEvent, ScanObserver};
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};
    struct Raw<'a>(&'a mut dutop::cache::GenerationWriter);
    impl ScanObserver for Raw<'_> {
        fn observe(&mut self, event: &ScanEvent) {
            let mut event = event.clone();
            if let ScanEvent::Entry(entry) = &mut event
                && entry.parent.is_some()
            {
                entry.name = OsString::from_vec(b"raw-\xff".to_vec());
                entry.identity.device = u64::MAX;
                entry.identity.inode = u64::MAX;
            }
            self.0.observe(&event);
        }
    }
    let root = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    support::file(root.path(), "data", 8192);
    let stamp = RootStamp::read(root.path()).unwrap();
    let mut cache = Cache::open(config(state.path())).unwrap();
    let mut writer = cache.begin(&stamp, SystemTime::now()).unwrap();
    let report =
        scan_observed(root.path(), &AtomicBool::new(false), &mut Raw(&mut writer)).unwrap();
    cache.publish(writer, &report, SystemTime::now()).unwrap();
    let cached = cache.lookup(&stamp, &AtomicBool::new(false)).unwrap();
    assert_eq!(
        cached.report.files[0].name,
        OsString::from_vec(b"raw-\xff".to_vec())
    );
    assert_eq!(cached.report.files[0].size, report.files[0].size);
}

#[test]
fn corrupt_managed_snapshots_are_counted_and_clearable() {
    let root = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    let cfg = config(state.path());
    let mut cache = Cache::open(cfg.clone()).unwrap();
    let stamp = RootStamp::read(root.path()).unwrap();
    let mut writer = cache.begin(&stamp, SystemTime::now()).unwrap();
    let report = scan_observed(root.path(), &AtomicBool::new(false), &mut writer).unwrap();
    let id = cache.publish(writer, &report, SystemTime::now()).unwrap();
    fs::write(cfg.directory.join(&id), vec![0; 65536]).unwrap();
    fs::write(cfg.directory.join("snapshot-unrelated.db"), b"not ours").unwrap();
    assert_eq!(cache.info().unwrap().committed_bytes, 65536);
    cache.clear().unwrap();
    assert!(!cfg.directory.join(id).exists());
    assert!(cfg.directory.join("snapshot-unrelated.db").exists());
}

#[test]
fn out_of_range_allocation_preserves_previous_generation() {
    use dutop::scan::observer::{ScanEvent, ScanObserver};

    struct Oversized<'a>(&'a mut dutop::cache::GenerationWriter);
    impl ScanObserver for Oversized<'_> {
        fn observe(&mut self, event: &ScanEvent) {
            let mut event = event.clone();
            if let ScanEvent::Entry(entry) = &mut event
                && entry.parent.is_some()
            {
                entry.allocated = i64::MAX as u64 + 1;
            }
            self.0.observe(&event);
        }
    }

    let root = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    support::file(root.path(), "file", 8192);
    let stamp = RootStamp::read(root.path()).unwrap();
    let cancel = AtomicBool::new(false);
    let mut cache = Cache::open(config(state.path())).unwrap();
    let mut writer = cache.begin(&stamp, SystemTime::now()).unwrap();
    let report = scan_observed(root.path(), &cancel, &mut writer).unwrap();
    let original = cache.publish(writer, &report, SystemTime::now()).unwrap();

    let mut writer = cache.begin(&stamp, SystemTime::now()).unwrap();
    scan_observed(root.path(), &cancel, &mut Oversized(&mut writer)).unwrap();
    assert!(matches!(
        cache.publish(writer, &report, SystemTime::now()),
        Err(dutop::cache::CacheError::Invalid(_))
    ));
    assert_eq!(cache.info().unwrap().snapshots, 1);
    let saved = cache.lookup(&stamp, &cancel).unwrap();
    assert_eq!(saved.generation, original);
    assert_eq!(saved.report.total, report.total);
}
