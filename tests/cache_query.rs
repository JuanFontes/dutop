mod support;
use dutop::{
    cache::{Cache, CacheConfig, RootStamp},
    scan::{scan, scan_observed},
};
use std::{
    fs,
    path::Path,
    sync::atomic::AtomicBool,
    time::{Duration, SystemTime},
};

fn cache_at(path: &Path) -> Cache {
    Cache::open(CacheConfig {
        directory: path.join("cache"),
        max_bytes: 256 * 1024 * 1024,
        max_staging_bytes: 256 * 1024 * 1024,
        lock_wait: Duration::from_millis(20),
    })
    .unwrap()
}
fn save(cache: &mut Cache, path: &Path) {
    let mut writer = cache
        .begin(&RootStamp::read(path).unwrap(), SystemTime::now())
        .unwrap();
    let report = scan_observed(path, &AtomicBool::new(false), &mut writer).unwrap();
    cache.publish(writer, &report, SystemTime::now()).unwrap();
}

#[test]
fn descendant_report_matches_independent_scan_with_cross_sibling_hardlinks() {
    let data = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    support::file(data.path(), "a/file", 65536);
    support::file(data.path(), "b/.hidden", 4096);
    fs::hard_link(data.path().join("a/file"), data.path().join("b/shared")).unwrap();
    fs::hard_link(data.path().join("a/file"), data.path().join("linked")).unwrap();
    std::os::unix::fs::symlink("../a", data.path().join("b/link")).unwrap();
    let mut cache = cache_at(state.path());
    save(&mut cache, data.path());
    for path in [
        data.path().to_owned(),
        data.path().join("b"),
        data.path().join("a"),
    ] {
        let actual = cache
            .lookup(&RootStamp::read(&path).unwrap(), &AtomicBool::new(false))
            .unwrap();
        let fresh = scan(&path, &AtomicBool::new(false)).unwrap();
        assert_eq!(format!("{:?}", actual.report), format!("{fresh:?}"));
    }
}

#[test]
fn lookup_keeps_all_rows_and_does_not_traverse_changed_descendants() {
    let data = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    for i in 0..25 {
        support::file(data.path(), &format!("sub/file-{i}"), (i + 1) * 8192);
    }
    let mut cache = cache_at(state.path());
    save(&mut cache, data.path());
    let stamp = RootStamp::read(&data.path().join("sub")).unwrap();
    let old = cache.lookup(&stamp, &AtomicBool::new(false)).unwrap();
    fs::remove_file(stamp.path.join("file-24")).unwrap();
    let cached = cache.lookup(&stamp, &AtomicBool::new(false)).unwrap();
    assert_eq!(cached.report.files.len(), 25);
    assert_eq!(cached.report.files[0].name, "file-24");
    assert_eq!(cached.report.total, old.report.total);
    assert!(cached.report.total > scan(&stamp.path, &AtomicBool::new(false)).unwrap().total);
}

#[test]
fn cached_lookup_needs_root_identity_but_not_directory_listing_permission() {
    use std::os::unix::fs::PermissionsExt;

    let data = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    support::file(data.path(), "saved-file", 8192);
    let mut cache = cache_at(state.path());
    save(&mut cache, data.path());
    let original = fs::metadata(data.path()).unwrap().permissions();
    fs::set_permissions(data.path(), fs::Permissions::from_mode(0o111)).unwrap();

    let listing_denied = fs::read_dir(data.path()).is_err();
    let result =
        RootStamp::read(data.path()).map(|stamp| cache.lookup(&stamp, &AtomicBool::new(false)));
    fs::set_permissions(data.path(), original).unwrap();

    if !listing_denied {
        eprintln!("permission restriction unavailable; run as an unprivileged user");
        return;
    }
    let cached = result
        .expect("cached lookup should only inspect root metadata")
        .expect("the saved observation remains readable");
    assert_eq!(cached.report.files.len(), 1);
    assert_eq!(cached.report.files[0].name, "saved-file");
}

#[test]
fn replaced_root_is_a_miss_and_newest_complete_generation_wins() {
    let data = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    support::file(data.path(), "sub/file", 8192);
    let mut cache = cache_at(state.path());
    save(&mut cache, &data.path().join("sub"));
    fs::rename(data.path().join("sub"), data.path().join("moved")).unwrap();
    fs::create_dir(data.path().join("sub")).unwrap();
    let stamp = RootStamp::read(&data.path().join("sub")).unwrap();
    assert!(cache.lookup(&stamp, &AtomicBool::new(false)).is_err());
    save(&mut cache, &stamp.path);
    support::file(&stamp.path, "new", 16384);
    save(&mut cache, &stamp.path);
    assert_eq!(
        cache
            .lookup(&stamp, &AtomicBool::new(false))
            .unwrap()
            .report
            .files[0]
            .name,
        "new"
    );
}

#[test]
fn query_honors_cancellation_and_reports_corrupt_snapshots() {
    let data = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    let mut cache = cache_at(state.path());
    save(&mut cache, data.path());
    assert!(
        cache
            .lookup(
                &RootStamp::read(data.path()).unwrap(),
                &AtomicBool::new(true)
            )
            .is_err()
    );
    for entry in fs::read_dir(state.path().join("cache")).unwrap() {
        let p = entry.unwrap().path();
        if p.extension().is_some_and(|e| e == "db") {
            fs::write(p, b"corrupted").unwrap();
        }
    }
    assert!(
        cache
            .lookup(
                &RootStamp::read(data.path()).unwrap(),
                &AtomicBool::new(false)
            )
            .is_err()
    );
}

#[test]
fn cached_lookup_rejects_negative_sqlite_metadata() {
    for column in ["allocated", "total", "last_id", "scan_order"] {
        let data = tempfile::tempdir().unwrap();
        let state = tempfile::tempdir().unwrap();
        support::file(data.path(), "file", 8192);
        let mut cache = cache_at(state.path());
        save(&mut cache, data.path());
        let stamp = RootStamp::read(data.path()).unwrap();
        let saved = cache.lookup(&stamp, &AtomicBool::new(false)).unwrap();
        let database = state.path().join("cache").join(saved.generation);
        let connection = rusqlite::Connection::open(database).unwrap();
        connection
            .execute(&format!("UPDATE entries SET {column}=-1 WHERE id=0"), [])
            .unwrap();
        drop(connection);

        let result = cache.lookup(&stamp, &AtomicBool::new(false));
        assert!(
            matches!(
                result,
                Err(dutop::cache::CacheError::Sql(
                    rusqlite::Error::IntegralValueOutOfRange(_, -1)
                ))
            ),
            "negative {column} must not become an unsigned value: {result:?}"
        );
    }
}
