//! Owner-only files shared by credential and Worker trust storage.

use std::{
    fs::{self, DirBuilder, File},
    io::Write as _,
    os::unix::fs::DirBuilderExt as _,
    path::Path,
};

use rustix::{
    fd::OwnedFd,
    fs::{self as unix, AtFlags, FileType, Mode, OFlags},
    io::Errno,
    process::{Uid, geteuid},
};

use crate::CredentialError;

const OWNER_DIRECTORY: Mode = Mode::from_bits_truncate(0o700);
const OWNER_FILE: Mode = Mode::from_bits_truncate(0o600);

pub(crate) fn open_directory(
    path: &Path,
    create: bool,
) -> Result<Option<OwnedFd>, CredentialError> {
    if create {
        let parent = path.parent().ok_or(CredentialError::MissingDirectory)?;
        fs::create_dir_all(parent).map_err(|_| CredentialError::FileOperation)?;
        match DirBuilder::new().mode(0o700).create(path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(_) => return Err(CredentialError::FileOperation),
        }
    }

    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let directory = match unix::open(path, flags, Mode::empty()) {
        Ok(directory) => directory,
        Err(Errno::NOENT) => return Ok(None),
        Err(Errno::LOOP | Errno::NOTDIR) => return Err(CredentialError::UnsafeFile),
        Err(_) => return Err(CredentialError::FileOperation),
    };
    check_owner(&directory, FileType::Directory, OWNER_DIRECTORY, geteuid())?;
    Ok(Some(directory))
}

fn check_owner(
    file: &OwnedFd,
    file_type: FileType,
    allowed: Mode,
    owner: Uid,
) -> Result<(), CredentialError> {
    let stat = unix::fstat(file).map_err(|_| CredentialError::FileOperation)?;
    let kind = FileType::from_raw_mode(stat.st_mode);
    let mode = Mode::from_raw_mode(stat.st_mode);
    if kind != file_type || stat.st_uid != owner.as_raw() || !mode.difference(allowed).is_empty() {
        return Err(CredentialError::UnsafeFile);
    }
    Ok(())
}

pub(crate) fn open_file(root: &OwnedFd, name: &str) -> Result<Option<OwnedFd>, CredentialError> {
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let file = match unix::openat(root, name, flags, Mode::empty()) {
        Ok(file) => file,
        Err(Errno::NOENT) => return Ok(None),
        Err(Errno::LOOP) => return Err(CredentialError::UnsafeFile),
        Err(_) => return Err(CredentialError::FileOperation),
    };
    check_owner(&file, FileType::RegularFile, OWNER_FILE, geteuid())?;
    Ok(Some(file))
}

pub(crate) fn lock_file(root: &OwnedFd, name: &str) -> Result<File, CredentialError> {
    if let Some(fd) = open_file(root, name)? {
        return lock(fd);
    }
    let flags =
        OFlags::RDWR | OFlags::CREATE | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK;
    let fd =
        unix::openat(root, name, flags, OWNER_FILE).map_err(|_| CredentialError::FileOperation)?;
    check_owner(&fd, FileType::RegularFile, OWNER_FILE, geteuid())?;
    lock(fd)
}

fn lock(fd: OwnedFd) -> Result<File, CredentialError> {
    let lock = File::from(fd);
    lock.try_lock().map_err(|error| match error {
        std::fs::TryLockError::WouldBlock => CredentialError::EnrollmentBusy,
        std::fs::TryLockError::Error(_) => CredentialError::FileOperation,
    })?;
    Ok(lock)
}

pub(crate) fn write_file(
    root: &OwnedFd,
    name: &str,
    contents: &[u8],
) -> Result<(), CredentialError> {
    // Refuse to silently overwrite an existing file that fails policy checks.
    open_file(root, name)?;
    let mut random = [0; 16];
    getrandom::fill(&mut random).map_err(|_| CredentialError::FileOperation)?;
    let temporary = format!(".credential-{:032x}", u128::from_ne_bytes(random));
    let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let fd = unix::openat(root, temporary.as_str(), flags, OWNER_FILE)
        .map_err(|_| CredentialError::FileOperation)?;
    let mut file = File::from(fd);
    let mut install = || -> std::io::Result<()> {
        unix::fchmod(&file, OWNER_FILE)?;
        file.write_all(contents)?;
        file.sync_all()?;
        unix::renameat(root, temporary.as_str(), root, name)?;
        Ok(())
    };
    if install().is_err() {
        let _ = unix::unlinkat(root, temporary.as_str(), AtFlags::empty());
        return Err(CredentialError::FileOperation);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::{PermissionsExt as _, symlink};

    use super::*;
    use crate::{load_worker_trust, save_worker_trust};

    #[test]
    fn worker_trust_refuses_an_unsafe_replacement_symlinks_and_owner_mismatch() {
        let scratch = tempfile::tempdir().unwrap();
        let directory = scratch.path().join("worker-trust");
        let path = directory.join("fixture.pem");
        let original = b"fixture CA";
        save_worker_trust(&path, original).unwrap();
        assert_eq!(
            load_worker_trust(&path).unwrap().as_deref(),
            Some(original.as_slice())
        );
        assert_eq!(
            fs::metadata(&directory).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );

        let root = open_directory(&directory, false).unwrap().unwrap();
        let file = open_file(&root, "fixture.pem").unwrap().unwrap();
        // Exercise the actual ownership check with a different expected UID without chown.
        let other_owner = Uid::from_raw(geteuid().as_raw() ^ 1);
        assert!(matches!(
            check_owner(&file, FileType::RegularFile, OWNER_FILE, other_owner),
            Err(CredentialError::UnsafeFile)
        ));
        assert!(matches!(
            check_owner(&root, FileType::Directory, OWNER_DIRECTORY, other_owner),
            Err(CredentialError::UnsafeFile)
        ));

        let rejected = || {
            assert!(matches!(
                load_worker_trust(&path),
                Err(CredentialError::UnsafeFile)
            ));
            assert!(matches!(
                save_worker_trust(&path, original),
                Err(CredentialError::UnsafeFile)
            ));
        };

        let outside = scratch.path().join("outside.pem");
        fs::rename(&path, &outside).unwrap();
        fs::write(&path, b"replacement").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o666)).unwrap();
        rejected();
        assert_eq!(fs::read(&path).unwrap(), b"replacement");

        fs::remove_file(&path).unwrap();
        symlink(&outside, &path).unwrap();
        rejected();
        assert_eq!(fs::read(&outside).unwrap(), original);

        let moved = scratch.path().join("moved");
        fs::rename(&directory, &moved).unwrap();
        symlink(&moved, &directory).unwrap();
        rejected();
    }
}
