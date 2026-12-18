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

/// Read a provisioned CA through the same owner-only file store as credentials.
#[cfg(unix)]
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
#[cfg(not(unix))]
pub fn load_worker_trust(
    path: &std::path::Path,
) -> Result<Option<Vec<u8>>, crate::CredentialError> {
    confirm_trust_slot_absent(path)?;
    Ok(None)
}

#[cfg(any(not(unix), test))]
fn confirm_trust_slot_absent(path: &std::path::Path) -> Result<(), crate::CredentialError> {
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
    assert!(confirm_trust_slot_absent(&slot).is_ok());
    let directory = slot.parent().unwrap();
    fs::create_dir(directory).unwrap();
    assert!(confirm_trust_slot_absent(&slot).is_ok());
    fs::write(&slot, b"existing").unwrap();
    assert!(matches!(
        confirm_trust_slot_absent(&slot),
        Err(crate::CredentialError::ProtectedStorageUnsupported)
    ));
    assert!(confirm_trust_slot_absent(&slot.join("not-a-directory")).is_err());
    #[cfg(unix)]
    {
        fs::remove_file(&slot).unwrap();
        std::os::unix::fs::symlink(directory.join("missing.pem"), &slot).unwrap();
        assert!(confirm_trust_slot_absent(&slot).is_err());
    }
}

/// Atomically save the CA for an origin in the owner-only Worker trust directory.
pub fn save_worker_trust(path: &std::path::Path, pem: &[u8]) -> Result<(), crate::CredentialError> {
    crate::require_protected_storage()?;
    let (directory, name) = trust_slot(path)?;
    let root = crate::protected_file::open_directory(directory, true)?
        .ok_or(crate::CredentialError::MissingDirectory)?;
    crate::protected_file::write_file(&root, name, pem)
}

fn trust_slot(path: &std::path::Path) -> Result<(&std::path::Path, &str), crate::CredentialError> {
    path.parent()
        .zip(path.file_name().and_then(std::ffi::OsStr::to_str))
        .ok_or(crate::CredentialError::MissingDirectory)
}

/// Read the non-secret server origin selected by the last successful Worker enrollment.
pub fn load_worker_origin(path: &std::path::Path) -> std::io::Result<String> {
    use std::io::{Error, ErrorKind, Read as _};

    let mut value = String::new();
    std::fs::File::open(path)?
        .take(4_097)
        .read_to_string(&mut value)?;
    canonical_worker_origin(value.trim_end_matches('\n'))
        .filter(|_| value.len() <= 4_096)
        .ok_or_else(|| Error::new(ErrorKind::InvalidData, "Invalid saved Worker origin"))
}

/// Remember the selected origin atomically. Credential material belongs to CredentialStore.
pub fn save_worker_origin(path: &std::path::Path, origin: &str) -> std::io::Result<()> {
    use std::io::{Error, ErrorKind};

    let origin = canonical_worker_origin(origin)
        .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "Invalid Worker origin"))?;
    super::write_config_atomically(path, format!("{origin}\n").as_bytes(), None, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::load_worker_deployment;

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
