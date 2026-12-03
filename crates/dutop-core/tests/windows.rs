#![cfg(windows)]
use dutop_core::{report::EntryKind, scan::scan};
use std::{fs, process::Command, sync::atomic::AtomicBool};

#[test]
fn refs_identity_preserves_high_bits_for_deduplication() {
    use dutop_core::scan::observer::FileIdentity;
    let first = FileIdentity {
        device: 1,
        inode: (1_u128 << 100) | 42,
    };
    let second = FileIdentity {
        device: 1,
        inode: (2_u128 << 100) | 42,
    };
    let ids = std::collections::HashSet::from([first, second]);
    assert_eq!(
        ids.len(),
        2,
        "different ReFS files must not be deduplicated"
    );
}

#[test]
fn native_allocations_hidden_unicode_and_hardlinks() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("ação.txt"), [7; 16384]).unwrap();
    fs::hard_link(temp.path().join("ação.txt"), temp.path().join("duplicate")).unwrap();
    fs::write(temp.path().join(".hidden"), [8; 8192]).unwrap();
    let report = scan(temp.path(), &AtomicBool::new(false)).unwrap();
    assert!(!report.partial);
    assert_eq!(report.files.len(), 3);
    let root = dutop_windows_fs::info(&dutop_windows_fs::open(temp.path()).unwrap()).unwrap();
    let first =
        dutop_windows_fs::info(&dutop_windows_fs::open(&temp.path().join("ação.txt")).unwrap())
            .unwrap();
    let hidden =
        dutop_windows_fs::info(&dutop_windows_fs::open(&temp.path().join(".hidden")).unwrap())
            .unwrap();
    assert_eq!(
        report.total,
        root.allocated + first.allocated + hidden.allocated
    );
}

#[test]
fn junction_is_not_followed_or_counted_as_a_folder() {
    let temp = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("outside"), [1; 65536]).unwrap();
    let junction = temp.path().join("junction");
    assert!(
        Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&junction)
            .arg(outside.path())
            .status()
            .unwrap()
            .success()
    );
    let report = scan(temp.path(), &AtomicBool::new(false)).unwrap();
    assert!(!report.partial);
    assert!(report.directories.is_empty());
    assert_eq!(report.files[0].kind, EntryKind::Link);
    // Remove only the junction, never its target.
    fs::remove_dir(junction).unwrap();
    assert!(outside.path().join("outside").exists());
}

#[test]
fn sparse_file_counts_physical_allocation() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("sparse.bin");
    let file = fs::File::create(&path).unwrap();
    assert!(
        Command::new("fsutil")
            .args(["sparse", "setflag"])
            .arg(&path)
            .status()
            .unwrap()
            .success()
    );
    file.set_len(512 * 1024 * 1024).unwrap();
    drop(file);
    let report = scan(temp.path(), &AtomicBool::new(false)).unwrap();
    assert_eq!(report.files.len(), 1);
    assert!(!report.partial);
    assert!(report.files[0].size < 1024 * 1024);
}
