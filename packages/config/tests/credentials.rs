use std::{cell::RefCell, io::Cursor};
#[cfg(unix)]
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
};

use azami_config::{
    ConfigExplanation, CredentialError, CredentialKeyring, CredentialScope, CredentialSource,
    CredentialStore, CredentialTarget, ExposeSecret, KeyringError, SecretString,
    credential_directory,
};
#[cfg(unix)]
use azami_config::{EnrollmentRejected, RemovalStatus};

const ORIGIN: &str = "https://example.test";
const ORIGINAL: &str = "test-credential-original";

#[derive(Default)]
struct FakeKeyring {
    unavailable: bool,
    read_denied: bool,
    write_unconfirmed: bool,
    entry: RefCell<Option<(String, SecretString)>>,
}

#[cfg(unix)]
impl FakeKeyring {
    fn headless() -> Self {
        Self {
            unavailable: true,
            ..Self::default()
        }
    }
}

impl CredentialKeyring for FakeKeyring {
    fn read(&self, target: &CredentialTarget) -> Result<Option<SecretString>, KeyringError> {
        assert_eq!(target.scope(), CredentialScope::Client);
        if self.unavailable || self.read_denied {
            return Err(KeyringError::Unavailable);
        }
        Ok(self
            .entry
            .borrow()
            .as_ref()
            .filter(|(origin, _)| origin == target.origin().as_str())
            .map(|(_, secret)| secret.clone()))
    }

    fn write(&self, target: &CredentialTarget, secret: &SecretString) -> Result<(), KeyringError> {
        assert_eq!(target.scope(), CredentialScope::Client);
        if self.unavailable {
            return Err(KeyringError::Unavailable);
        }
        if self.write_unconfirmed {
            return Err(KeyringError::WriteUnconfirmed);
        }
        *self.entry.borrow_mut() = Some((target.origin().to_string(), secret.clone()));
        Ok(())
    }

    fn forget(&self, target: &CredentialTarget) -> Result<(), KeyringError> {
        if self.unavailable {
            return Err(KeyringError::Unavailable);
        }
        let mut entry = self.entry.borrow_mut();
        if entry
            .as_ref()
            .is_some_and(|(origin, _)| origin == target.origin().as_str())
        {
            *entry = None;
        }
        Ok(())
    }
}

#[cfg(unix)]
#[test]
fn manual_keychain_operations_survive_an_unusable_protected_directory() {
    let root = tempfile::tempdir().unwrap();
    let invalid = root.path().join("credentials");
    fs::write(&invalid, []).unwrap();
    let store = CredentialStore::new(Some(invalid), FakeKeyring::default());
    assert!(store.lock_manual_operator(ORIGIN).unwrap().is_none());
    assert_eq!(
        store.save_client(ORIGIN, ORIGINAL.into()).unwrap().source,
        CredentialSource::Keyring
    );
    assert_eq!(
        store.forget_client(ORIGIN).unwrap().keyring,
        RemovalStatus::Cleared
    );
}

#[cfg(unix)]
#[test]
fn manual_keychain_operations_respect_an_active_registration_lock() {
    let root = tempfile::tempdir().unwrap();
    let store = CredentialStore::new(
        Some(root.path().join("credentials")),
        FakeKeyring::default(),
    );
    let slot = store.lock_pending_enrollment(ORIGIN).unwrap();
    assert!(matches!(
        store.lock_manual_operator(ORIGIN),
        Err(CredentialError::EnrollmentBusy)
    ));
    drop(slot);
    assert!(store.lock_manual_operator(ORIGIN).unwrap().is_some());
}

#[cfg(unix)]
#[test]
fn forget_client_clears_both_backends_without_touching_other_credentials() {
    let root = tempfile::tempdir().unwrap();
    let directory = Some(root.path().join("credentials"));
    let headless = CredentialStore::new(directory.clone(), FakeKeyring::headless());
    let store = CredentialStore::new(directory, FakeKeyring::default());
    let client = target(CredentialScope::Client);
    let worker = target(CredentialScope::Worker);
    let other =
        CredentialTarget::new("https://other.example.test", CredentialScope::Client).unwrap();
    headless
        .save_client(other.origin().as_str(), ORIGINAL.into())
        .unwrap();
    store.save_enrollment(&worker, Ok(ORIGINAL.into())).unwrap();
    store
        .save_client("https://example.test:443", ORIGINAL.into())
        .unwrap();
    headless.save_client(ORIGIN, ORIGINAL.into()).unwrap();
    assert_eq!(
        store
            .resolve(&client, None, None, true)
            .unwrap()
            .unwrap()
            .source,
        CredentialSource::Keyring
    );
    for _ in 0..2 {
        assert!(store.forget_client(ORIGIN).unwrap().confirmed());
        assert!(store.resolve(&client, None, None, true).unwrap().is_none());
        assert!(store.resolve(&other, None, None, true).unwrap().is_some());
        assert!(store.resolve(&worker, None, None, false).unwrap().is_some());
    }
}

#[cfg(unix)]
#[test]
fn unavailable_keyring_is_reported_even_when_forget_removes_the_protected_file() {
    let root = tempfile::tempdir().unwrap();
    let store = CredentialStore::new(
        Some(root.path().join("credentials")),
        FakeKeyring::headless(),
    );
    assert_eq!(
        store.save_client(ORIGIN, ORIGINAL.into()).unwrap().source,
        CredentialSource::ProtectedFile
    );
    let result = store.forget_client(ORIGIN).unwrap();
    assert_eq!(result.keyring, RemovalStatus::Unconfirmed);
    assert_eq!(result.protected_file, RemovalStatus::Cleared);
    assert!(
        store
            .resolve(&target(CredentialScope::Client), None, None, true)
            .unwrap()
            .is_none()
    );
}

#[cfg(unix)]
#[test]
fn keyring_recovery_clears_the_fallback_after_a_confirmed_save() {
    let root = tempfile::tempdir().unwrap();
    let directory = Some(root.path().join("credentials"));
    let available = CredentialStore::new(directory.clone(), FakeKeyring::default());
    let unavailable = CredentialStore::new(directory, FakeKeyring::headless());
    let client = target(CredentialScope::Client);
    assert_eq!(
        available
            .save_client(ORIGIN, ORIGINAL.into())
            .unwrap()
            .source,
        CredentialSource::Keyring
    );
    let replacement = "fixture-replacement";
    assert_eq!(
        unavailable
            .save_client(ORIGIN, replacement.into())
            .unwrap()
            .source,
        CredentialSource::ProtectedFile
    );
    let resolve = |store: &CredentialStore<FakeKeyring>| {
        store
            .resolve(&client, None, None, true)
            .unwrap()
            .unwrap()
            .secret
    };
    assert_eq!(resolve(&unavailable).expose_secret(), replacement);
    assert_eq!(resolve(&available).expose_secret(), ORIGINAL);
    let newest = "fixture-keyring-refresh";
    let saved = available.save_client(ORIGIN, newest.into()).unwrap();
    assert_eq!(saved.source, CredentialSource::Keyring);
    assert_eq!(saved.protected_file_cleanup, Some(RemovalStatus::Cleared));
    assert_eq!(resolve(&available).expose_secret(), newest);
    assert!(
        unavailable
            .resolve(&client, None, None, true)
            .unwrap()
            .is_none()
    );
}

#[cfg(unix)]
#[test]
fn confirmed_keyring_save_reports_an_unsafe_fallback_as_unconfirmed() {
    let root = tempfile::tempdir().unwrap();
    let directory = root.path().join("credentials");
    symlink(root.path(), &directory).unwrap();
    let store = CredentialStore::new(Some(directory), FakeKeyring::default());
    let saved = store.save_client(ORIGIN, ORIGINAL.into()).unwrap();
    assert_eq!(saved.source, CredentialSource::Keyring);
    assert_eq!(
        saved.protected_file_cleanup,
        Some(RemovalStatus::Unconfirmed)
    );
    let credential = store
        .resolve(&target(CredentialScope::Client), None, None, true)
        .unwrap()
        .unwrap();
    assert_eq!(credential.secret.expose_secret(), ORIGINAL);
}

#[cfg(unix)]
#[test]
fn successful_keyring_write_keeps_the_fallback_when_read_access_is_denied() {
    let root = tempfile::tempdir().unwrap();
    let directory = Some(root.path().join("credentials"));
    let headless = CredentialStore::new(directory.clone(), FakeKeyring::headless());
    headless.save_client(ORIGIN, ORIGINAL.into()).unwrap();

    let store = CredentialStore::new(
        directory,
        FakeKeyring {
            read_denied: true,
            ..FakeKeyring::default()
        },
    );
    let saved = store
        .save_client(ORIGIN, "fixture-keyring-replacement".into())
        .unwrap();
    assert_eq!(saved.source, CredentialSource::Keyring);
    assert_eq!(
        saved.protected_file_cleanup,
        Some(RemovalStatus::Unconfirmed)
    );
    let selected = store
        .resolve(&target(CredentialScope::Client), None, None, true)
        .unwrap()
        .unwrap();
    assert_eq!(selected.source, CredentialSource::ProtectedFile);
    assert_eq!(selected.secret.expose_secret(), ORIGINAL);
}

#[cfg(unix)]
#[test]
fn unconfirmed_keyring_save_keeps_the_existing_fallback() {
    let root = tempfile::tempdir().unwrap();
    let directory = Some(root.path().join("credentials"));
    let headless = CredentialStore::new(directory.clone(), FakeKeyring::headless());
    headless.save_client(ORIGIN, ORIGINAL.into()).unwrap();
    let store = CredentialStore::new(
        directory,
        FakeKeyring {
            write_unconfirmed: true,
            ..FakeKeyring::default()
        },
    );
    assert!(matches!(
        store.save_client(ORIGIN, "fixture-replacement".into()),
        Err(CredentialError::Keyring(KeyringError::WriteUnconfirmed))
    ));
    let fallback = headless
        .resolve(&target(CredentialScope::Client), None, None, true)
        .unwrap()
        .unwrap();
    assert_eq!(fallback.secret.expose_secret(), ORIGINAL);
}

#[cfg(unix)]
#[test]
fn forget_client_cannot_confirm_an_unknown_protected_file_location() {
    let store = CredentialStore::new(None, FakeKeyring::default());
    let saved = store.save_client(ORIGIN, ORIGINAL.into()).unwrap();
    assert_eq!(saved.source, CredentialSource::Keyring);
    assert_eq!(
        saved.protected_file_cleanup,
        Some(RemovalStatus::Unconfirmed)
    );
    let result = store.forget_client(ORIGIN).unwrap();
    assert_eq!(result.keyring, RemovalStatus::Cleared);
    assert_eq!(result.protected_file, RemovalStatus::Unconfirmed);
}

#[cfg(unix)]
#[test]
fn forget_client_attempts_keyring_even_when_protected_file_is_unsafe() {
    let root = tempfile::tempdir().unwrap();
    let directory = root.path().join("credentials");
    let store = CredentialStore::new(Some(directory.clone()), FakeKeyring::default());
    let client = target(CredentialScope::Client);
    store.save_client(ORIGIN, ORIGINAL.into()).unwrap();
    symlink(root.path(), &directory).unwrap();
    let result = store.forget_client(ORIGIN).unwrap();
    assert_eq!(result.keyring, RemovalStatus::Cleared);
    assert_eq!(result.protected_file, RemovalStatus::Unconfirmed);
    fs::remove_file(directory).unwrap();
    assert!(store.resolve(&client, None, None, true).unwrap().is_none());
}

#[cfg(unix)]
#[test]
fn unconfirmed_native_write_does_not_save_a_fallback_copy() {
    let root = tempfile::tempdir().unwrap();
    let directory = root.path().join("credentials");
    let store = CredentialStore::new(
        Some(directory.clone()),
        FakeKeyring {
            write_unconfirmed: true,
            ..FakeKeyring::default()
        },
    );
    assert!(matches!(
        store.save_enrollment(&target(CredentialScope::Client), Ok(ORIGINAL.into())),
        Err(CredentialError::Keyring(KeyringError::WriteUnconfirmed))
    ));
    assert!(!directory.exists());
}

#[cfg(target_os = "macos")]
fn require_disposable_macos_keychain() {
    use std::{env, path::Path, process::Command};

    assert!(
        env::var("GITHUB_ACTIONS").as_deref() == Ok("true")
            && env::var("RUNNER_ENVIRONMENT").as_deref() == Ok("github-hosted")
            && env::var("RUNNER_OS").as_deref() == Ok("macOS"),
        "The native Keychain fixture requires GitHub-hosted macOS CI"
    );
    let runner_temp = fs::canonicalize(env::var_os("RUNNER_TEMP").expect("Missing runner temp"))
        .expect("Could not resolve runner temp");
    let expected = fs::canonicalize(
        env::var_os("AZAMI_TEST_KEYRING_PATH").expect("Run the CI Keychain setup first"),
    )
    .expect("Could not resolve the temporary Keychain");
    assert!(
        expected.is_file()
            && expected
                .file_name()
                .is_some_and(|name| name == "fixture.keychain-db")
            && expected.parent().is_some_and(|parent| {
                parent.parent() == Some(runner_temp.as_path())
                    && parent
                        .file_name()
                        .and_then(|name| name.to_str())
                        .is_some_and(|name| name.starts_with("azami-keyring."))
            }),
        "Expected this run's temporary Keychain under RUNNER_TEMP"
    );

    let output = Command::new("/usr/bin/security")
        .args(["default-keychain", "-d", "user"])
        .output()
        .expect("Could not inspect the default Keychain");
    let default_path = std::str::from_utf8(&output.stdout)
        .ok()
        .map(str::trim)
        .and_then(|path| path.strip_prefix('"'))
        .and_then(|path| path.strip_suffix('"'))
        .filter(|path| !path.contains('"') && Path::new(path).is_absolute())
        .and_then(|path| fs::canonicalize(path).ok());
    assert!(
        output.status.success() && default_path.as_ref() == Some(&expected),
        "The default Keychain is not this run's temporary Keychain"
    );
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
#[ignore = "requires hosted macOS CI or a disposable Linux session"]
fn disposable_native_credential_round_trip() {
    const CHILD: &str = "AZAMI_TEST_KEYRING_CHILD";
    const OVERWRITTEN: &str = "fixture-overwritten";
    let source = match std::env::var("AZAMI_TEST_DISPOSABLE_KEYRING").as_deref() {
        Ok("keyring") => CredentialSource::Keyring,
        Ok("protected_file") if cfg!(target_os = "linux") => CredentialSource::ProtectedFile,
        _ => {
            panic!("Set AZAMI_TEST_DISPOSABLE_KEYRING only inside a disposable keyring environment")
        }
    };
    #[cfg(target_os = "macos")]
    require_disposable_macos_keychain();

    let setup = std::env::var_os(CHILD).is_none();
    let root = setup.then(|| {
        tempfile::Builder::new()
            .prefix("azami-keyring-")
            .tempdir()
            .unwrap()
    });
    let directory = root.as_ref().map_or_else(
        || std::path::PathBuf::from(std::env::var_os(CHILD).unwrap()),
        |root| root.path().join("credentials"),
    );
    let namespace = directory
        .parent()
        .unwrap()
        .file_name()
        .unwrap()
        .to_str()
        .unwrap();
    let target_for = |label: &str| {
        CredentialTarget::new(
            &format!("https://{label}-{namespace}.example.test"),
            CredentialScope::Client,
        )
        .unwrap()
    };
    let old = target_for("old");
    let new = target_for("new");
    let store = CredentialStore::new(Some(directory.clone()), azami_config::OsKeyring);
    if setup {
        assert_eq!(
            store.save_enrollment(&old, Ok(ORIGINAL.into())).unwrap(),
            source
        );
        assert!(store.resolve(&new, None, None, true).unwrap().is_none());
        assert_eq!(
            store
                .save_enrollment(&new, Ok("fixture-replacement".into()))
                .unwrap(),
            source
        );
        if source == CredentialSource::ProtectedFile {
            assert_eq!(
                fs::metadata(&directory).unwrap().permissions().mode() & 0o777,
                0o700
            );
            for file in fs::read_dir(&directory).unwrap() {
                assert_eq!(
                    file.unwrap().metadata().unwrap().permissions().mode() & 0o777,
                    0o600
                );
            }
        } else {
            assert!(!directory.exists());
        }
        assert!(
            std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--ignored",
                    "--exact",
                    "disposable_native_credential_round_trip"
                ])
                .env(CHILD, &directory)
                .status()
                .unwrap()
                .success()
        );
        let loaded = store.resolve(&new, None, None, true).unwrap().unwrap();
        assert_eq!(loaded.source, source);
        assert!(loaded.secret.expose_secret() == OVERWRITTEN);
    } else {
        for (target, expected) in [(&old, ORIGINAL), (&new, "fixture-replacement")] {
            let loaded = store.resolve(target, None, None, true).unwrap().unwrap();
            assert_eq!(loaded.source, source);
            assert!(loaded.secret.expose_secret() == expected);
        }
        #[cfg(target_os = "macos")]
        require_disposable_macos_keychain();
        assert_eq!(
            store.save_enrollment(&new, Ok(OVERWRITTEN.into())).unwrap(),
            source
        );
    }
}

fn target(scope: CredentialScope) -> CredentialTarget {
    CredentialTarget::new(ORIGIN, scope).unwrap()
}

#[test]
fn client_uses_requested_stdin_then_environment_then_interactive_storage() {
    let root = tempfile::tempdir().unwrap();
    let directory = credential_directory(Some(root.path()), None).unwrap();
    let store = CredentialStore::new(Some(directory.clone()), FakeKeyring::default());
    let target = target(CredentialScope::Client);
    #[cfg(unix)]
    assert_eq!(
        store.save_enrollment(&target, Ok(ORIGINAL.into())).unwrap(),
        CredentialSource::Keyring
    );
    assert!(!directory.exists());

    let mut stdin = Cursor::new(b"test-stdin\n");
    let selected = store
        .resolve(
            &target,
            Some(&mut stdin),
            Some("test-environment".into()),
            true,
        )
        .unwrap()
        .unwrap();
    assert_eq!(selected.source, CredentialSource::StandardInput);
    assert_eq!(selected.secret.expose_secret(), "test-stdin");
    let selected = store
        .resolve(&target, None, Some("test-environment".into()), false)
        .unwrap()
        .unwrap();
    assert_eq!(selected.source, CredentialSource::Environment);
    assert_eq!(selected.secret.expose_secret(), "test-environment");
    assert!(store.resolve(&target, None, None, false).unwrap().is_none());
    #[cfg(any(unix, windows))]
    {
        let selected = store.resolve(&target, None, None, true).unwrap().unwrap();
        assert_eq!(selected.source, CredentialSource::Keyring);
        assert_eq!(selected.secret.expose_secret(), ORIGINAL);
        assert!(!format!("{selected:?}").contains(ORIGINAL));
        let different =
            CredentialTarget::new("https://other.example.test", CredentialScope::Client).unwrap();
        assert!(
            store
                .resolve(&different, None, None, true)
                .unwrap()
                .is_none()
        );
    }
    #[cfg(not(any(unix, windows)))]
    assert!(matches!(
        store.resolve(&target, None, None, true),
        Err(CredentialError::ProtectedStorageUnsupported)
    ));

    let mut invalid = Cursor::new(b"\n");
    assert!(matches!(
        store.resolve(
            &target,
            Some(&mut invalid),
            Some("test-environment".into()),
            true
        ),
        Err(CredentialError::InvalidToken)
    ));
}

#[cfg(unix)]
#[test]
fn workers_and_headless_clients_use_the_default_owner_only_store() {
    let home = tempfile::tempdir().unwrap();
    let directory = credential_directory(None, Some(home.path())).unwrap();
    assert_eq!(
        directory,
        home.path().join(".local/share/azami/credentials")
    );
    let store = CredentialStore::new(Some(directory.clone()), FakeKeyring::headless());
    for (scope, token) in [
        (CredentialScope::Client, "test-client"),
        (CredentialScope::Worker, "test-worker"),
    ] {
        let target = target(scope);
        assert_eq!(
            store.save_enrollment(&target, Ok(token.into())).unwrap(),
            CredentialSource::ProtectedFile,
        );
        let selected = store.resolve(&target, None, None, true).unwrap().unwrap();
        assert_eq!(selected.secret.expose_secret(), token);
        assert_eq!(selected.source, CredentialSource::ProtectedFile);
    }
    let worker = target(CredentialScope::Worker);
    let canonical_equivalent =
        CredentialTarget::new("https://EXAMPLE.test:443/", CredentialScope::Worker).unwrap();
    let selected = store
        .resolve(
            &canonical_equivalent,
            None,
            Some("test-client-environment".into()),
            false,
        )
        .unwrap()
        .unwrap();
    assert_eq!(selected.secret.expose_secret(), "test-worker");
    let different =
        CredentialTarget::new("https://other.example.test", CredentialScope::Worker).unwrap();
    assert!(
        store
            .resolve(&different, None, None, true)
            .unwrap()
            .is_none()
    );
    let fresh_origin =
        CredentialTarget::new("https://second.example.test", CredentialScope::Client).unwrap();
    store
        .save_enrollment(&fresh_origin, Ok("test-other".into()))
        .unwrap();
    assert_eq!(
        store
            .resolve(&worker, None, None, false)
            .unwrap()
            .unwrap()
            .secret
            .expose_secret(),
        "test-worker",
    );

    assert_eq!(
        fs::metadata(&directory).unwrap().permissions().mode() & 0o777,
        0o700
    );
    let entries: Vec<_> = fs::read_dir(&directory)
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(entries.len(), 3);
    for entry in entries {
        assert_eq!(
            entry.metadata().unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
}

#[cfg(unix)]
#[test]
fn rejected_enrollment_keeps_the_saved_file_and_replacement_is_atomic() {
    let root = tempfile::tempdir().unwrap();
    let directory = root.path().join("credentials");
    let store = CredentialStore::new(Some(directory.clone()), FakeKeyring::headless());
    let target = target(CredentialScope::Worker);

    store.save_enrollment(&target, Ok(ORIGINAL.into())).unwrap();
    let file_path = fs::read_dir(&directory)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let mut before = fs::File::open(&file_path).unwrap();
    assert!(matches!(
        store.save_enrollment(&target, Err(EnrollmentRejected)),
        Err(CredentialError::EnrollmentRejected(_))
    ));
    assert_eq!(
        store
            .resolve(&target, None, None, false)
            .unwrap()
            .unwrap()
            .secret
            .expose_secret(),
        ORIGINAL,
    );
    store
        .save_enrollment(&target, Ok("test-replacement".into()))
        .unwrap();
    let mut original_inode = String::new();
    std::io::Read::read_to_string(&mut before, &mut original_inode).unwrap();
    assert_eq!(original_inode, ORIGINAL);
    assert_eq!(fs::read_to_string(file_path).unwrap(), "test-replacement");
    assert_eq!(fs::read_dir(&directory).unwrap().count(), 1);
}

#[cfg(unix)]
#[test]
fn refuses_unsafe_files_and_never_follows_a_symlink() {
    let root = tempfile::tempdir().unwrap();
    let directory = root.path().join("credentials");
    let store = CredentialStore::new(Some(directory.clone()), FakeKeyring::headless());
    let target = target(CredentialScope::Worker);
    store.save_enrollment(&target, Ok(ORIGINAL.into())).unwrap();
    let path = fs::read_dir(&directory)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
    assert!(matches!(
        store.resolve(&target, None, None, false),
        Err(CredentialError::UnsafeFile)
    ));
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o750)).unwrap();
    assert!(matches!(
        store.resolve(&target, None, None, false),
        Err(CredentialError::UnsafeFile)
    ));
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o700)).unwrap();

    let outside = root.path().join("outside");
    fs::rename(&path, &outside).unwrap();
    symlink(&outside, &path).unwrap();
    assert!(matches!(
        store.resolve(&target, None, None, false),
        Err(CredentialError::UnsafeFile)
    ));
    assert!(matches!(
        store.save_enrollment(&target, Ok("test-replacement".into())),
        Err(CredentialError::UnsafeFile)
    ));
    assert_eq!(fs::read_to_string(outside).unwrap(), ORIGINAL);
}

#[test]
fn explanation_serializes_only_the_source_kind() {
    let public = ConfigExplanation {
        credential_source: Some(CredentialSource::ProtectedFile),
        ..ConfigExplanation::default()
    };
    let output = toml::to_string(&public).unwrap();
    assert!(output.contains("credential_source = \"protected_file\""));
    assert!(!output.contains(ORIGINAL));
    assert!(!output.contains("identifier"));
    assert!(!output.contains("path"));
}

#[cfg(target_os = "linux")]
#[cfg(unix)]
#[test]
fn native_linux_without_a_session_keyring_uses_the_default_file() {
    const CHILD: &str = "AZAMI_TEST_HEADLESS_CREDENTIAL_CHILD";
    if std::env::var_os(CHILD).is_some() {
        let store = CredentialStore::from_environment();
        let target = target(CredentialScope::Client);
        assert_eq!(
            store.save_enrollment(&target, Ok(ORIGINAL.into())).unwrap(),
            CredentialSource::ProtectedFile
        );
        let reopened = CredentialStore::from_environment();
        let saved = reopened
            .resolve(&target, None, None, true)
            .unwrap()
            .unwrap();
        assert_eq!(saved.source, CredentialSource::ProtectedFile);
        assert_eq!(saved.secret.expose_secret(), ORIGINAL);
        return;
    }

    for stale_bus in [false, true] {
        let home = tempfile::tempdir().unwrap();
        let mut child = std::process::Command::new(std::env::current_exe().unwrap());
        child
            .args([
                "--exact",
                "native_linux_without_a_session_keyring_uses_the_default_file",
            ])
            .env_clear()
            .env(CHILD, "1")
            .env("HOME", home.path());
        if stale_bus {
            child.env(
                "DBUS_SESSION_BUS_ADDRESS",
                format!("unix:path={}", home.path().join("absent-bus").display()),
            );
        }
        let output = child.output().unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(home.path().join(".local/share/azami/credentials").is_dir());
    }
}
