#![cfg(target_os = "macos")]
use dutop_macos_events::Client;
use std::{
    fs,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
fn start(root: &std::path::Path, previous: Option<&dutop_macos_events::Cursor>) -> Client {
    Client::start(
        std::path::Path::new(env!("CARGO_BIN_EXE_dutop")),
        root,
        previous,
    )
    .unwrap()
}
#[test]
fn native_history_replays_changes_after_observer_was_stopped() {
    let temp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(temp.path()).unwrap();
    fs::write(root.join("existing"), b"before").unwrap();
    let cancel = AtomicBool::new(false);
    let mut first = start(&root, None);
    let baseline = first.checkpoint(&cancel, Duration::from_secs(3)).unwrap();
    assert!(!baseline.lost);
    let identity = &baseline.cursor.volume_identity;
    assert_eq!(
        identity.len(),
        36,
        "cursor UUID format must stay compatible"
    );
    for (index, byte) in identity.iter().enumerate() {
        if [8, 13, 18, 23].contains(&index) {
            assert_eq!(*byte, b'-');
        } else {
            assert!(byte.is_ascii_digit() || (b'A'..=b'F').contains(byte));
        }
    }
    first.stop();
    first.stop();
    fs::write(root.join("added"), b"after stop").unwrap();
    fs::remove_file(root.join("existing")).unwrap();
    let mut resumed = start(&root, Some(&baseline.cursor));
    let changed = resumed.checkpoint(&cancel, Duration::from_secs(3)).unwrap();
    assert!(!changed.lost);
    // FSEvents may coalesce file activity into its containing directory.
    // The reconciler compares that directory's metadata and rescans its scope.
    for name in ["added", "existing"] {
        assert!(
            changed
                .events
                .iter()
                .any(|e| e.relative == std::path::Path::new(name)
                    || e.relative.as_os_str().is_empty()),
            "{changed:?}"
        );
    }
    resumed.stop();
}
#[test]
fn native_checkpoint_cancellation_and_volume_replacement_are_rejected() {
    let temp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(temp.path()).unwrap();
    let mut stream = start(&root, None);
    let mut cursor = stream
        .checkpoint(&AtomicBool::new(false), Duration::from_secs(3))
        .unwrap()
        .cursor;
    let now = Instant::now();
    assert_eq!(
        stream
            .checkpoint(&AtomicBool::new(true), Duration::from_secs(3))
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::Interrupted
    );
    assert!(now.elapsed() < Duration::from_secs(1));
    stream.stop();
    cursor.volume_identity = b"replaced volume".to_vec();
    assert!(
        Client::start(
            std::path::Path::new(env!("CARGO_BIN_EXE_dutop")),
            &root,
            Some(&cursor)
        )
        .is_err()
    );
}
#[test]
fn stalled_worker_is_killed_on_timeout_and_cancellation() {
    use std::os::unix::fs::PermissionsExt;
    let t = tempfile::tempdir().unwrap();
    let script = t.path().join("fake");
    fs::write(
        &script,
        b"#!/bin/sh\nprintf '\\000\\000\\000\\000'\nexec sleep 30\n",
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
    for cancelled in [false, true] {
        let mut c = Client::start(&script, t.path(), None).unwrap();
        let cancel = AtomicBool::new(false);
        if cancelled {
            cancel.store(true, Ordering::Relaxed);
        }
        let now = Instant::now();
        let e = c
            .checkpoint(&cancel, Duration::from_millis(50))
            .unwrap_err();
        assert_eq!(
            e.kind(),
            if cancelled {
                std::io::ErrorKind::Interrupted
            } else {
                std::io::ErrorKind::TimedOut
            }
        );
        assert!(now.elapsed() < Duration::from_secs(1));
        assert!(c.is_stopped());
    }
}
#[test]
fn native_cli_history_validates_unchanged_and_incremental_descendant_queries() {
    use dutop::{
        cache::{Cache, CacheConfig, RootStamp},
        changes::NativeSource,
        refresh::{CacheMode, NoUi, RunRequest, ScanKind, run_with_source},
        scan,
    };
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("data");
    fs::create_dir_all(root.join("a/nested")).unwrap();
    fs::create_dir_all(root.join("unrelated")).unwrap();
    for i in 0..30 {
        fs::write(root.join("unrelated").join(format!("{i}")), vec![1; 4096]).unwrap();
    }
    fs::write(root.join("a/nested/file"), vec![2; 8192]).unwrap();
    let cfg = CacheConfig {
        directory: temp.path().join("cache"),
        max_bytes: 8 * 1024 * 1024,
        max_staging_bytes: 8 * 1024 * 1024,
        lock_wait: Duration::from_millis(20),
    };
    let cancel = AtomicBool::new(false);
    let run = |path: &std::path::Path| {
        let mut source = NativeSource::with_executable(env!("CARGO_BIN_EXE_dutop").into());
        run_with_source(
            &RunRequest {
                depth: 1,
                directory: path.into(),
                mode: CacheMode::Auto,
            },
            Some(&cfg),
            &cancel,
            &mut NoUi,
            &mut source,
            std::time::SystemTime::now(),
        )
        .unwrap()
    };
    let first = run(&root);
    assert_eq!(first.stats.kind, ScanKind::Full);
    let cache = Cache::open(cfg.clone()).unwrap();
    let r = RootStamp::read(&root).unwrap();
    let saved = cache.lookup(&r, &cancel).unwrap();
    assert!(
        !cache.history(&saved.generation).unwrap().cursors.is_empty(),
        "{:?}",
        first.stats
    );
    let unchanged = run(&root);
    assert_eq!(
        unchanged.stats.kind,
        ScanKind::Unchanged,
        "{:?}",
        unchanged.stats
    );
    assert_eq!(unchanged.stats.visited_entries, 0);
    let child = run(&root.join("a"));
    assert_eq!(child.stats.kind, ScanKind::Unchanged);
    assert_eq!(
        child.report.total,
        scan::scan(&root.join("a"), &cancel).unwrap().total
    );
    fs::write(root.join("a/nested/file"), vec![4; 40000]).unwrap();
    let changed = run(&root);
    assert_eq!(
        changed.report.total,
        scan::scan(&root, &cancel).unwrap().total
    );
    assert_eq!(
        changed.stats.kind,
        ScanKind::Incremental,
        "{:?}",
        changed.stats
    );
    assert!(changed.stats.visited_entries < 10, "{:?}", changed.stats);
    fs::remove_file(root.join("a/nested/file")).unwrap();
    let child = run(&root.join("a"));
    assert_eq!(
        child.report.total,
        scan::scan(&root.join("a"), &cancel).unwrap().total
    );
}
