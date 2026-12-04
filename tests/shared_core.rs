//! The CLI must consume the same scanner/types as the desktop, without a GUI dependency.
use std::sync::atomic::AtomicBool;

#[test]
fn cli_and_core_share_reports_and_root_identity() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("example"), vec![1; 8192]).unwrap();
    let report: dutop::report::Report =
        dutop_core::scan::scan(dir.path(), &AtomicBool::new(false)).unwrap();
    assert_eq!(report.files[0].name, "example");
    let root: dutop::cache::RootStamp = dutop_core::scan::RootStamp::read(dir.path()).unwrap();
    assert_eq!(root.path, report.path);
}
