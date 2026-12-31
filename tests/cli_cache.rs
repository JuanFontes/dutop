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
fn nested_ranking_is_disjoint_and_depth_is_a_view_of_the_same_scan() {
    let root = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    for (name, kib) in [
        ("crates/desktop/target/build/data", 1024),
        ("crates/desktop/assets/art", 256),
        ("crates/cli/target/data", 512),
        ("crates/cli/src.rs", 4),
        ("other/large", 512),
        ("other/tiny/file", 4),
        ("regular", 16),
    ] {
        let path = root.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, vec![1; kib * 1024]).unwrap();
    }
    std::os::unix::fs::symlink("crates", root.path().join("alias")).unwrap();
    let render = |args: &[&str]| {
        let out = command(home.path())
            .env("COLUMNS", "170")
            .args(args)
            .arg(root.path())
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{:?}",
            String::from_utf8_lossy(&out.stderr)
        );
        let text = String::from_utf8(out.stdout).unwrap();
        text.lines()
            .skip_while(|l| l.starts_with("CACHED"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let fresh = render(&["--no-cache", "--depth", "3"]);
    assert!(fresh.contains("FOLDERS 4 / 4"), "{fresh}");
    assert!(fresh.contains("01  crates/desktop/target/"), "{fresh}");
    assert!(fresh.contains("crates/cli/target/"));
    assert!(fresh.contains("crates/desktop/assets/"));
    assert!(fresh.contains("other/ "));
    assert!(!fresh.contains("other/tiny"));
    assert!(!fresh.contains("crates/ "));
    assert!(fresh.contains("FILES 2 / 2"));
    assert!(fresh.contains("alias [LINK]"));
    assert!(!fresh.contains("src.rs"));
    let original = render(&["--refresh", "--depth", "1"]);
    assert!(original.contains("FOLDERS 2 / 2"));
    assert!(original.contains("crates/ "));
    assert!(!original.contains("crates/desktop"));
    for args in [&[][..], &["--no-cache"], &["--cached"], &["--refresh"]] {
        assert_eq!(
            render(args),
            original,
            "expected immediate folders for {args:?}"
        );
    }
    assert_eq!(render(&["--cached", "--depth=3"]), fresh);
    let top = render(&["--top", "20"]);
    assert!(top.contains("FOLDERS 2 / 2"));
    assert!(!top.contains("crates/desktop"));
    let deeper = render(&["--cached", "--depth", "4", "--top", "1"]);
    assert!(deeper.contains("crates/desktop/target/build/"));
    assert!(!deeper.contains("crates/cli/"));
    let total = |text: &str| {
        text.lines()
            .find(|l| l.starts_with("TOTAL "))
            .unwrap()
            .split("    ")
            .next()
            .unwrap()
            .to_owned()
    };
    assert_eq!(total(&deeper), total(&original));
    assert_eq!(total(&fresh), total(&original));
}

#[test]
fn cached_subfolder_recomputes_shared_links_and_escapes_nested_names() {
    let root = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let child = root.path().join("sub");
    let branch = child.join("one/log\ns");
    fs::create_dir_all(&branch).unwrap();
    let file = root.path().join("a");
    fs::write(&file, vec![42; 512 * 1024]).unwrap();
    fs::hard_link(file, branch.join("linked")).unwrap();
    let scan = |path: &std::path::Path, mode: &str| {
        let out = command(home.path())
            .env("COLUMNS", "140")
            .args(["--depth", "2"])
            .arg(mode)
            .arg(path)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    scan(root.path(), "--refresh");
    let fresh = scan(&child, "--no-cache");
    assert!(fresh.contains("one/log\\ns/"), "{fresh}");
    fs::remove_file(branch.join("linked")).unwrap();
    let cached = scan(&child, "--cached");
    assert_eq!(cached.split_once('\n').unwrap().1, fresh);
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
