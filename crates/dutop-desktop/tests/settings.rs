use dutop_desktop::settings::Settings;

#[test]
fn roots_are_deduplicated_bounded_and_persisted_without_scan_data() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let mut settings = Settings::default();
    for n in 0..20 {
        settings.remember(dir.path().join(n.to_string()));
    }
    settings.remember(dir.path().join("19"));
    assert_eq!(settings.roots.len(), 12);
    settings.top = 99;
    settings.save(&path).unwrap();
    let saved = Settings::load(&path);
    assert_eq!(saved.roots, settings.roots);
    assert_eq!(saved.top, 99);
}

#[test]
fn corrupt_settings_recover_with_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    std::fs::write(&path, "bad data").unwrap();
    assert_eq!(Settings::load(&path).top, 10);
}
