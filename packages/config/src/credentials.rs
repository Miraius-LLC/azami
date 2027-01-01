//! Choose scoped credentials and keep the stored value outside shared configuration.

use std::{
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
use std::{env, marker::PhantomData};

use crate::{protected_file, schema::parse_origin};

/// Retired Client environment input, checked by credential-resolving commands.
pub const CLIENT_TOKEN_ENV: &str = "AZAMI_TOKEN";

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

    pub fn account(&self) -> String {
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
    Keyring,
    ProtectedFile,
}

impl CredentialSource {
    pub const fn as_str(self) -> &'static str {
        match self {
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

#[cfg(windows)]
impl OsKeyring {
    fn native_entry(target: &CredentialTarget) -> Result<keyring_core::Entry, KeyringError> {
        use keyring_core::api::CredentialStoreApi as _;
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
        match Self::native_entry(target)?.get_password() {
            Ok(value) => Ok(Some(value.into())),
            Err(keyring_core::Error::NoEntry) => Ok(None),
            Err(_) => Err(KeyringError::Failed),
        }
    }

    fn write(&self, target: &CredentialTarget, secret: &SecretString) -> Result<(), KeyringError> {
        Self::native_entry(target)?
            .set_password(secret.expose_secret())
            .map_err(|_| KeyringError::WriteUnconfirmed)
    }

    fn forget(&self, target: &CredentialTarget) -> Result<(), KeyringError> {
        match Self::native_entry(target)?.delete_credential() {
            Ok(()) | Err(keyring_core::Error::NoEntry) => Ok(()),
            Err(_) => Err(KeyringError::Failed),
        }
    }
}

#[cfg(not(windows))]
impl CredentialKeyring for OsKeyring {
    fn read(&self, _: &CredentialTarget) -> Result<Option<SecretString>, KeyringError> {
        Err(KeyringError::Unavailable)
    }

    fn write(&self, _: &CredentialTarget, _: &SecretString) -> Result<(), KeyringError> {
        Err(KeyringError::Unavailable)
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
    #[cfg(windows)]
    keyring: K,
    #[cfg(not(windows))]
    _keyring: PhantomData<K>,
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
        #[cfg(windows)]
        return Self { directory, keyring };
        #[cfg(not(windows))]
        {
            let _ = keyring;
            Self {
                directory,
                _keyring: PhantomData,
            }
        }
    }

    /// Resolve a saved credential for its exact origin and scope.
    pub fn resolve(
        &self,
        target: &CredentialTarget,
    ) -> Result<Option<ResolvedCredential>, CredentialError> {
        #[cfg(windows)]
        {
            self.keyring
                .read(target)?
                .map(|secret| resolved(secret, CredentialSource::Keyring))
                .transpose()
        }

        #[cfg(not(windows))]
        {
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
            if let Some(existing) = self.keyring.read(target)? {
                // A replacement must also be able to update the active entry,
                // while the Server still recognizes the existing bearer.
                self.keyring.write(target, &existing)?;
                self.confirm_native_keyring(target, &existing)?;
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
                .and_then(|()| self.confirm_native_keyring(&staged, secret));
            let removed = self.keyring.forget(&staged);
            selected?;
            removed.map_err(Into::into)
        }
        #[cfg(not(windows))]
        {
            let root = self
                .open_directory(true)?
                .ok_or(CredentialError::MissingDirectory)?;
            protected_file::open_file(&root, &target.filename())?;
            Ok(())
        }
    }

    #[cfg(windows)]
    fn confirm_native_keyring(
        &self,
        target: &CredentialTarget,
        expected: &SecretString,
    ) -> Result<(), CredentialError> {
        if self.resolve(target)?.is_some_and(|value| {
            value.source == CredentialSource::Keyring
                && value.secret.expose_secret() == expected.expose_secret()
        }) {
            Ok(())
        } else {
            Err(CredentialError::EnrollmentShadowed)
        }
    }

    /// Save a server-approved credential. Rejected enrollment never opens a store.
    pub fn save_enrollment(
        &self,
        target: &CredentialTarget,
        enrollment: Result<SecretString, EnrollmentRejected>,
    ) -> Result<CredentialSource, CredentialError> {
        let secret = enrollment?;
        #[cfg(windows)]
        {
            validate(&secret)?;
            self.keyring.write(target, &secret)?;
            Ok(CredentialSource::Keyring)
        }
        #[cfg(not(windows))]
        self.save(target, &secret)
    }

    /// Remove the active Worker credential for this origin from its platform store.
    ///
    /// # Errors
    /// Returns an error if the origin is invalid or the store cannot confirm removal.
    pub fn forget_worker(&self, origin: &str) -> Result<(), CredentialError> {
        let target = CredentialTarget::new(origin, CredentialScope::Worker)?;
        #[cfg(windows)]
        self.keyring.forget(&target)?;
        #[cfg(not(windows))]
        {
            require_protected_storage()?;
            self.forget_file(&target)?;
        }
        Ok(())
    }

    #[cfg(not(windows))]
    fn forget_file(&self, target: &CredentialTarget) -> Result<(), CredentialError> {
        if self.directory.is_none() {
            return Err(CredentialError::MissingDirectory);
        }
        let Some(root) = self.open_directory(false)? else {
            return Ok(());
        };
        let name = target.filename();
        if protected_file::open_file(&root, &name)?.is_none() {
            return Ok(());
        }
        protected_file::remove_file(&root, &name)?;
        Ok(())
    }

    #[cfg(not(windows))]
    fn save(
        &self,
        target: &CredentialTarget,
        secret: &SecretString,
    ) -> Result<CredentialSource, CredentialError> {
        require_protected_storage()?;
        validate(secret)?;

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
