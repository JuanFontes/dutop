use dutop_desktop::controller::Controller;
use std::{
    fs,
    time::{Duration, Instant},
};

fn finish(controller: &mut Controller) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while controller.busy() {
        controller.poll();
        assert!(Instant::now() < deadline, "scan worker did not finish");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn rescan_replaces_old_entries_and_selection() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("old")).unwrap();
    let mut controller = Controller::default();
    controller.start(dir.path().to_path_buf()).unwrap();
    finish(&mut controller);
    assert!(controller.error.is_none());
    controller.selected = 1;
    fs::remove_dir(dir.path().join("old")).unwrap();
    fs::write(dir.path().join("new"), b"new").unwrap();
    controller.start(dir.path().to_path_buf()).unwrap();
    finish(&mut controller);
    assert_eq!(controller.selected, 0);
    assert_eq!(controller.snapshot.as_ref().unwrap().nodes[1].name, "new");
}

#[test]
fn failed_scan_preserves_previous_observation_and_reports_error() {
    let dir = tempfile::tempdir().unwrap();
    let mut controller = Controller::default();
    controller.start(dir.path().to_path_buf()).unwrap();
    finish(&mut controller);
    let previous = controller.snapshot.as_ref().unwrap().root.clone();
    controller.start(dir.path().join("missing")).unwrap();
    finish(&mut controller);
    assert!(controller.error.is_some());
    assert_eq!(controller.snapshot.as_ref().unwrap().root, previous);
}
