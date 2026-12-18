//! Choose scoped credentials and keep the stored value outside shared configuration.

use std::{
    ffi::OsString,
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

use secrecy::zeroize::Zeroizing;
pub use secrecy::{ExposeSecret, SecretString};
use serde::Serialize;
use sha2::{Digest, Sha256};
use thiserror::Error;
use url::Url;

#[cfg(not(windows))]
use std::env;

use crate::{protected_file, schema::parse_origin};

/// The explicit Client credential input.
pub const CLIENT_TOKEN_ENV: &str = "AZAMI_TOKEN";

#[cfg(any(target_os = "linux", target_os = "macos"))]
const KEYRING_SERVICE: &str = "azami";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CredentialScope {
    Client,
    Worker,
}

impl CredentialScope {
    fn name(self) -> &'static str {
        match self {
            Self::Client => "client",
            Self::Worker => "worker",
        }
    }
}

/// A credential can only be selected for this canonical origin and scope.
#[derive(Debug, Eq, PartialEq)]
pub struct CredentialTarget {
    origin: Url,
    scope: CredentialScope,
    pending: bool,
}

impl CredentialTarget {
    pub fn new(origin: &str, scope: CredentialScope) -> Result<Self, CredentialError> {
        let origin = parse_origin(origin).map_err(|()| CredentialError::InvalidOrigin)?;
        Ok(Self {
            origin,
            scope,
            pending: false,
        })
    }

    pub fn origin(&self) -> &Url {
        &self.origin
    }

    pub fn scope(&self) -> CredentialScope {
        self.scope
    }

    fn account(&self) -> String {
        format!(
            "{}{}:{}",
            if self.pending { "pending-" } else { "" },
            self.scope.name(),
            self.origin.origin().ascii_serialization()
        )
    }

    fn filename(&self) -> String {
        let digest = Sha256::digest(self.account().as_bytes());
        format!("{}-{}", self.scope.name(), hex::encode(digest))
    }
}

/// Source kinds are safe to explain without exposing a token or storage identifier.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(into = "&'static str")]
pub enum CredentialSource {
    StandardInput,
    Environment,
    Keyring,
    ProtectedFile,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RemovalStatus {
    Cleared,
    Unconfirmed,
}

impl RemovalStatus {
    fn from_result<T, E>(result: Result<T, E>) -> Self {
        if result.is_ok() {
            Self::Cleared
        } else {
            Self::Unconfirmed
        }
    }
}

#[derive(Debug)]
pub struct ClientCredentialSave {
    pub source: CredentialSource,
    pub protected_file_cleanup: Option<RemovalStatus>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct CredentialRemoval {
    pub keyring: RemovalStatus,
    pub protected_file: RemovalStatus,
}

impl CredentialRemoval {
    pub fn confirmed(self) -> bool {
        self.keyring == RemovalStatus::Cleared && self.protected_file == RemovalStatus::Cleared
    }
}

impl CredentialSource {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::StandardInput => "standard_input",
            Self::Environment => "environment",
            Self::Keyring => "keyring",
            Self::ProtectedFile => "protected_file",
        }
    }
}

#[derive(Debug)]
pub struct ResolvedCredential {
    pub source: CredentialSource,
    pub secret: SecretString,
}

impl From<CredentialSource> for &'static str {
    fn from(source: CredentialSource) -> Self {
        source.as_str()
    }
}

/// Recoverable keyring unavailability is distinct from corrupt or failed storage.
#[derive(Debug, Error)]
pub enum KeyringError {
    #[error("The operating system keyring is unavailable.")]
    Unavailable,
    #[error("The operating system keyring could not complete the operation.")]
    Failed,
    #[error(
        "The operating system keyring did not confirm the save. Check the keyring before trying again."
    )]
    WriteUnconfirmed,
    #[error("macOS Keychain {stage:?} failed (OSStatus {status}).")]
    MacWrite {
        stage: MacKeychainStage,
        status: i32,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MacKeychainStage {
    Open,
    Find,
    Add,
    Update,
}

impl MacKeychainStage {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Find => "find",
            Self::Add => "add",
            Self::Update => "update",
        }
    }
}

/// The redacted native result for an unsuccessful macOS save.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct MacKeychainDiagnostic {
    pub stage: MacKeychainStage,
    pub os_status: i32,
    pub reason: MacKeychainReason,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MacKeychainReason {
    MissingDefault,
    AuthenticationFailed,
    PermissionDenied,
    InteractionDenied,
    Cancelled,
    Other,
}

impl MacKeychainReason {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::MissingDefault => "missing_default",
            Self::AuthenticationFailed => "authentication_failed",
            Self::PermissionDenied => "permission_denied",
            Self::InteractionDenied => "interaction_denied",
            Self::Cancelled => "cancelled",
            Self::Other => "other",
        }
    }
}

impl KeyringError {
    pub fn macos_diagnostic(&self) -> Option<MacKeychainDiagnostic> {
        let Self::MacWrite { stage, status } = *self else {
            return None;
        };
        let reason = match status {
            -25307 => MacKeychainReason::MissingDefault,
            -25293 => MacKeychainReason::AuthenticationFailed,
            -61 | -25292 | -25243 | -25244 | -25309 | -25317 | -34018 | -34020 => {
                MacKeychainReason::PermissionDenied
            }
            ERR_SEC_INTERACTION_NOT_ALLOWED | -25315 | -25320 => {
                MacKeychainReason::InteractionDenied
            }
            -128 => MacKeychainReason::Cancelled,
            _ => MacKeychainReason::Other,
        };
        Some(MacKeychainDiagnostic {
            stage,
            os_status: status,
            reason,
        })
    }
}

/// The host keyring interface also allows tests to exercise headless resolution.
pub trait CredentialKeyring {
    fn read(&self, target: &CredentialTarget) -> Result<Option<SecretString>, KeyringError>;

    fn write(&self, target: &CredentialTarget, secret: &SecretString) -> Result<(), KeyringError>;

    fn forget(&self, _target: &CredentialTarget) -> Result<(), KeyringError> {
        Err(KeyringError::Unavailable)
    }
}

#[derive(Default)]
pub struct OsKeyring;

#[cfg(any(target_os = "linux", target_os = "macos"))]
impl OsKeyring {
    fn entry(target: &CredentialTarget) -> Result<keyring::Entry, KeyringError> {
        #[cfg(target_os = "linux")]
        if env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none()
            && !env::var_os("XDG_RUNTIME_DIR")
                .is_some_and(|directory| Path::new(&directory).join("bus").exists())
        {
            return Err(KeyringError::Unavailable);
        }

        keyring::Entry::new(KEYRING_SERVICE, &target.account()).map_err(keyring_access_error)
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
impl CredentialKeyring for OsKeyring {
    fn read(&self, target: &CredentialTarget) -> Result<Option<SecretString>, KeyringError> {
        match Self::entry(target)?.get_password() {
            Ok(value) => Ok(Some(value.into())),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(keyring_access_error(error)),
        }
    }

    #[cfg(target_os = "macos")]
    fn write(&self, target: &CredentialTarget, secret: &SecretString) -> Result<(), KeyringError> {
        use security_framework::os::macos::keychain::{SecKeychain, SecPreferencesDomain};

        let store = SecKeychain::default_for_domain(SecPreferencesDomain::User)
            .map_err(|error| mac_keychain_write_error(MacKeychainStage::Open, error.code()))?;
        save_in_macos_keychain(&store, &target.account(), secret)
    }

    #[cfg(not(target_os = "macos"))]
    fn write(&self, target: &CredentialTarget, secret: &SecretString) -> Result<(), KeyringError> {
        Self::entry(target)?
            .set_password(secret.expose_secret())
            .map_err(keyring_write_error)
    }

    fn forget(&self, target: &CredentialTarget) -> Result<(), KeyringError> {
        match Self::entry(target)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(keyring_access_error(error)),
        }
    }
}

#[cfg(windows)]
impl OsKeyring {
    fn worker_entry(target: &CredentialTarget) -> Result<keyring_core::Entry, KeyringError> {
        use keyring_core::api::CredentialStoreApi as _;

        if target.scope != CredentialScope::Worker {
            return Err(KeyringError::Failed);
        }
        let store = windows_native_keyring_store::Store::new().map_err(|_| KeyringError::Failed)?;
        store
            .build(
                "azami",
                &target.account(),
                Some(&[("persistence", "Local")].into()),
            )
            .map_err(|_| KeyringError::Failed)
    }
}

#[cfg(windows)]
impl CredentialKeyring for OsKeyring {
    fn read(&self, target: &CredentialTarget) -> Result<Option<SecretString>, KeyringError> {
        match Self::worker_entry(target)?.get_password() {
            Ok(value) => Ok(Some(value.into())),
            Err(keyring_core::Error::NoEntry) => Ok(None),
            Err(_) => Err(KeyringError::Failed),
        }
    }

    fn write(&self, target: &CredentialTarget, secret: &SecretString) -> Result<(), KeyringError> {
        Self::worker_entry(target)?
            .set_password(secret.expose_secret())
            .map_err(|_| KeyringError::WriteUnconfirmed)
    }

    fn forget(&self, target: &CredentialTarget) -> Result<(), KeyringError> {
        match Self::worker_entry(target)?.delete_credential() {
            Ok(()) | Err(keyring_core::Error::NoEntry) => Ok(()),
            Err(_) => Err(KeyringError::Failed),
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
impl CredentialKeyring for OsKeyring {
    fn read(&self, _: &CredentialTarget) -> Result<Option<SecretString>, KeyringError> {
        Err(KeyringError::Failed)
    }

    fn write(&self, _: &CredentialTarget, _: &SecretString) -> Result<(), KeyringError> {
        Err(KeyringError::Failed)
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn keyring_access_error(error: keyring::Error) -> KeyringError {
    match error {
        // A host may have a session bus but no accessible Secret Service.
        keyring::Error::NoDefaultStore
        | keyring::Error::NoStorageAccess(_)
        | keyring::Error::PlatformFailure(_) => KeyringError::Unavailable,
        _ => KeyringError::Failed,
    }
}

#[cfg(target_os = "macos")]
const ERR_SEC_ITEM_NOT_FOUND: i32 = -25300;
const ERR_SEC_INTERACTION_NOT_ALLOWED: i32 = -25308;

#[cfg(target_os = "macos")]
fn save_in_macos_keychain(
    store: &security_framework::os::macos::keychain::SecKeychain,
    account: &str,
    secret: &SecretString,
) -> Result<(), KeyringError> {
    use security_framework::item::{ItemClass, ItemSearchOptions, Reference, SearchResult};

    // An update needs the item reference. Reading its old password could
    // require separate authorization before macOS considers the write.
    let item = ItemSearchOptions::new()
        .keychains(std::slice::from_ref(store))
        .class(ItemClass::generic_password())
        .service(KEYRING_SERVICE)
        .account(account)
        .load_refs(true)
        .limit(1)
        .search();
    let bytes = secret.expose_secret().as_bytes();
    match item {
        Ok(mut items) => {
            let Some(SearchResult::Ref(Reference::KeychainItem(mut item))) = items.pop() else {
                return Err(KeyringError::Failed);
            };
            item.set_password(bytes)
                .map_err(|error| mac_keychain_write_error(MacKeychainStage::Update, error.code()))
        }
        Err(error) if error.code() == ERR_SEC_ITEM_NOT_FOUND => store
            .add_generic_password(KEYRING_SERVICE, account, bytes)
            .map_err(|error| mac_keychain_write_error(MacKeychainStage::Add, error.code())),
        Err(error) => Err(mac_keychain_write_error(
            MacKeychainStage::Find,
            error.code(),
        )),
    }
}

#[cfg(target_os = "macos")]
fn mac_keychain_write_error(stage: MacKeychainStage, status: i32) -> KeyringError {
    match (stage, status) {
        // Add runs only after lookup confirms the item is missing. This status
        // specifically refuses the interaction required to create the item.
        (MacKeychainStage::Add, ERR_SEC_INTERACTION_NOT_ALLOWED) => KeyringError::Unavailable,
        _ => KeyringError::MacWrite { stage, status },
    }
}

#[cfg(any(target_os = "linux", all(test, target_os = "macos")))]
fn keyring_write_error(error: keyring::Error) -> KeyringError {
    match error {
        // An error from the native write may arrive after the store applied it.
        // Only entry creation can establish unavailability before writing.
        keyring::Error::NoStorageAccess(_) | keyring::Error::PlatformFailure(_) => {
            KeyringError::WriteUnconfirmed
        }
        _ => KeyringError::Failed,
    }
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn only_creation_denied_for_lack_of_interaction_can_use_the_protected_file() {
    assert!(matches!(
        mac_keychain_write_error(MacKeychainStage::Add, ERR_SEC_INTERACTION_NOT_ALLOWED),
        KeyringError::Unavailable
    ));

    for (stage, status) in [
        (MacKeychainStage::Open, ERR_SEC_INTERACTION_NOT_ALLOWED),
        (MacKeychainStage::Find, ERR_SEC_INTERACTION_NOT_ALLOWED),
        (MacKeychainStage::Update, ERR_SEC_INTERACTION_NOT_ALLOWED),
        (MacKeychainStage::Add, -25299),
    ] {
        assert!(matches!(
            mac_keychain_write_error(stage, status),
            KeyringError::MacWrite { stage: actual_stage, status: actual_status }
                if (actual_stage, actual_status) == (stage, status)
        ));
    }
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn macos_save_updates_only_the_selected_item_in_temporary_keychains() {
    use security_framework::os::macos::keychain::CreateOptions;

    let directory = tempfile::tempdir().unwrap();
    let paths = [
        directory.path().join("selected.keychain"),
        directory.path().join("other.keychain"),
    ];
    let fixture_password = "temporary-keychain-fixture";
    let mut options = CreateOptions::new();
    options.password(fixture_password);
    let mut created = 0;

    let result = (|| -> Result<(), Box<dyn std::error::Error>> {
        let mut store = options.create(&paths[0])?;
        created += 1;
        let mut other = options.create(&paths[1])?;
        created += 1;
        store.unlock(Some(fixture_password))?;
        other.unlock(Some(fixture_password))?;

        let account = "credential-fixture";
        let other_account = "other-account-fixture";
        save_in_macos_keychain(&store, account, &"first-fixture-value".into())?;
        save_in_macos_keychain(&store, other_account, &"other-account-value".into())?;
        save_in_macos_keychain(&other, account, &"other-keychain-value".into())?;
        save_in_macos_keychain(&store, account, &"replacement-fixture-value".into())?;

        for (keychain, account, expected) in [
            (&store, account, "replacement-fixture-value"),
            (&store, other_account, "other-account-value"),
            (&other, account, "other-keychain-value"),
        ] {
            let (password, _) = keychain.find_generic_password(KEYRING_SERVICE, account)?;
            if &*password != expected.as_bytes() {
                return Err("unexpected value in a temporary Keychain".into());
            }
        }
        Ok(())
    })();

    let mut removed = true;
    for path in &paths[..created] {
        removed &= std::process::Command::new("/usr/bin/security")
            .arg("delete-keychain")
            .arg(path)
            .output()
            .is_ok_and(|cleanup| cleanup.status.success());
    }
    assert!(removed, "temporary Keychain cleanup failed");
    result.expect("save and replace only the selected temporary item");
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
mod keyring_error_tests {
    use super::*;

    #[test]
    fn unavailability_before_saving_is_distinct_from_an_unconfirmed_write() {
        assert!(matches!(
            keyring_access_error(keyring::Error::NoDefaultStore),
            KeyringError::Unavailable
        ));
        let denied = || std::io::Error::from(std::io::ErrorKind::PermissionDenied).into();
        assert!(matches!(
            keyring_access_error(keyring::Error::NoStorageAccess(denied())),
            KeyringError::Unavailable
        ));
        for error in [
            keyring::Error::NoStorageAccess(denied()),
            keyring::Error::PlatformFailure(denied()),
        ] {
            assert!(matches!(
                keyring_write_error(error),
                KeyringError::WriteUnconfirmed
            ));
        }
        assert!(matches!(
            keyring_access_error(keyring::Error::Ambiguous(Vec::new())),
            KeyringError::Failed
        ));
    }
}

#[derive(Debug, Error)]
pub enum CredentialError {
    #[error("Protected local state is unavailable on this platform.")]
    ProtectedStorageUnsupported,
    #[error("Set an HTTPS origin or an HTTP origin with a loopback IP literal.")]
    InvalidOrigin,
    #[error("Use a nonempty credential without whitespace or control characters.")]
    InvalidToken,
    #[error("The credential source could not be read. Check standard input.")]
    InputRead,
    #[error("The protected credential directory is unavailable. Check the user data directory.")]
    MissingDirectory,
    #[error(
        "The credential store is unsafe. Use a regular owner-only file in an owner-only directory and enroll again."
    )]
    UnsafeFile,
    #[error(
        "The protected credential file operation failed. Check access to the user data directory."
    )]
    FileOperation,
    #[error("Another registration is using this credential slot.")]
    EnrollmentBusy,
    #[error("The promoted credential would not be selected.")]
    EnrollmentShadowed,
    #[error(transparent)]
    Keyring(#[from] KeyringError),
    #[error(transparent)]
    EnrollmentRejected(#[from] EnrollmentRejected),
}

/// Check support before requesting input or accessing the protected store.
///
/// # Errors
/// Returns the platform refusal if protected storage is unavailable.
pub fn require_protected_storage() -> Result<(), CredentialError> {
    if cfg!(unix) {
        Ok(())
    } else {
        Err(CredentialError::ProtectedStorageUnsupported)
    }
}

/// Enrollment supplies a credential only after the server accepts it.
#[derive(Debug, Error)]
#[error("Enrollment was rejected. The current credential was kept.")]
pub struct EnrollmentRejected;

pub struct CredentialStore<K = OsKeyring> {
    directory: Option<PathBuf>,
    keyring: K,
}

impl CredentialStore<OsKeyring> {
    pub fn from_environment() -> Self {
        #[cfg(windows)]
        return Self::new(
            crate::windows_worker_state_directory().map(|root| root.join("credentials")),
            OsKeyring,
        );
        #[cfg(not(windows))]
        let xdg = env::var_os("XDG_DATA_HOME");
        #[cfg(not(windows))]
        let home = env::var_os("HOME");
        #[cfg(not(windows))]
        Self::new(
            credential_directory(
                xdg.as_deref().map(Path::new),
                home.as_deref().map(Path::new),
            ),
            OsKeyring,
        )
    }
}

/// Select the default store independently of the shared TOML location.
pub fn credential_directory(xdg_data_home: Option<&Path>, home: Option<&Path>) -> Option<PathBuf> {
    let directory = xdg_data_home
        .filter(|path| path.is_absolute())
        .map(Path::to_path_buf)
        .or_else(|| {
            home.filter(|path| path.is_absolute())
                .map(|path| path.join(".local/share"))
        })?;
    Some(directory.join("azami/credentials"))
}

impl<K: CredentialKeyring> CredentialStore<K> {
    pub fn new(directory: Option<PathBuf>, keyring: K) -> Self {
        Self { directory, keyring }
    }

    /// Resolve a Client invocation. Supplying a reader explicitly requests stdin.
    /// Workers ignore Client inputs and read their own platform credential store.
    pub fn resolve(
        &self,
        target: &CredentialTarget,
        stdin: Option<&mut dyn Read>,
        environment: Option<OsString>,
        interactive: bool,
    ) -> Result<Option<ResolvedCredential>, CredentialError> {
        if target.scope == CredentialScope::Client {
            if let Some(stdin) = stdin {
                let mut value = Zeroizing::new(String::new());
                stdin
                    .read_to_string(&mut value)
                    .map_err(|_| CredentialError::InputRead)?;
                let value = value.trim_end_matches(['\r', '\n']);
                return resolved(value.into(), CredentialSource::StandardInput).map(Some);
            }
            if let Some(value) = environment {
                let secret = value
                    .into_string()
                    .map_err(|_| CredentialError::InvalidToken)?;
                return resolved(secret.into(), CredentialSource::Environment).map(Some);
            }
            if !interactive {
                return Ok(None);
            }
            require_protected_storage()?;
            match self.keyring.read(target) {
                Ok(Some(secret)) => return resolved(secret, CredentialSource::Keyring).map(Some),
                Ok(None) | Err(KeyringError::Unavailable) => {}
                Err(error) => return Err(error.into()),
            }
        }

        #[cfg(windows)]
        if target.scope == CredentialScope::Worker {
            return self
                .keyring
                .read(target)?
                .map(|secret| resolved(secret, CredentialSource::Keyring))
                .transpose();
        }

        let Some(root) = self.open_directory(false)? else {
            return Ok(None);
        };
        let Some(mut file) = protected_file::open_file(&root, &target.filename())? else {
            return Ok(None);
        };
        let mut value = Zeroizing::new(String::new());
        file.read_to_string(&mut value)
            .map_err(|_| CredentialError::FileOperation)?;
        resolved(value.as_str().into(), CredentialSource::ProtectedFile).map(Some)
    }

    /// Read an existing protected pending record without creating a directory or lock.
    pub fn pending_enrollment(
        &self,
        origin: &str,
    ) -> Result<Option<SecretString>, CredentialError> {
        let target = CredentialTarget::new(origin, CredentialScope::Client)?;
        let name = format!("enrollment-{}", target.filename());
        let Some(root) = self.open_directory(false)? else {
            return Ok(None);
        };
        read_pending(&root, &name)
    }

    /// Lock the protected pending record for an origin. The ordinary resolver never reads it.
    pub fn lock_pending_enrollment(
        &self,
        origin: &str,
    ) -> Result<PendingEnrollmentSlot, CredentialError> {
        let target = CredentialTarget::new(origin, CredentialScope::Client)?;
        let name = format!("enrollment-{}", target.filename());
        let root = self
            .open_directory(true)?
            .ok_or(CredentialError::MissingDirectory)?;
        let lock = protected_file::lock_file(&root, &format!("{name}.lock"))?;
        Ok(PendingEnrollmentSlot {
            root,
            name,
            _lock: lock,
        })
    }

    /// Serialize a manual Keychain operation with registration when a protected slot is usable.
    pub fn lock_manual_operator(
        &self,
        origin: &str,
    ) -> Result<Option<PendingEnrollmentSlot>, CredentialError> {
        match self.lock_pending_enrollment(origin) {
            Ok(slot) => Ok(Some(slot)),
            Err(
                error @ (CredentialError::MissingDirectory
                | CredentialError::FileOperation
                | CredentialError::UnsafeFile),
            ) => {
                let root = match self.open_directory(false) {
                    Ok(Some(root)) => root,
                    Ok(None) | Err(CredentialError::UnsafeFile) => return Ok(None),
                    Err(error) => return Err(error),
                };
                let target = CredentialTarget::new(origin, CredentialScope::Client)?;
                let name = format!("enrollment-{}", target.filename());
                let lock_name = format!("{name}.lock");
                if protected_file::open_file(&root, &lock_name)?.is_some() {
                    let lock = protected_file::lock_file(&root, &lock_name)?;
                    return Ok(Some(PendingEnrollmentSlot {
                        root,
                        name,
                        _lock: lock,
                    }));
                }
                if protected_file::open_file(&root, &name)?.is_some() {
                    return Err(error);
                }
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    /// Check the local save route before Complete without replacing the active bearer.
    /// The staged entry uses a separate account with the same save and selection
    /// rules as the active entry.
    pub fn check_enrollment_promotion(
        &self,
        target: &CredentialTarget,
        secret: &SecretString,
    ) -> Result<(), CredentialError> {
        validate(secret)?;
        #[cfg(windows)]
        {
            if target.scope == CredentialScope::Client {
                return Err(CredentialError::ProtectedStorageUnsupported);
            }
            if let Some(existing) = self.keyring.read(target)? {
                // A replacement must also be able to update the active entry,
                // while the Server still recognizes the existing bearer.
                self.keyring.write(target, &existing)?;
                self.confirm_worker_keyring(target, &existing)?;
            }
            let staged = CredentialTarget {
                pending: true,
                origin: target.origin.clone(),
                scope: target.scope,
            };
            let selected = self
                .keyring
                .write(&staged, secret)
                .map_err(CredentialError::from)
                .and_then(|()| self.confirm_worker_keyring(&staged, secret));
            let removed = self.keyring.forget(&staged);
            selected?;
            removed.map_err(Into::into)
        }
        #[cfg(not(windows))]
        self.check_file_enrollment_promotion(target, secret)
    }

    #[cfg(windows)]
    fn confirm_worker_keyring(
        &self,
        target: &CredentialTarget,
        expected: &SecretString,
    ) -> Result<(), CredentialError> {
        if self
            .resolve(target, None, None, true)?
            .is_some_and(|value| {
                value.source == CredentialSource::Keyring
                    && value.secret.expose_secret() == expected.expose_secret()
            })
        {
            Ok(())
        } else {
            Err(CredentialError::EnrollmentShadowed)
        }
    }

    #[cfg(not(windows))]
    fn check_file_enrollment_promotion(
        &self,
        target: &CredentialTarget,
        secret: &SecretString,
    ) -> Result<(), CredentialError> {
        let root = self
            .open_directory(true)?
            .ok_or(CredentialError::MissingDirectory)?;
        protected_file::open_file(&root, &target.filename())?;
        if target.scope == CredentialScope::Worker {
            return Ok(());
        }

        let existing = match self.keyring.read(target) {
            Ok(existing) => existing,
            Err(KeyringError::Unavailable) => None,
            Err(error) => return Err(error.into()),
        };
        if let Some(existing) = existing {
            // Check that the existing item permits an update while keeping its bearer.
            return self.keyring.write(target, &existing).map_err(Into::into);
        }
        let staged = CredentialTarget {
            origin: target.origin.clone(),
            scope: target.scope,
            pending: true,
        };
        let source = self.save(&staged, secret)?;
        let selected = self.resolve(&staged, None, None, true);
        match source {
            CredentialSource::Keyring => self.keyring.forget(&staged)?,
            CredentialSource::ProtectedFile => {
                self.forget_file(&staged, None)?;
            }
            _ => return Err(CredentialError::EnrollmentShadowed),
        }
        if !selected?.is_some_and(|selected| {
            selected.source == source && selected.secret.expose_secret() == secret.expose_secret()
        }) {
            return Err(CredentialError::EnrollmentShadowed);
        }
        if source == CredentialSource::ProtectedFile {
            match self.keyring.read(target) {
                Ok(None) => {}
                Err(KeyringError::Unavailable) if cfg!(not(target_os = "macos")) => {}
                Ok(Some(_)) => return Err(CredentialError::EnrollmentShadowed),
                Err(error) => return Err(error.into()),
            }
        }
        Ok(())
    }

    /// Save a server-approved credential. Rejected enrollment never opens a store.
    pub fn save_enrollment(
        &self,
        target: &CredentialTarget,
        enrollment: Result<SecretString, EnrollmentRejected>,
    ) -> Result<CredentialSource, CredentialError> {
        self.save(target, &enrollment?)
    }

    /// Save an explicitly supplied Client credential for the canonical origin.
    pub fn save_client(
        &self,
        origin: &str,
        secret: SecretString,
    ) -> Result<ClientCredentialSave, CredentialError> {
        let target = CredentialTarget::new(origin, CredentialScope::Client)?;
        let source = self.save(&target, &secret)?;
        let protected_file_cleanup = (source == CredentialSource::Keyring).then(|| {
            self.forget_file(&target, Some(&secret))
                .unwrap_or(RemovalStatus::Unconfirmed)
        });
        Ok(ClientCredentialSave {
            source,
            protected_file_cleanup,
        })
    }

    /// Forget both stored forms of the Client credential without reading its value.
    pub fn forget_client(&self, origin: &str) -> Result<CredentialRemoval, CredentialError> {
        require_protected_storage()?;
        let target = CredentialTarget::new(origin, CredentialScope::Client)?;
        let keyring = self.keyring.forget(&target);
        let protected_file = self
            .forget_file(&target, None)
            .unwrap_or(RemovalStatus::Unconfirmed);
        Ok(CredentialRemoval {
            keyring: RemovalStatus::from_result(keyring),
            protected_file,
        })
    }

    fn forget_file(
        &self,
        target: &CredentialTarget,
        saved_keyring_secret: Option<&SecretString>,
    ) -> Result<RemovalStatus, CredentialError> {
        if self.directory.is_none() {
            return Err(CredentialError::MissingDirectory);
        }
        let Some(root) = self.open_directory(false)? else {
            return Ok(RemovalStatus::Cleared);
        };
        let name = target.filename();
        if protected_file::open_file(&root, &name)?.is_none() {
            return Ok(RemovalStatus::Cleared);
        }
        if let Some(expected) = saved_keyring_secret {
            let selected = self.resolve(target, None, None, true)?;
            if !selected.is_some_and(|selected| {
                selected.source == CredentialSource::Keyring
                    && selected.secret.expose_secret() == expected.expose_secret()
            }) {
                return Ok(RemovalStatus::Unconfirmed);
            }
        }
        protected_file::remove_file(&root, &name)?;
        Ok(RemovalStatus::Cleared)
    }

    fn save(
        &self,
        target: &CredentialTarget,
        secret: &SecretString,
    ) -> Result<CredentialSource, CredentialError> {
        #[cfg(windows)]
        if target.scope == CredentialScope::Worker {
            validate(secret)?;
            self.keyring.write(target, secret)?;
            return Ok(CredentialSource::Keyring);
        }

        require_protected_storage()?;
        validate(secret)?;
        if target.scope == CredentialScope::Client {
            match self.keyring.write(target, secret) {
                Ok(()) => return Ok(CredentialSource::Keyring),
                Err(KeyringError::Unavailable) => {}
                Err(error) => return Err(error.into()),
            }
        }

        let root = self
            .open_directory(true)?
            .ok_or(CredentialError::MissingDirectory)?;
        protected_file::write_file(&root, &target.filename(), secret.expose_secret().as_bytes())?;
        Ok(CredentialSource::ProtectedFile)
    }

    fn open_directory(
        &self,
        create: bool,
    ) -> Result<Option<protected_file::Directory>, CredentialError> {
        #[cfg(not(windows))]
        require_protected_storage()?;
        self.directory.as_deref().map_or(Ok(None), |path| {
            protected_file::open_directory(path, create)
        })
    }
}

/// Owner-only registration state serialized with the existing credential file primitive.
pub struct PendingEnrollmentSlot {
    root: protected_file::Directory,
    name: String,
    _lock: File,
}

impl PendingEnrollmentSlot {
    pub fn load(&self) -> Result<Option<SecretString>, CredentialError> {
        read_pending(&self.root, &self.name)
    }

    pub fn save(&self, record: &SecretString) -> Result<(), CredentialError> {
        protected_file::write_file(&self.root, &self.name, record.expose_secret().as_bytes())
    }

    pub fn clear(&self) -> Result<(), CredentialError> {
        if protected_file::remove_file(&self.root, &self.name)? {
            Ok(())
        } else {
            Err(CredentialError::FileOperation)
        }
    }
}

fn read_pending(
    root: &protected_file::Directory,
    name: &str,
) -> Result<Option<SecretString>, CredentialError> {
    let Some(mut file) = protected_file::open_file(root, name)? else {
        return Ok(None);
    };
    let mut value = Zeroizing::new(String::new());
    file.read_to_string(&mut value)
        .map_err(|_| CredentialError::FileOperation)?;
    Ok(Some(value.as_str().into()))
}

fn resolved(
    secret: SecretString,
    source: CredentialSource,
) -> Result<ResolvedCredential, CredentialError> {
    validate(&secret)?;
    Ok(ResolvedCredential { source, secret })
}

fn validate(secret: &SecretString) -> Result<(), CredentialError> {
    let bytes = secret.expose_secret().as_bytes();
    if bytes.is_empty() || !bytes.iter().all(u8::is_ascii_graphic) {
        return Err(CredentialError::InvalidToken);
    }
    Ok(())
}
