//! Owner-only files shared by credential and Worker trust storage.

use std::{
    fs::{self, DirBuilder, File},
    io::Write as _,
    os::unix::fs::DirBuilderExt as _,
    path::Path,
};

use rustix::{
    fd::{AsFd, OwnedFd},
    fs::{self as unix, AtFlags, FileType, Mode, OFlags},
    io::Errno,
    process::{Uid, geteuid},
};

use crate::CredentialError;

const OWNER_DIRECTORY: Mode = Mode::from_bits_truncate(0o700);
const OWNER_FILE: Mode = Mode::from_bits_truncate(0o600);

pub(crate) struct Directory(OwnedFd);

pub(crate) fn open_directory(
    path: &Path,
    create: bool,
) -> Result<Option<Directory>, CredentialError> {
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
    Ok(Some(Directory(directory)))
}

fn check_owner(
    file: &impl AsFd,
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

pub(crate) fn open_file(root: &Directory, name: &str) -> Result<Option<File>, CredentialError> {
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let file = match unix::openat(&root.0, name, flags, Mode::empty()) {
        Ok(file) => file,
        Err(Errno::NOENT) => return Ok(None),
        Err(Errno::LOOP) => return Err(CredentialError::UnsafeFile),
        Err(_) => return Err(CredentialError::FileOperation),
    };
    check_owner(&file, FileType::RegularFile, OWNER_FILE, geteuid())?;
    Ok(Some(File::from(file)))
}

pub(crate) fn lock_file(root: &Directory, name: &str) -> Result<File, CredentialError> {
    if let Some(file) = open_file(root, name)? {
        return lock(file);
    }
    let flags =
        OFlags::RDWR | OFlags::CREATE | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK;
    let fd = unix::openat(&root.0, name, flags, OWNER_FILE)
        .map_err(|_| CredentialError::FileOperation)?;
    check_owner(&fd, FileType::RegularFile, OWNER_FILE, geteuid())?;
    lock(File::from(fd))
}

fn lock(lock: File) -> Result<File, CredentialError> {
    lock.try_lock().map_err(|error| match error {
        std::fs::TryLockError::WouldBlock => CredentialError::EnrollmentBusy,
        std::fs::TryLockError::Error(_) => CredentialError::FileOperation,
    })?;
    Ok(lock)
}

pub(crate) fn write_file(
    root: &Directory,
    name: &str,
    contents: &[u8],
) -> Result<(), CredentialError> {
    // Refuse to silently overwrite an existing file that fails policy checks.
    open_file(root, name)?;
    install_file(root, name, contents, true).map(|_| ())
}

pub(crate) fn create_file(
    root: &Directory,
    name: &str,
    contents: &[u8],
) -> Result<bool, CredentialError> {
    install_file(root, name, contents, false)
}

fn install_file(
    root: &Directory,
    name: &str,
    contents: &[u8],
    replace: bool,
) -> Result<bool, CredentialError> {
    let mut random = [0; 16];
    getrandom::fill(&mut random).map_err(|_| CredentialError::FileOperation)?;
    let temporary = format!(".credential-{:032x}", u128::from_ne_bytes(random));
    let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let fd = unix::openat(&root.0, temporary.as_str(), flags, OWNER_FILE)
        .map_err(|_| CredentialError::FileOperation)?;
    let mut file = File::from(fd);
    let install = (|| -> std::io::Result<()> {
        unix::fchmod(&file, OWNER_FILE)?;
        file.write_all(contents)?;
        file.sync_all()?;
        if replace {
            unix::renameat(&root.0, temporary.as_str(), &root.0, name)?;
        } else {
            // Publish a complete body under an exclusive name.
            unix::linkat(&root.0, temporary.as_str(), &root.0, name, AtFlags::empty())?;
        }
        Ok(())
    })();
    if !replace || install.is_err() {
        remove_file(root, &temporary)?;
    }
    match install {
        Ok(()) => Ok(true),
        Err(error) if !replace && error.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
        Err(_) => Err(CredentialError::FileOperation),
    }
}

pub(crate) fn remove_file(root: &Directory, name: &str) -> Result<bool, CredentialError> {
    match unix::unlinkat(&root.0, name, AtFlags::empty()) {
        Ok(()) => Ok(true),
        Err(Errno::NOENT) => Ok(false),
        Err(_) => Err(CredentialError::FileOperation),
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::{PermissionsExt as _, symlink};

    use super::*;
    use crate::{load_worker_trust, save_worker_trust};

    #[test]
    fn rejected_reports_with_the_same_command_id_are_isolated_by_origin() {
        let scratch = tempfile::tempdir().unwrap();
        let directory = scratch.path().join("report-retries");
        let save = |origin, body| crate::preserve_report_retry(&directory, origin, "same-id", body);
        let first = save("https://one.example", b"first Result").unwrap();
        let second = save("https://two.example", b"second Result").unwrap();
        assert_ne!(first, second);
        let root = open_directory(&directory, false).unwrap().unwrap();
        let name = first.file_name().unwrap().to_str().unwrap();
        assert!(!create_file(&root, name, b"conflicting body").unwrap());
        assert_eq!(fs::read_dir(&directory).unwrap().count(), 2);
        assert_eq!(fs::read(&first).unwrap(), b"first Result");
        assert_eq!(fs::read(second).unwrap(), b"second Result");
        assert_eq!(
            save("https://ONE.example:443/", b"first Result").unwrap(),
            first
        );
        assert!(save("https://one.example", b"conflicting body").is_err());
    }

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
            check_owner(&root.0, FileType::Directory, OWNER_DIRECTORY, other_owner),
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
