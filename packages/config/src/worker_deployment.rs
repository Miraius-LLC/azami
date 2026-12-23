//! Worker deployment settings and timing policy for Worker connections and leases.

use std::{num::NonZeroU64, time::Duration};

use serde::Deserialize;

/// Deployment-only overrides for a Node Worker.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkerDeployment {
    pub heartbeat_interval_ms: Option<NonZeroU64>,
    pub reconnect_initial_delay_ms: Option<NonZeroU64>,
    pub reconnect_max_delay_ms: Option<NonZeroU64>,
    pub provider_socket: Option<std::path::PathBuf>,
    pub display_name: Option<toml::Value>,
}

/// Values used by a Worker throughout the lifetime of its connection loop.
#[derive(Clone, Copy, Debug)]
pub struct WorkerTiming {
    pub heartbeat_interval_ms: NonZeroU64,
    pub reconnect_initial_delay: Duration,
    pub reconnect_max_delay: Duration,
}

impl WorkerDeployment {
    /// Apply deployment overrides. An inverted reconnect range is invalid.
    #[must_use]
    pub fn resolve(&self) -> Option<WorkerTiming> {
        let initial = self.reconnect_initial_delay_ms.map_or(100, NonZeroU64::get);
        let maximum = self.reconnect_max_delay_ms.map_or(2_000, NonZeroU64::get);
        (initial <= maximum).then_some(WorkerTiming {
            heartbeat_interval_ms: self
                .heartbeat_interval_ms
                .unwrap_or(NonZeroU64::new(5_000).unwrap()),
            reconnect_initial_delay: Duration::from_millis(initial),
            reconnect_max_delay: Duration::from_millis(maximum),
        })
    }
}

/// Resolve the server deployment's Worker lease window.
#[must_use]
pub fn worker_lease_timeout(value: Option<NonZeroU64>) -> Duration {
    Duration::from_millis(value.map_or(20_000, NonZeroU64::get))
}

/// Validate the exact wire value. An empty string explicitly clears the name.
#[must_use]
pub fn valid_worker_display_name(value: &str) -> bool {
    value.len() <= 128
        && !value.contains([
            '\0', '\r', '\n', '\u{000b}', '\u{000c}', '\u{0085}', '\u{2028}', '\u{2029}',
        ])
}

/// A display-name setting could not be read or validated.
#[derive(Debug, thiserror::Error)]
#[error("Could not read a valid Worker display name")]
pub struct WorkerDisplayNameError;

/// Resolve the name from the selected deployment or the implicit Worker file.
///
/// # Errors
/// Returns a redacted error when the name source is unreadable or invalid.
pub fn worker_display_name(
    deployment: Option<&WorkerDeployment>,
    xdg: Option<&std::path::Path>,
    home: Option<&std::path::Path>,
) -> Result<Option<String>, WorkerDisplayNameError> {
    let value = match deployment {
        Some(deployment) => deployment.display_name.clone(),
        None => load_default_worker_display_name(xdg, home).map_err(|_| WorkerDisplayNameError)?,
    };
    value
        .map(|value| match value {
            toml::Value::String(name) if valid_worker_display_name(&name) => Ok(name),
            _ => Err(WorkerDisplayNameError),
        })
        .transpose()
}

/// Read just the optional display name from an implicit Worker file.
///
/// # Errors
/// Returns an error on a read or TOML syntax failure.
fn load_default_worker_display_name(
    xdg: Option<&std::path::Path>,
    home: Option<&std::path::Path>,
) -> Result<Option<toml::Value>, crate::ConfigError> {
    let Some(path) =
        crate::user_config_path(xdg, home).map(|path| path.with_file_name("worker.toml"))
    else {
        return Ok(None);
    };
    let source = match std::fs::read_to_string(&path) {
        Ok(source) => source,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(crate::ConfigError::Read {
                path,
                kind: error.kind(),
            });
        }
    };
    let mut file: toml::Table = crate::decode(&path, &source)?;
    Ok(file
        .remove("worker")
        .and_then(|mut worker| worker.as_table_mut()?.remove("display_name")))
}

/// Normalize a credential-free server origin before binding Worker enrollment to it.
pub fn canonical_worker_origin(input: &str) -> Option<String> {
    let origin = crate::schema::parse_origin(input).ok()?;
    Some(origin.origin().ascii_serialization())
}

/// Select the provisioned CA path for an exact canonical HTTPS origin.
pub fn worker_trust_path(
    xdg: Option<&std::path::Path>,
    home: Option<&std::path::Path>,
    server: &str,
) -> Option<std::path::PathBuf> {
    use sha2::{Digest as _, Sha256};

    let origin = canonical_worker_origin(server).filter(|origin| origin.starts_with("https://"))?;
    let directory = crate::user_config_path(xdg, home)?.with_file_name("worker-trust");
    let fingerprint = hex::encode(Sha256::digest(origin));
    Some(directory.join(format!("{fingerprint}.pem")))
}

/// Select the protected root for native Windows Worker state.
#[cfg(windows)]
pub fn windows_worker_state_directory() -> Option<std::path::PathBuf> {
    let local = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    local
        .is_absolute()
        .then(|| local.join("azami").join("worker"))
}

/// Select the native protected Windows CA slot for an exact HTTPS origin.
#[cfg(windows)]
pub fn windows_worker_trust_path(server: &str) -> Option<std::path::PathBuf> {
    let root = windows_worker_state_directory()?;
    let slot = worker_trust_path(Some(&root), None, server)?;
    Some(root.join("trust").join(slot.file_name()?))
}

/// Read a provisioned CA through the same owner-only file store as credentials.
#[cfg(any(unix, windows))]
pub fn load_worker_trust(
    path: &std::path::Path,
) -> Result<Option<Vec<u8>>, crate::CredentialError> {
    use std::io::Read as _;

    let (directory, name) = trust_slot(path)?;
    let Some(root) = crate::protected_file::open_directory(directory, false)? else {
        return Ok(None);
    };
    let Some(mut file) = crate::protected_file::open_file(&root, name)? else {
        return Ok(None);
    };
    let mut pem = Vec::new();
    file.read_to_end(&mut pem)
        .map_err(|_| crate::CredentialError::FileOperation)?;
    Ok(Some(pem))
}

/// Report absence without opening a provisioned CA on an unsupported platform.
#[cfg(not(any(unix, windows)))]
pub fn load_worker_trust(
    path: &std::path::Path,
) -> Result<Option<Vec<u8>>, crate::CredentialError> {
    confirm_worker_trust_absent(path)?;
    Ok(None)
}

#[cfg(any(not(unix), test))]
pub fn confirm_worker_trust_absent(path: &std::path::Path) -> Result<(), crate::CredentialError> {
    use std::{fs, io::ErrorKind};

    use crate::CredentialError::ProtectedStorageUnsupported;

    for (depth, entry) in path.ancestors().enumerate() {
        match fs::symlink_metadata(entry) {
            Ok(metadata) if depth != 0 && metadata.is_dir() => {
                #[cfg(windows)]
                {
                    use std::os::windows::fs::MetadataExt as _;
                    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
                    if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                        return Err(ProtectedStorageUnsupported);
                    }
                }
                return Ok(());
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            _ => return Err(ProtectedStorageUnsupported),
        }
    }
    Err(ProtectedStorageUnsupported)
}

#[cfg(test)]
#[test]
fn trust_absence_requires_a_missing_entry_under_a_directory() {
    use std::fs;

    let scratch = tempfile::tempdir().unwrap();
    let slot = scratch.path().join("worker-trust").join("fixture.pem");
    assert!(confirm_worker_trust_absent(&slot).is_ok());
    let directory = slot.parent().unwrap();
    fs::create_dir(directory).unwrap();
    assert!(confirm_worker_trust_absent(&slot).is_ok());
    fs::write(&slot, b"existing").unwrap();
    assert!(matches!(
        confirm_worker_trust_absent(&slot),
        Err(crate::CredentialError::ProtectedStorageUnsupported)
    ));
    assert!(confirm_worker_trust_absent(&slot.join("not-a-directory")).is_err());
    #[cfg(unix)]
    {
        fs::remove_file(&slot).unwrap();
        std::os::unix::fs::symlink(directory.join("missing.pem"), &slot).unwrap();
        assert!(confirm_worker_trust_absent(&slot).is_err());
    }
}

/// Atomically save the CA for an origin in the owner-only Worker trust directory.
pub fn save_worker_trust(path: &std::path::Path, pem: &[u8]) -> Result<(), crate::CredentialError> {
    #[cfg(not(windows))]
    crate::require_protected_storage()?;
    let (directory, name) = trust_slot(path)?;
    let root = crate::protected_file::open_directory(directory, true)?
        .ok_or(crate::CredentialError::MissingDirectory)?;
    #[cfg(windows)]
    let _writer = crate::protected_file::lock_file(&root, "trust.lock")?;
    crate::protected_file::write_file(&root, name, pem)
}

fn trust_slot(path: &std::path::Path) -> Result<(&std::path::Path, &str), crate::CredentialError> {
    path.parent()
        .zip(path.file_name().and_then(std::ffi::OsStr::to_str))
        .ok_or(crate::CredentialError::MissingDirectory)
}

/// Locate the saved Node origin for the account's protected configuration.
#[cfg(windows)]
pub fn worker_origin_path(
    _: Option<&std::path::Path>,
    _: Option<&std::path::Path>,
) -> Option<std::path::PathBuf> {
    windows_worker_state_directory().map(|root| root.join("worker-origin"))
}

/// Locate the saved Node origin for the account's protected configuration.
#[cfg(not(windows))]
pub fn worker_origin_path(
    xdg: Option<&std::path::Path>,
    home: Option<&std::path::Path>,
) -> Option<std::path::PathBuf> {
    crate::user_config_path(xdg, home).map(|path| path.with_file_name("worker-origin"))
}

/// Apply the saved Node origin when no configuration layer supplies a Server.
pub fn apply_saved_worker_origin<'a>(
    settings: &mut crate::ResolvedSettings<'a>,
    path: Option<&'a std::path::Path>,
) -> std::io::Result<()> {
    if settings.server_url.is_none()
        && let Some(path) = path
    {
        match load_worker_origin(path) {
            Ok(origin) => {
                settings.server_url = Some(crate::Resolved {
                    value: origin.parse().map_err(std::io::Error::other)?,
                    origin: crate::Origin::File(crate::FileLayer::User, path),
                });
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// Read the non-secret server origin selected by the last successful Worker enrollment.
pub fn load_worker_origin(path: &std::path::Path) -> std::io::Result<String> {
    use std::io::{Error, ErrorKind, Read as _};

    #[cfg(not(windows))]
    let file = std::fs::File::open(path)?;
    #[cfg(windows)]
    let file = {
        let (directory, name) = trust_slot(path).map_err(Error::other)?;
        let missing = || Error::new(ErrorKind::NotFound, "No saved Worker origin");
        let root = crate::protected_file::open_directory(directory, false)
            .map_err(Error::other)?
            .ok_or_else(missing)?;
        crate::protected_file::open_file(&root, name)
            .map_err(Error::other)?
            .ok_or_else(missing)?
    };
    let mut value = String::new();
    file.take(4_097).read_to_string(&mut value)?;
    canonical_worker_origin(value.trim_end_matches('\n'))
        .filter(|_| value.len() <= 4_096)
        .ok_or_else(|| Error::new(ErrorKind::InvalidData, "Invalid saved Worker origin"))
}

/// Remember the selected origin atomically. Credential material belongs to CredentialStore.
pub fn save_worker_origin(path: &std::path::Path, origin: &str) -> std::io::Result<()> {
    use std::io::{Error, ErrorKind};

    let origin = canonical_worker_origin(origin)
        .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "Invalid Worker origin"))?;
    #[cfg(not(windows))]
    return super::write_config_atomically(path, format!("{origin}\n").as_bytes(), None, None);
    #[cfg(windows)]
    {
        let (directory, name) = trust_slot(path).map_err(Error::other)?;
        let root = crate::protected_file::open_directory(directory, true)
            .map_err(Error::other)?
            .ok_or_else(|| Error::other(crate::CredentialError::MissingDirectory))?;
        crate::protected_file::write_file(&root, name, format!("{origin}\n").as_bytes())
            .map_err(Error::other)
    }
}

/// Clear the saved Node origin after removing the local credential.
pub fn remove_worker_origin(path: &std::path::Path) -> std::io::Result<()> {
    #[cfg(not(windows))]
    match std::fs::remove_file(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
    #[cfg(windows)]
    {
        use std::io::Error;
        let (directory, name) = trust_slot(path).map_err(Error::other)?;
        if let Some(root) =
            crate::protected_file::open_directory(directory, false).map_err(Error::other)?
        {
            crate::protected_file::remove_file(&root, name).map_err(Error::other)?;
        }
        Ok(())
    }
}

/// Check that the Windows origin store is ready before completing enrollment.
#[cfg(windows)]
pub fn prepare_worker_origin(path: &std::path::Path) -> Result<(), crate::CredentialError> {
    let (directory, name) = trust_slot(path)?;
    let root = crate::protected_file::open_directory(directory, true)?
        .ok_or(crate::CredentialError::MissingDirectory)?;
    crate::protected_file::open_file(&root, name)?;
    Ok(())
}

/// Serialize Windows enrollment and origin recovery for this profile.
#[cfg(windows)]
pub fn lock_worker_origin(path: &std::path::Path) -> Result<std::fs::File, crate::CredentialError> {
    let (directory, _) = trust_slot(path)?;
    let root = crate::protected_file::open_directory(directory, true)?
        .ok_or(crate::CredentialError::MissingDirectory)?;
    crate::protected_file::lock_file(&root, "worker-enrollment.lock")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::load_worker_deployment;

    #[test]
    fn display_name_errors_are_separate_from_deployment_validation() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let path = root.join("azami/worker.toml");
        std::fs::create_dir(path.parent().unwrap()).unwrap();
        let implicit = || worker_display_name(None, Some(root), None);

        assert_eq!(implicit().unwrap(), None);
        std::fs::create_dir(&path).unwrap();
        assert!(implicit().is_err());
        std::fs::remove_dir(&path).unwrap();

        for value in [
            "42",
            r#""line\nline""#,
            r#""build\u0000box""#,
            "'unterminated",
        ] {
            std::fs::write(&path, format!("[worker]\ndisplay_name = {value}\n")).unwrap();
            assert!(implicit().is_err(), "{value}");
        }
        for invalid in ["42", r#""build\u0000box""#] {
            std::fs::write(
                &path,
                format!("[worker]\ndisplay_name = {invalid}\nheartbeat_interval_ms = 500\n"),
            )
            .unwrap();
            let deployment = load_worker_deployment(&path).unwrap();
            assert_eq!(
                deployment.resolve().unwrap().heartbeat_interval_ms.get(),
                500
            );
            assert!(worker_display_name(Some(&deployment), Some(root), None).is_err());
        }
        std::fs::write(
            &path,
            "[worker]\ndisplay_name = 'build-box'\nheartbeat_interval_ms = 'bad'\n",
        )
        .unwrap();
        assert!(load_worker_deployment(&path).is_err());
        assert_eq!(implicit().unwrap().as_deref(), Some("build-box"));
        std::fs::write(&path, "[worker]\ndisplay_name = ''\n").unwrap();
        assert_eq!(implicit().unwrap().as_deref(), Some(""));
        assert!(valid_worker_display_name(&"é".repeat(64)));
        assert!(!valid_worker_display_name(&"é".repeat(65)));
        assert!(!valid_worker_display_name("build\0box"));
    }

    #[test]
    fn worker_timing_uses_registered_deployment_values_and_defaults() {
        let defaults = WorkerDeployment::default().resolve().unwrap();
        assert_eq!(defaults.heartbeat_interval_ms.get(), 5_000);
        assert_eq!(defaults.reconnect_initial_delay, Duration::from_millis(100));
        assert_eq!(defaults.reconnect_max_delay, Duration::from_millis(2_000));

        let fixture = tempfile::tempdir().unwrap();
        let file = fixture.path().join("worker.toml");
        std::fs::write(
            &file,
            "[worker]\nheartbeat_interval_ms = 200\nreconnect_initial_delay_ms = 30\nreconnect_max_delay_ms = 80\n",
        )
        .unwrap();
        let timing = load_worker_deployment(&file).unwrap().resolve().unwrap();
        assert_eq!(timing.heartbeat_interval_ms.get(), 200);
        assert_eq!(timing.reconnect_initial_delay, Duration::from_millis(30));
        assert_eq!(timing.reconnect_max_delay, Duration::from_millis(80));
    }
}
