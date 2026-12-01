use std::{fs, process::Command};

#[cfg(target_os = "linux")]
#[test]
fn absolute_xdg_cache_does_not_require_home() {
    let root = tempfile::tempdir().unwrap();
    let cache = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_dutop"))
        .env_remove("HOME")
        .env("XDG_CACHE_HOME", cache.path())
        .arg(root.path())
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(
        output.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(cache.path().join("dutop").is_dir());
}
fn command(home: &std::path::Path) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_dutop"));
    c.env("HOME", home)
        .env("XDG_CACHE_HOME", home.join("xdg"))
        .env("NO_COLOR", "1");
    c
}
#[test]
fn cached_report_is_labeled_and_pipe_has_no_cursor_controls() {
    let root = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    fs::create_dir(root.path().join("sub")).unwrap();
    fs::write(root.path().join("sub/file"), vec![1; 8192]).unwrap();
    assert!(
        command(home.path())
            .arg(root.path())
            .output()
            .unwrap()
            .status
            .success()
    );
    let result = command(home.path())
        .arg("--cached")
        .arg(root.path().join("sub"))
        .output()
        .unwrap();
    assert!(result.status.success());
    assert!(!result.stdout.contains(&0x1b));
    let text = String::from_utf8(result.stdout).unwrap();
    assert!(text.contains("CACHED"));
    assert!(text.contains("not revalidated"));
}
#[test]
fn cache_options_conflict_without_stealing_directory_names() {
    let root = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    fs::create_dir(root.path().join("cache")).unwrap();
    let out = command(home.path())
        .current_dir(root.path())
        .args(["--no-cache", "cache"])
        .output()
        .unwrap();
    assert!(out.status.success());
    for args in [
        vec!["--cached", "--refresh"],
        vec!["--cached", "--no-cache"],
        vec!["--cache-clear", "--top", "4"],
        vec!["--cache-info", "."],
        vec!["--cache-info", "--cache-clear"],
    ] {
        assert_eq!(
            command(home.path())
                .args(args)
                .output()
                .unwrap()
                .status
                .code(),
            Some(2)
        );
    }
    assert_eq!(
        command(home.path())
            .arg("--cached")
            .arg(root.path())
            .output()
            .unwrap()
            .status
            .code(),
        Some(1)
    );
}
#[test]
fn cache_info_and_clear_operate_only_on_managed_cache() {
    let root = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    assert!(
        command(home.path())
            .arg(root.path())
            .output()
            .unwrap()
            .status
            .success()
    );
    let info = command(home.path()).arg("--cache-info").output().unwrap();
    assert!(info.status.success());
    assert!(String::from_utf8_lossy(&info.stdout).contains("1 snapshot"));
    assert!(
        command(home.path())
            .arg("--cache-clear")
            .output()
            .unwrap()
            .status
            .success()
    );
    assert_eq!(
        command(home.path())
            .arg("--cached")
            .arg(root.path())
            .output()
            .unwrap()
            .status
            .code(),
        Some(1)
    );
}
