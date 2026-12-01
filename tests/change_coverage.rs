use dutop::{
    cache::RootStamp,
    changes::{Coverage, RawChange, RescanReason, VolumeCursor, normalize},
};
use std::path::PathBuf;
fn root() -> (tempfile::TempDir, RootStamp) {
    let t = tempfile::tempdir().unwrap();
    let r = RootStamp::read(t.path()).unwrap();
    (t, r)
}
#[test]
fn history_gap_requires_full_scan() {
    let (_t, r) = root();
    assert_eq!(
        normalize(&r, vec![], vec![], true, false, false).coverage,
        Coverage::FullScanRequired(RescanReason::HistoryLost)
    );
}
#[test]
fn coalesced_change_marks_recursive_scope() {
    let (_t, r) = root();
    let b = normalize(
        &r,
        vec![RawChange {
            path: "a/b".into(),
            flags: 1,
        }],
        vec![],
        false,
        false,
        false,
    );
    assert_eq!(b.recursive_paths, [PathBuf::from("a/b")]);
}
#[test]
fn mount_replacement_invalidates_coverage() {
    let (_t, r) = root();
    assert_eq!(
        normalize(&r, vec![], vec![], false, false, true).coverage,
        Coverage::FullScanRequired(RescanReason::MountChanged)
    );
}
#[test]
fn uncertain_hardlinks_are_reported() {
    let (_t, r) = root();
    assert!(normalize(&r, vec![], vec![], false, true, false).outside_hardlink);
}
#[test]
fn malformed_paths_and_unknown_flags_require_scan() {
    let (_t, r) = root();
    for (path, flags) in [("../outside", 0), ("/absolute", 0), ("ok", 0x80000000)] {
        assert_eq!(
            normalize(
                &r,
                vec![RawChange {
                    path: path.into(),
                    flags
                }],
                vec![],
                false,
                false,
                false
            )
            .coverage,
            Coverage::FullScanRequired(RescanReason::HistoryLost)
        );
    }
}
#[test]
fn cursor_is_platform_neutral() {
    let c = VolumeCursor {
        volume_identity: vec![1, 2, 3],
        event_id: u64::MAX - 1,
    };
    assert_eq!(c.clone(), c);
}
#[cfg(not(target_os = "macos"))]
#[test]
fn linux_reports_unsupported_without_starting_a_service() {
    use dutop::changes::{ChangeSource, NativeSource};
    let (_t, r) = root();
    let mut s = NativeSource::default();
    assert_eq!(
        s.start(&r, &[]).unwrap_err().kind(),
        std::io::ErrorKind::Unsupported
    );
    s.stop();
    s.stop();
}
