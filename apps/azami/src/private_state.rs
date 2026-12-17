//! Verified local CLI state directories and private files.

use std::{
    env, io,
    os::fd::OwnedFd,
    path::{Component, Path, PathBuf},
};

use rustix::{
    fs::{self, AtFlags, FileType, Mode, OFlags, Stat},
    io::Errno,
    process::geteuid,
};

pub(super) fn state_home() -> Option<PathBuf> {
    env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .map(|home| home.join(".local/state"))
        })
}

pub(super) fn writable_stdout() -> io::Result<()> {
    // Rust's shared stdout can treat EBADF as a successful discard.
    if fs::fcntl_getfl(io::stdout())? & OFlags::ACCMODE == OFlags::RDONLY {
        return Err(io::Error::other("stdout is read-only"));
    }
    Ok(())
}

pub(super) const FILE_FLAGS: OFlags = OFlags::NOFOLLOW
    .union(OFlags::NONBLOCK)
    .union(OFlags::CLOEXEC);

pub(super) fn open_directory(state_home: &Path, subdirectory: &str) -> io::Result<OwnedFd> {
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let mut components = state_home.components();
    if components.next() != Some(Component::RootDir) {
        return Err(Errno::INVAL.into());
    }
    let mut directory = fs::open("/", flags, Mode::empty())?;
    check_directory(&directory, false)?;
    // Resolve each child relative to a checked descriptor without following symlinks.
    for component in components.chain(
        ["azami", subdirectory]
            .iter()
            .map(|name| Component::Normal(std::ffi::OsStr::new(name))),
    ) {
        let Component::Normal(name) = component else {
            return Err(Errno::INVAL.into());
        };
        directory = match fs::openat(&directory, name, flags, Mode::empty()) {
            Err(Errno::NOENT) => {
                match fs::mkdirat(&directory, name, Mode::RWXU) {
                    Ok(()) | Err(Errno::EXIST) => {}
                    Err(error) => return Err(error.into()),
                }
                fs::openat(&directory, name, flags, Mode::empty())?
            }
            result => result?,
        };
        check_directory(&directory, false)?;
    }
    check_directory(&directory, true)?;
    Ok(directory)
}

pub(super) fn check_directory(directory: &OwnedFd, private: bool) -> io::Result<()> {
    let stat = fs::fstat(directory)?;
    let owned = stat.st_uid == geteuid().as_raw();
    let mode = Mode::from_raw_mode(stat.st_mode);
    // A root-owned sticky ancestor protects entries owned by root or this user.
    let trusted = if private {
        owned && mode.bits() & 0o077 == 0
    } else {
        (owned || stat.st_uid == 0)
            && (mode.bits() & 0o022 == 0 || stat.st_uid == 0 && mode.contains(Mode::SVTX))
    };
    if !trusted {
        return Err(Errno::ACCESS.into());
    }
    Ok(())
}

pub(super) fn check_private_file(stat: &Stat) -> io::Result<()> {
    if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile
        || stat.st_uid != geteuid().as_raw()
        || stat.st_mode & 0o077 != 0
    {
        return Err(Errno::ACCESS.into());
    }
    Ok(())
}

pub(super) fn check_file(directory: &OwnedFd, name: &str) -> io::Result<bool> {
    match fs::statat(directory, name, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(stat) => {
            check_private_file(&stat)?;
            Ok(true)
        }
        Err(Errno::NOENT) => Ok(false),
        Err(error) => Err(error.into()),
    }
}
