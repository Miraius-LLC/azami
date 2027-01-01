#[cfg(windows)]
use std::{cell::RefCell, collections::BTreeMap, rc::Rc};
#[cfg(unix)]
use std::{
    fs,
    io::Write as _,
    os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _, PermissionsExt as _, symlink},
};

use azami_config::{
    ConfigExplanation, CredentialScope, CredentialSource, CredentialStore, CredentialTarget,
    credential_directory,
};
#[cfg(any(unix, windows))]
use azami_config::{CredentialError, ExposeSecret};
#[cfg(windows)]
use azami_config::{CredentialKeyring, KeyringError, SecretString};
#[cfg(unix)]
use azami_config::{EnrollmentRejected, OsKeyring, load_worker_origin, worker_origin_path};

const ORIGIN: &str = "https://example.test";
const ORIGINAL: &str = "test-credential-original";

#[cfg(windows)]
#[derive(Default)]
struct FakeKeyring {
    write_unconfirmed: bool,
    shadowed: BTreeMap<String, SecretString>,
    entries: Rc<RefCell<BTreeMap<String, SecretString>>>,
}

#[cfg(windows)]
impl CredentialKeyring for FakeKeyring {
    fn read(&self, target: &CredentialTarget) -> Result<Option<SecretString>, KeyringError> {
        let account = target.account();
        if let Some(secret) = self.shadowed.get(&account) {
            return Ok(Some(secret.clone()));
        }
        Ok(self.entries.borrow().get(&account).cloned())
    }

    fn write(&self, target: &CredentialTarget, secret: &SecretString) -> Result<(), KeyringError> {
        if self.write_unconfirmed {
            return Err(KeyringError::WriteUnconfirmed);
        }
        self.entries
            .borrow_mut()
            .insert(target.account(), secret.clone());
        Ok(())
    }

    fn forget(&self, target: &CredentialTarget) -> Result<(), KeyringError> {
        self.entries.borrow_mut().remove(&target.account());
        Ok(())
    }
}

#[allow(dead_code)]
fn target(scope: CredentialScope) -> CredentialTarget {
    CredentialTarget::new(ORIGIN, scope).unwrap()
}

#[cfg(windows)]
#[test]
fn windows_store_uses_the_keyring_for_the_exact_origin() {
    let root = tempfile::tempdir().unwrap();
    let directory = credential_directory(Some(root.path()), None).unwrap();
    let store = CredentialStore::new(Some(directory.clone()), FakeKeyring::default());
    let worker = target(CredentialScope::Worker);
    assert_eq!(
        store.save_enrollment(&worker, Ok(ORIGINAL.into())).unwrap(),
        CredentialSource::Keyring
    );
    assert!(!directory.exists());

    let selected = store.resolve(&worker).unwrap().unwrap();
    assert_eq!(selected.source, CredentialSource::Keyring);
    assert_eq!(selected.secret.expose_secret(), ORIGINAL);
    assert!(!format!("{selected:?}").contains(ORIGINAL));
    let different =
        CredentialTarget::new("https://other.example.test", CredentialScope::Worker).unwrap();
    assert!(store.resolve(&different).unwrap().is_none());

    let unconfirmed = CredentialStore::new(
        Some(directory.clone()),
        FakeKeyring {
            write_unconfirmed: true,
            ..FakeKeyring::default()
        },
    );
    assert!(matches!(
        unconfirmed.save_enrollment(&worker, Ok(ORIGINAL.into())),
        Err(CredentialError::Keyring(KeyringError::WriteUnconfirmed))
    ));
    assert!(!directory.exists());
}

#[cfg(windows)]
#[test]
fn windows_promotion_check_stops_when_shadowed_and_keeps_active_credential() {
    let root = tempfile::tempdir().unwrap();
    let directory = credential_directory(Some(root.path()), None).unwrap();
    let worker = target(CredentialScope::Worker);
    let staged_account = format!("pending-{}", worker.account());

    let healthy_entries = Rc::new(RefCell::new(BTreeMap::new()));
    let healthy = CredentialStore::new(
        Some(directory.clone()),
        FakeKeyring {
            entries: Rc::clone(&healthy_entries),
            ..FakeKeyring::default()
        },
    );
    healthy
        .save_enrollment(&worker, Ok(ORIGINAL.into()))
        .unwrap();
    healthy
        .check_enrollment_promotion(&worker, &SecretString::from("test-candidate"))
        .unwrap();
    assert_eq!(
        healthy
            .resolve(&worker)
            .unwrap()
            .unwrap()
            .secret
            .expose_secret(),
        ORIGINAL
    );
    assert!(!healthy_entries.borrow().contains_key(&staged_account));

    let entries = Rc::new(RefCell::new(BTreeMap::new()));
    let store = CredentialStore::new(
        Some(directory.clone()),
        FakeKeyring {
            shadowed: BTreeMap::from([(
                staged_account.clone(),
                SecretString::from("shadowed-credential"),
            )]),
            entries: Rc::clone(&entries),
            ..FakeKeyring::default()
        },
    );
    store.save_enrollment(&worker, Ok(ORIGINAL.into())).unwrap();
    assert!(matches!(
        store.check_enrollment_promotion(&worker, &SecretString::from("test-replacement")),
        Err(CredentialError::EnrollmentShadowed)
    ));
    let selected = store.resolve(&worker).unwrap().unwrap();
    assert_eq!(selected.source, CredentialSource::Keyring);
    assert_eq!(selected.secret.expose_secret(), ORIGINAL);
    assert!(!entries.borrow().contains_key(&staged_account));
    assert!(!directory.exists());
}

#[cfg(unix)]
#[test]
fn existing_unix_registration_and_pending_enrollment_files_remain_readable() {
    const EXISTING_WORKER_FILE: &str =
        "worker-43b4bf7b28d26cc871fd6bed5c53cc9b23f02721381e74ca80820c02e0bb6c9b";
    const EXISTING_PENDING_FILE: &str =
        "enrollment-client-f70b864ced4938a3fb3846acfd70f3f96db966e18b9decd940b2277e968bc18a";
    const EXISTING_WORKER_TOKEN: &str = "existing-registered-worker-token";
    const EXISTING_PENDING_RECORD: &str = r#"{"attempt_id":"existing-pending-attempt"}"#;
    const CHILD_HOME: &str = "AZAMI_TEST_EXISTING_REGISTRATION_HOME";

    if let Some(home) = std::env::var_os(CHILD_HOME) {
        let home = std::path::PathBuf::from(home);
        let origin_file = worker_origin_path(None, Some(&home)).unwrap();
        assert_eq!(load_worker_origin(&origin_file).unwrap(), ORIGIN);
        let store = CredentialStore::from_environment();
        let resolved = store
            .resolve(&target(CredentialScope::Worker))
            .unwrap()
            .unwrap();
        assert_eq!(resolved.source, CredentialSource::ProtectedFile);
        assert_eq!(resolved.secret.expose_secret(), EXISTING_WORKER_TOKEN);
        assert_eq!(
            store
                .pending_enrollment(ORIGIN)
                .unwrap()
                .unwrap()
                .expose_secret(),
            EXISTING_PENDING_RECORD
        );
        return;
    }

    let home = tempfile::tempdir().unwrap();
    let config_dir = home.path().join(".config/azami");
    let credentials_dir = home.path().join(".local/share/azami/credentials");
    for directory in [&config_dir, &credentials_dir] {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(directory)
            .unwrap();
    }
    let write_private = |path: &std::path::Path, contents: &str| {
        let mut file = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(path)
            .unwrap();
        file.write_all(contents.as_bytes()).unwrap();
    };
    write_private(&config_dir.join("worker-origin"), &format!("{ORIGIN}\n"));
    let worker_path = credentials_dir.join(EXISTING_WORKER_FILE);
    let pending_path = credentials_dir.join(EXISTING_PENDING_FILE);
    write_private(&worker_path, EXISTING_WORKER_TOKEN);
    write_private(&pending_path, EXISTING_PENDING_RECORD);

    assert_eq!(
        load_worker_origin(&worker_origin_path(None, Some(home.path())).unwrap()).unwrap(),
        ORIGIN
    );
    let store = CredentialStore::new(credential_directory(None, Some(home.path())), OsKeyring);
    for url in [ORIGIN, "https://EXAMPLE.test:443/"] {
        let worker = CredentialTarget::new(url, CredentialScope::Worker).unwrap();
        let selected = store.resolve(&worker).unwrap().unwrap();
        assert_eq!(selected.source, CredentialSource::ProtectedFile);
        assert_eq!(selected.secret.expose_secret(), EXISTING_WORKER_TOKEN);
        assert!(!format!("{selected:?}").contains(EXISTING_WORKER_TOKEN));
    }
    assert_eq!(
        store
            .pending_enrollment(ORIGIN)
            .unwrap()
            .unwrap()
            .expose_secret(),
        EXISTING_PENDING_RECORD
    );

    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "existing_unix_registration_and_pending_enrollment_files_remain_readable",
        ])
        .env_clear()
        .env(CHILD_HOME, home.path())
        .env("HOME", home.path())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let slot = store.lock_pending_enrollment(ORIGIN).unwrap();
    assert_eq!(
        slot.load().unwrap().unwrap().expose_secret(),
        EXISTING_PENDING_RECORD
    );
    let updated_pending = r#"{"attempt_id":"resumed-pending-attempt"}"#;
    slot.save(&updated_pending.into()).unwrap();
    assert_eq!(fs::read_to_string(&pending_path).unwrap(), updated_pending);
    slot.clear().unwrap();
    assert!(!pending_path.exists());
    assert_eq!(
        fs::read_to_string(&worker_path).unwrap(),
        EXISTING_WORKER_TOKEN
    );
}

#[cfg(unix)]
#[test]
fn unix_credentials_use_the_default_owner_only_store() {
    let home = tempfile::tempdir().unwrap();
    let directory = credential_directory(None, Some(home.path())).unwrap();
    assert_eq!(
        directory,
        home.path().join(".local/share/azami/credentials")
    );
    let store = CredentialStore::new(Some(directory.clone()), OsKeyring);
    for (scope, token) in [
        (CredentialScope::Client, "test-client"),
        (CredentialScope::Worker, "test-worker"),
    ] {
        let target = target(scope);
        assert_eq!(
            store.save_enrollment(&target, Ok(token.into())).unwrap(),
            CredentialSource::ProtectedFile,
        );
        let selected = store.resolve(&target).unwrap().unwrap();
        assert_eq!(selected.secret.expose_secret(), token);
        assert_eq!(selected.source, CredentialSource::ProtectedFile);
    }
    let worker = target(CredentialScope::Worker);
    let canonical_equivalent =
        CredentialTarget::new("https://EXAMPLE.test:443/", CredentialScope::Worker).unwrap();
    let selected = store.resolve(&canonical_equivalent).unwrap().unwrap();
    assert_eq!(selected.secret.expose_secret(), "test-worker");
    let different =
        CredentialTarget::new("https://other.example.test", CredentialScope::Worker).unwrap();
    assert!(store.resolve(&different).unwrap().is_none());
    let fresh_origin =
        CredentialTarget::new("https://second.example.test", CredentialScope::Client).unwrap();
    store
        .save_enrollment(&fresh_origin, Ok("test-other".into()))
        .unwrap();
    assert_eq!(
        store
            .resolve(&worker)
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
    let store = CredentialStore::new(Some(directory.clone()), OsKeyring);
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
            .resolve(&target)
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
    let store = CredentialStore::new(Some(directory.clone()), OsKeyring);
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
        store.resolve(&target),
        Err(CredentialError::UnsafeFile)
    ));
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o750)).unwrap();
    assert!(matches!(
        store.resolve(&target),
        Err(CredentialError::UnsafeFile)
    ));
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o700)).unwrap();

    let outside = root.path().join("outside");
    fs::rename(&path, &outside).unwrap();
    symlink(&outside, &path).unwrap();
    assert!(matches!(
        store.resolve(&target),
        Err(CredentialError::UnsafeFile)
    ));
    assert!(matches!(
        store.save_enrollment(&target, Ok("test-replacement".into())),
        Err(CredentialError::UnsafeFile)
    ));
    assert_eq!(fs::read_to_string(outside).unwrap(), ORIGINAL);
}

#[cfg(unix)]
#[test]
fn pending_enrollment_lock_rejects_second_holder_until_released() {
    let root = tempfile::tempdir().unwrap();
    let directory = root.path().join("credentials");
    let store = CredentialStore::new(Some(directory), OsKeyring);

    let first = store.lock_pending_enrollment(ORIGIN).unwrap();
    assert!(matches!(
        store.lock_pending_enrollment(ORIGIN),
        Err(CredentialError::EnrollmentBusy)
    ));
    drop(first);

    let second = store.lock_pending_enrollment(ORIGIN).unwrap();
    assert!(second.load().unwrap().is_none());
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
