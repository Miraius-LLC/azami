//! Protected local files for the Windows login Worker.

use std::{fs::File, io::Read as _, path::PathBuf};

use crate::{CredentialError, protected_file, windows_worker_state_directory};

/// Files owned by the current user's Windows Worker login service.
pub struct WindowsWorkerServiceState {
    path: PathBuf,
    root: protected_file::Directory,
}

impl WindowsWorkerServiceState {
    /// Open the service directory, optionally creating it for installation.
    pub fn open(create: bool) -> Result<Option<Self>, CredentialError> {
        let path = windows_worker_state_directory()
            .ok_or(CredentialError::MissingDirectory)?
            .join("service");
        Ok(protected_file::open_directory(&path, create)?.map(|root| Self { path, root }))
    }

    /// Serialize service changes across logons.
    pub fn lock_changes(&self) -> Result<File, CredentialError> {
        protected_file::lock_file(&self.root, "changes.lock")
    }

    /// Permit one running login Worker for this profile.
    pub fn lock_instance(&self) -> Result<File, CredentialError> {
        protected_file::lock_file(&self.root, "instance.lock")
    }

    /// Read the saved registration from the protected profile.
    pub fn registration(&self) -> Result<Option<Vec<u8>>, CredentialError> {
        let Some(file) = protected_file::open_file(&self.root, "registration.json")? else {
            return Ok(None);
        };
        let mut bytes = Vec::new();
        file.take(65537)
            .read_to_end(&mut bytes)
            .map_err(|_| CredentialError::FileOperation)?;
        if bytes.len() > 65536 {
            return Err(CredentialError::UnsafeFile);
        }
        Ok(Some(bytes))
    }

    /// Save the settings before requesting registration.
    pub fn save_registration(&self, bytes: &[u8]) -> Result<(), CredentialError> {
        protected_file::write_file(&self.root, "registration.json", bytes)
    }

    /// Remove the saved settings after deleting the login task.
    pub fn clear_registration(&self) -> Result<(), CredentialError> {
        protected_file::remove_file(&self.root, "registration.json").map(|_| ())
    }

    /// Open the protected Worker diagnostics log for appending.
    pub fn open_log(&self) -> Result<File, CredentialError> {
        protected_file::append_file(&self.root, "worker.log")
    }

    /// Return the local diagnostics path for status output.
    pub fn log_path(&self) -> PathBuf {
        self.path.join("worker.log")
    }
}
