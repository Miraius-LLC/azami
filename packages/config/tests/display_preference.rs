use std::{ffi::OsStr, fs, path::Path};

use azami_config::{DisplayPreference, load_user_config, resolve_display_preference};
use tempfile::tempdir;

#[cfg(windows)]
#[path = "support/windows_profile.rs"]
mod windows_profile;

fn preference(flag: Option<&str>, environment: Option<&str>, xdg: &Path) -> DisplayPreference {
    resolve_display_preference(
        flag.map(OsStr::new),
        environment.map(OsStr::new),
        Some(xdg),
        None,
    )
}

#[test]
fn uses_the_first_nonblank_explicit_source_before_the_file() {
    let xdg = tempdir().unwrap();
    let directory = xdg.path().join("azami");
    fs::create_dir(&directory).unwrap();
    let file = directory.join("config.toml");
    fs::write(&file, "version = 1\nlang = 'ja'\n").unwrap();

    for (flag, environment, winner) in [
        (Some("en"), Some("fr"), "en"),
        (Some("  "), Some("ja-JP"), "ja-JP"),
        (None, Some("fr"), "fr"),
        (None, Some(" "), "ja"),
        (None, None, "ja"),
    ] {
        assert_eq!(
            preference(flag, environment, xdg.path()),
            DisplayPreference::Value(winner.into())
        );
    }

    // Explicit preferences continue to work when attempts to open the user file fail.
    fs::remove_file(&file).unwrap();
    fs::create_dir(&file).unwrap();
    assert_eq!(
        preference(Some("ja"), Some("en"), xdg.path()),
        DisplayPreference::Value("ja".into())
    );
    assert_eq!(
        preference(None, Some("ja"), xdg.path()),
        DisplayPreference::Value("ja".into())
    );
}

#[test]
fn missing_preferences_and_legacy_files_allow_os_fallback() {
    let home = tempdir().unwrap();
    let directory = home.path().join(".config/azami");
    let from_home =
        || resolve_display_preference(None, None, Some(Path::new("relative")), Some(home.path()));
    assert_eq!(from_home(), DisplayPreference::Unset);
    fs::create_dir_all(&directory).unwrap();
    let file = directory.join("config.toml");
    for body in [
        "version = 1\n",
        "version = 1\nlang = '  '\n",
        "health_port = 7421\n",
    ] {
        fs::write(&file, body).unwrap();
        assert_eq!(from_home(), DisplayPreference::Unset);
    }
    fs::write(file, "version = 1\nlang = 'ja'\n").unwrap();
    assert_eq!(from_home(), DisplayPreference::Value("ja".into()));
}

#[test]
fn invalid_files_signal_english_without_weakening_operational_validation() {
    let xdg = tempdir().unwrap();
    let directory = xdg.path().join("azami");
    fs::create_dir(&directory).unwrap();
    let file = directory.join("config.toml");
    for body in [
        "version = 1\nlang = [",
        "version = 2\nlang = 'ja'\n",
        "version = 1\nlang = true\n",
        "version = 1\nlang = 'ja'\nserver_url = 'https://user:secret@example.org'\n",
    ] {
        fs::write(&file, body).unwrap();
        assert_eq!(
            preference(None, None, xdg.path()),
            DisplayPreference::Unavailable
        );
        assert!(load_user_config(Some(xdg.path()), None).is_err());
    }
    fs::remove_file(&file).unwrap();
    fs::create_dir(&file).unwrap();
    assert_eq!(
        preference(None, None, xdg.path()),
        DisplayPreference::Unavailable
    );
    assert!(load_user_config(Some(xdg.path()), None).is_err());
}

#[cfg(unix)]
#[test]
fn non_unicode_overrides_do_not_select_a_lower_priority_language() {
    use std::os::unix::ffi::OsStrExt;

    let bad = OsStr::from_bytes(&[0xff]);
    let japanese = OsStr::new("ja");
    assert_eq!(
        resolve_display_preference(Some(bad), Some(japanese), None, None),
        DisplayPreference::Unavailable
    );
    assert_eq!(
        resolve_display_preference(None, Some(bad), None, None),
        DisplayPreference::Unavailable
    );
    assert_eq!(
        resolve_display_preference(Some(japanese), Some(bad), None, None),
        DisplayPreference::Value("ja".into())
    );
}

#[test]
fn staged_configuration_does_not_replace_a_concurrent_update() {
    #[cfg(windows)]
    {
        const CHILD: &str = "AZAMI_TEST_DISPLAY_PREFERENCE_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let profile = windows_profile::windows_profile().unwrap();
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "staged_configuration_does_not_replace_a_concurrent_update",
                ])
                .env(CHILD, "1")
                .env("LOCALAPPDATA", profile.path())
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            return;
        }
    }

    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("config.toml");
    let old = "version = 1\nlang = 'en'\n";
    let current = format!("{old}server_url = 'https://fixture.invalid'\n");
    std::fs::write(&path, &current).unwrap();
    let error = azami_config::publish_user_config_if_current(&path, Some(old), || {
        panic!("a stale writer must not publish")
    })
    .unwrap_err();
    let expected = if cfg!(any(unix, windows)) {
        std::io::ErrorKind::WouldBlock
    } else {
        std::io::ErrorKind::Unsupported
    };
    assert_eq!(error.kind(), expected);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), current);
}
