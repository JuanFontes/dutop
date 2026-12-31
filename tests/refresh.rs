mod support;
use dutop::{
    cache::CacheConfig,
    refresh::{self, CacheMode, RunRequest, UiSink},
    report::progress::{ProgressView, RowState},
};
use std::{fs, path::Path, sync::atomic::AtomicBool, time::Duration};
#[derive(Default)]
struct Ui(Vec<ProgressView>);
impl UiSink for Ui {
    fn update(&mut self, v: &ProgressView) {
        self.0.push(v.clone());
    }
    fn wants_update(&mut self) -> bool {
        true
    }
}
fn config(p: &Path) -> CacheConfig {
    CacheConfig {
        directory: p.join("cache"),
        max_bytes: 256 * 1024 * 1024,
        max_staging_bytes: 256 * 1024 * 1024,
        lock_wait: Duration::from_millis(20),
    }
}
fn run(
    path: &Path,
    cfg: Option<&CacheConfig>,
    mode: CacheMode,
    ui: &mut Ui,
) -> std::io::Result<refresh::RunOutcome> {
    refresh::run(
        &RunRequest {
            depth: 1,
            directory: path.to_owned(),
            mode,
        },
        cfg,
        &AtomicBool::new(false),
        ui,
    )
}
#[test]
fn live_refresh_replaces_saved_descendants_as_one_branch() {
    let root = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    let cfg = config(state.path());
    let request = RunRequest {
        directory: root.path().into(),
        mode: CacheMode::Auto,
        depth: 3,
    };
    let cancel = AtomicBool::new(false);
    support::file(root.path(), "app/old/data", 524288);
    refresh::run(&request, Some(&cfg), &cancel, &mut Ui::default()).unwrap();
    fs::rename(root.path().join("app/old"), root.path().join("app/new")).unwrap();
    let mut ui = Ui::default();
    refresh::run(&request, Some(&cfg), &cancel, &mut ui).unwrap();
    assert_eq!(ui.0[0].directories[0].entry.name, "app/old");
    assert!(ui.0.iter().all(|v| v.directories.len() <= 1));
    let measured = &ui.0.last().unwrap().directories[0];
    assert_eq!(measured.entry.name, "app/new");
    assert_eq!(measured.state, RowState::Measured);
}

#[test]
fn auto_previews_then_replaces_changed_snapshot() {
    let root = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    let cfg = config(state.path());
    support::file(root.path(), "old", 8192);
    support::file(root.path(), "folder/file", 32768);
    run(root.path(), Some(&cfg), CacheMode::Auto, &mut Ui::default()).unwrap();
    fs::remove_file(root.path().join("old")).unwrap();
    fs::rename(root.path().join("folder"), root.path().join("moved")).unwrap();
    fs::File::create(root.path().join("moved/file"))
        .unwrap()
        .set_len(0)
        .unwrap();
    support::file(root.path(), "new", 65536);
    let mut ui = Ui::default();
    let out = run(root.path(), Some(&cfg), CacheMode::Auto, &mut ui).unwrap();
    assert!(
        ui.0[0]
            .files
            .iter()
            .any(|r| r.entry.name == "old" && r.state == RowState::Cached)
    );
    assert_eq!(out.report.files[0].name, "new");
    assert_eq!(out.report.directories[0].name, "moved");
    assert!(
        ui.0.last()
            .unwrap()
            .files
            .iter()
            .all(|r| r.entry.name != "old")
    );
    let cached = run(
        root.path(),
        Some(&cfg),
        CacheMode::CachedOnly,
        &mut Ui::default(),
    )
    .unwrap();
    assert_eq!(cached.report.total, out.report.total);
    assert!(cached.cached_at.is_some());
}
#[test]
fn cached_only_stays_old_and_a_miss_fails() {
    let root = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    let cfg = config(state.path());
    assert!(
        run(
            root.path(),
            Some(&cfg),
            CacheMode::CachedOnly,
            &mut Ui::default()
        )
        .is_err()
    );
    let first = run(root.path(), Some(&cfg), CacheMode::Auto, &mut Ui::default()).unwrap();
    support::file(root.path(), "new", 32768);
    let cached = run(
        root.path(),
        Some(&cfg),
        CacheMode::CachedOnly,
        &mut Ui::default(),
    )
    .unwrap();
    assert_eq!(cached.report.total, first.report.total);
    assert!(cached.report.files.is_empty());
}
#[test]
fn no_cache_never_creates_storage_and_missing_config_does_not_block_scan() {
    let root = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    let cfg = config(state.path());
    run(
        root.path(),
        Some(&cfg),
        CacheMode::Disabled,
        &mut Ui::default(),
    )
    .unwrap();
    assert!(!cfg.directory.exists());
    assert!(run(root.path(), None, CacheMode::Disabled, &mut Ui::default()).is_ok());
    assert!(
        run(root.path(), None, CacheMode::Auto, &mut Ui::default())
            .unwrap()
            .cache_warning
            .is_some()
    );
}
#[test]
fn refresh_skips_cached_preview_and_cache_failure_preserves_success() {
    let root = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    let cfg = config(state.path());
    run(root.path(), Some(&cfg), CacheMode::Auto, &mut Ui::default()).unwrap();
    let mut ui = Ui::default();
    run(root.path(), Some(&cfg), CacheMode::Refresh, &mut ui).unwrap();
    assert!(ui.0.iter().all(|v| v.cached_at.is_none()));
    let mut bad = cfg.clone();
    bad.directory = state.path().join("not-a-directory");
    fs::write(&bad.directory, b"file").unwrap();
    let out = run(root.path(), Some(&bad), CacheMode::Auto, &mut Ui::default()).unwrap();
    assert!(!out.report.partial);
    assert!(out.cache_warning.is_some());
}

#[test]
fn cache_inside_scanned_tree_is_counted_and_refresh_terminates() {
    use dutop::scan::scan;
    let root = tempfile::tempdir().unwrap();
    support::file(root.path(), "data", 8192);
    let cfg = config(root.path());
    for _ in 0..2 {
        let outcome = run(root.path(), Some(&cfg), CacheMode::Auto, &mut Ui::default()).unwrap();
        assert!(!outcome.report.partial);
        let own_cache = outcome
            .report
            .directories
            .iter()
            .find(|r| r.name == "cache")
            .unwrap();
        assert!(own_cache.size > 0);
    }
    let fresh = scan(root.path(), &AtomicBool::new(false)).unwrap();
    let direct = scan(&cfg.directory, &AtomicBool::new(false)).unwrap();
    assert_eq!(
        fresh
            .directories
            .iter()
            .find(|r| r.name == "cache")
            .unwrap()
            .size,
        direct.total
    );
}

#[test]
fn root_or_ancestor_replaced_after_preview_never_redirects_scan() {
    use std::os::unix::fs::symlink;
    struct Replace {
        from: std::path::PathBuf,
        to: std::path::PathBuf,
        outside: std::path::PathBuf,
        done: bool,
    }
    impl UiSink for Replace {
        fn update(&mut self, _: &ProgressView) {
            if !self.done {
                fs::rename(&self.from, &self.to).unwrap();
                symlink(&self.outside, &self.from).unwrap();
                self.done = true;
            }
        }
        fn wants_update(&mut self) -> bool {
            false
        }
    }
    for ancestor in [false, true] {
        let base = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let parent = base.path().join("parent");
        let root = parent.join("root");
        fs::create_dir_all(&root).unwrap();
        support::file(&root, "original", 4096);
        support::file(
            outside.path(),
            if ancestor { "root/foreign" } else { "foreign" },
            8192,
        );
        let mut ui = Replace {
            from: if ancestor { parent } else { root.clone() },
            to: base.path().join("moved"),
            outside: outside.path().to_owned(),
            done: false,
        };
        let result = refresh::run(
            &RunRequest {
                depth: 1,
                directory: root,
                mode: CacheMode::Disabled,
            },
            None,
            &AtomicBool::new(false),
            &mut ui,
        );
        assert!(
            result.is_err(),
            "a replacement must not be scanned: {ancestor}"
        );
    }
}
