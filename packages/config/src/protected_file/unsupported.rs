use std::{fs::File, path::Path};

use crate::CredentialError;

pub(crate) struct Directory {
    _private: (),
}

pub(crate) fn open_directory(_: &Path, _: bool) -> Result<Option<Directory>, CredentialError> {
    Err(CredentialError::ProtectedStorageUnsupported)
}

pub(crate) fn open_file(_: &Directory, _: &str) -> Result<Option<File>, CredentialError> {
    Err(CredentialError::ProtectedStorageUnsupported)
}

pub(crate) fn lock_file(_: &Directory, _: &str) -> Result<File, CredentialError> {
    Err(CredentialError::ProtectedStorageUnsupported)
}

pub(crate) fn write_file(_: &Directory, _: &str, _: &[u8]) -> Result<(), CredentialError> {
    Err(CredentialError::ProtectedStorageUnsupported)
}

pub(crate) fn remove_file(_: &Directory, _: &str) -> Result<bool, CredentialError> {
    Err(CredentialError::ProtectedStorageUnsupported)
}
