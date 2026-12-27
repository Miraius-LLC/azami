//! Protected Worker service files and the planned restart boundary.

use std::{fs, io::Write as _, os::unix::fs::MetadataExt as _, path::Path};

use azami_cli::ServiceFailure as Error;

pub(super) const OWNED_RESTART_REQUEST: &str = "owned-restart-request";

pub(super) async fn stop(
    state: &Path,
    uid: u32,
    pid: Option<u32>,
    stop: impl AsyncFnOnce() -> Result<(), Error>,
) -> Result<(), Error> {
    if let Some(pid) = pid {
        let _ = write_request(state, uid, pid);
    }
    stop().await
}

fn write_request(state: &Path, uid: u32, pid: u32) -> Result<(), Error> {
    let (birth, _) =
        azami_plugin::unix_process::process_stamp(pid, uid).ok_or(Error::OperationFailed)?;
    let recovery = state.join("recovery");
    directory(state, uid, true)?;
    directory(&recovery, uid, true)?;
    let issued = azami_client::suspend_aware_now().ok_or(Error::OperationFailed)?;
    atomic_write(
        &recovery.join(OWNED_RESTART_REQUEST),
        &serde_json::to_vec(&(issued.as_secs(), pid, birth)).map_err(|_| Error::OperationFailed)?,
    )
}

pub(super) fn safe_path(
    path: &Path,
    uid: u32,
    directory: bool,
    private: bool,
) -> Result<bool, Error> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(_) => return Err(Error::OperationFailed),
    };
    if metadata.file_type().is_symlink()
        || metadata.is_dir() != directory
        || (!directory && (!metadata.is_file() || metadata.nlink() != 1))
        || metadata.uid() != uid
    {
        return Err(Error::DefinitionConflict);
    }
    use rustix::fs::{Mode, OFlags, open};
    let private_group = || {
        open(
            path,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .ok()
        .and_then(|fd| azami_config::private_group_dir(fd, uid))
        .is_some()
    };
    if metadata.mode() & if private { 0o077 } else { 0o022 } != 0
        && !(directory && !private && private_group())
    {
        return Err(if directory {
            let path = format!("{path:?}");
            if private {
                Error::DirectoryNotPrivate { path }
            } else {
                Error::DirectoryWritable { path }
            }
        } else {
            Error::DefinitionConflict
        });
    }
    Ok(true)
}

pub(super) fn directory(path: &Path, uid: u32, private: bool) -> Result<(), Error> {
    if safe_path(path, uid, true, private)? {
        return Ok(());
    }
    let parent = path.parent().ok_or(Error::ConfigurationInvalid)?;
    directory(parent, uid, false)?;
    use std::os::unix::fs::DirBuilderExt;
    fs::DirBuilder::new()
        .mode(0o700)
        .create(path)
        .map_err(|_| Error::OperationFailed)
}

pub(super) fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    let mut file =
        tempfile::NamedTempFile::new_in(path.parent().ok_or(Error::ConfigurationInvalid)?)
            .map_err(|_| Error::OperationFailed)?;
    file.write_all(bytes)
        .and_then(|()| file.as_file().sync_all())
        .map_err(|_| Error::OperationFailed)?;
    file.persist(path).map_err(|_| Error::OperationFailed)?;
    Ok(())
}
