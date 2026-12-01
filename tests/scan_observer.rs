mod support;
use dutop::scan::{
    observer::{ScanEvent, ScanObserver},
    scan, scan_observed,
};
use std::{
    collections::HashSet,
    fs,
    os::unix::fs::PermissionsExt,
    sync::atomic::{AtomicBool, Ordering},
};

#[derive(Default)]
struct Recorder(Vec<ScanEvent>);
impl ScanObserver for Recorder {
    fn observe(&mut self, event: &ScanEvent) {
        self.0.push(event.clone());
    }
}

#[test]
fn observer_preserves_report_and_emits_every_descendant() {
    let root = tempfile::tempdir().unwrap();
    support::file(root.path(), "a/deep/data", 16384);
    support::file(root.path(), ".hidden", 4096);
    fs::hard_link(root.path().join("a/deep/data"), root.path().join("linked")).unwrap();
    let cancelled = AtomicBool::new(false);
    let expected = scan(root.path(), &cancelled).unwrap();
    let mut recorder = Recorder::default();
    let actual = scan_observed(root.path(), &cancelled, &mut recorder).unwrap();
    assert_eq!(format!("{actual:?}"), format!("{expected:?}"));
    let mut seen = HashSet::new();
    let mut names = Vec::new();
    for event in &recorder.0 {
        if let ScanEvent::Entry(entry) = event {
            if let Some(parent) = entry.parent {
                assert!(seen.contains(&parent));
            }
            assert!(seen.insert(entry.id));
            names.push(entry.name.to_string_lossy().into_owned());
            if entry.name == "linked" {
                assert!(entry.allocated > 0);
            }
        }
    }
    assert_eq!(names, ["", ".hidden", "a", "deep", "data", "linked"]);
    assert_eq!(
        recorder
            .0
            .iter()
            .filter(|e| matches!(
                e,
                ScanEvent::DirectoryFinished {
                    complete: true,
                    traversed: true,
                    ..
                }
            ))
            .count(),
        3
    );
}

#[test]
#[cfg(target_os = "linux")]
fn observer_preserves_non_utf8_names() {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};
    let root = tempfile::tempdir().unwrap();
    let name = OsString::from_vec(b"bad\xff\x1bname".to_vec());
    fs::write(root.path().join(&name), b"hello").unwrap();
    let mut recorder = Recorder::default();
    scan_observed(root.path(), &AtomicBool::new(false), &mut recorder).unwrap();
    assert!(
        recorder
            .0
            .iter()
            .any(|e| matches!(e, ScanEvent::Entry(entry) if entry.name == name))
    );
}

#[test]
fn observer_marks_unreadable_directories() {
    let root = tempfile::tempdir().unwrap();
    support::file(root.path(), "locked/file", 4096);
    let locked = root.path().join("locked");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o0)).unwrap();
    if fs::read_dir(&locked).is_ok() {
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o700)).unwrap();
        return;
    }
    let mut recorder = Recorder::default();
    let report = scan_observed(root.path(), &AtomicBool::new(false), &mut recorder).unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o700)).unwrap();
    assert!(report.partial);
    assert!(
        recorder
            .0
            .iter()
            .any(|e| matches!(e, ScanEvent::ReadError { .. }))
    );
    assert!(recorder.0.iter().any(|e| matches!(
        e,
        ScanEvent::DirectoryFinished {
            complete: false,
            ..
        }
    )));
}

#[test]
fn observer_cancellation_stops_events() {
    struct CancelOnEntry<'a>(&'a AtomicBool, usize);
    impl ScanObserver for CancelOnEntry<'_> {
        fn observe(&mut self, event: &ScanEvent) {
            if matches!(event, ScanEvent::Entry(_)) {
                self.1 += 1;
                self.0.store(true, Ordering::Relaxed);
            }
        }
    }
    let root = tempfile::tempdir().unwrap();
    support::file(root.path(), "a/deep/file", 8192);
    let cancelled = AtomicBool::new(false);
    let mut observer = CancelOnEntry(&cancelled, 0);
    let error = scan_observed(root.path(), &cancelled, &mut observer).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::Interrupted);
    assert_eq!(observer.1, 1);
}
