use dutop_core::{report::EntryKind, tree::Snapshot};
use std::{fs, sync::atomic::AtomicBool};

#[test]
fn nested_selection_uses_the_snapshot_after_files_are_removed() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("target/release")).unwrap();
    fs::create_dir(dir.path().join("assets")).unwrap();
    fs::write(dir.path().join("target/release/app"), vec![3; 65536]).unwrap();
    fs::write(dir.path().join("target/trace.log"), vec![3; 8192]).unwrap();
    fs::write(dir.path().join("assets/icon"), b"icon").unwrap();
    let tree = Snapshot::scan(dir.path(), &AtomicBool::new(false)).unwrap();
    let dirs = tree.children(0, EntryKind::Folder, 10);
    assert_eq!(tree.nodes[dirs[0]].name, "target");
    let target = dirs[0];
    fs::remove_dir_all(dir.path().join("target")).unwrap();
    assert_eq!(
        tree.nodes[tree.children(target, EntryKind::Folder, 10)[0]].name,
        "release"
    );
    assert_eq!(
        tree.nodes[tree.children(target, EntryKind::File, 10)[0]].name,
        "trace.log"
    );
    assert!(tree.path(target).ends_with("target"));
    assert!(tree.nodes[target].allocated > tree.nodes[dirs[1]].allocated);
    assert!(!tree.partial);
}

#[test]
fn top_limits_display_not_totals_and_empty_folders_are_selectable() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("empty")).unwrap();
    for i in 0..105 {
        fs::write(dir.path().join(format!("file-{i:03}")), [5; 4096]).unwrap();
    }
    let tree = Snapshot::scan(dir.path(), &AtomicBool::new(false)).unwrap();
    let total = tree.nodes[0].allocated;
    assert_eq!(tree.children(0, EntryKind::File, 4).len(), 4);
    assert_eq!(tree.children(0, EntryKind::File, 999).len(), 99);
    assert_eq!(tree.children(0, EntryKind::File, 0).len(), 1);
    assert_eq!(tree.counts(0), (1, 105));
    assert_eq!(tree.nodes[0].allocated, total);
    let empty = tree.children(0, EntryKind::Folder, 10)[0];
    assert_eq!(tree.counts(empty), (0, 0));
    assert!(tree.nodes[empty].complete);
}

#[test]
fn cancellation_does_not_return_a_complete_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        Snapshot::scan(dir.path(), &AtomicBool::new(true))
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::Interrupted
    );
}
