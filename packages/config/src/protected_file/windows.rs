//! Protected per-user files on Windows. Hold directory handles through mutations.

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write as _},
    os::windows::fs::{MetadataExt as _, OpenOptionsExt as _},
    path::{Component, Path, PathBuf, Prefix},
};

use windows_permissions::{
    LocalBox, SecurityDescriptor, Sid,
    constants::{AccessRights, AceType, SeObjectType, SecurityInformation},
    utilities::current_process_sid,
    wrappers::{GetSecurityInfo, SetSecurityInfo},
};

use crate::CredentialError;

const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
const BACKUP_SEMANTICS: u32 = 0x0200_0000;
const REPARSE_POINT: u32 = 0x400;
const LIST_DIRECTORY: u32 = 1;
const READ_CONTROL: u32 = 0x0002_0000;
const SHARE_READ_WRITE: u32 = 3;

pub(crate) struct Directory {
    path: PathBuf,
    owner: LocalBox<Sid>,
    system: LocalBox<Sid>,
    _parents: Vec<File>,
}

fn operation(_: io::Error) -> CredentialError {
    CredentialError::FileOperation
}

fn checked_type(file: &File, directory: bool) -> Result<(), CredentialError> {
    let metadata = file.metadata().map_err(operation)?;
    if metadata.file_attributes() & REPARSE_POINT != 0
        || if directory {
            !metadata.is_dir()
        } else {
            !metadata.is_file()
        }
    {
        return Err(CredentialError::UnsafeFile);
    }
    Ok(())
}

fn directory_options(creating: bool) -> OpenOptions {
    let create_access = if creating {
        (AccessRights::WriteDac | AccessRights::WriteOwner).bits()
    } else {
        0
    };
    let mut options = OpenOptions::new();
    options
        .access_mode(LIST_DIRECTORY | READ_CONTROL | create_access)
        .custom_flags(OPEN_REPARSE_POINT | BACKUP_SEMANTICS)
        .share_mode(SHARE_READ_WRITE);
    options
}

fn private(file: &File, owner: &Sid, system: &Sid) -> Result<(), CredentialError> {
    let security = GetSecurityInfo(
        file,
        SeObjectType::SE_FILE_OBJECT,
        SecurityInformation::Owner | SecurityInformation::Dacl,
    )
    .map_err(operation)?;
    let acl = security.dacl().ok_or(CredentialError::UnsafeFile)?;
    if security.owner() != Some(owner) || acl.len() == 0 {
        return Err(CredentialError::UnsafeFile);
    }
    for index in 0..acl.len() {
        let ace = acl.get_ace(index).ok_or(CredentialError::UnsafeFile)?;
        if ace.ace_type() != AceType::ACCESS_ALLOWED_ACE_TYPE
            || !ace.sid().is_some_and(|sid| sid == owner || sid == system)
        {
            return Err(CredentialError::UnsafeFile);
        }
    }
    Ok(())
}

fn local_disk(path: &Path) -> bool {
    matches!(
        path.components().next(),
        Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
    ) && path.is_absolute()
        && !path
            .components()
            .any(|part| matches!(part, Component::ParentDir))
}

fn verify_volume(path: &Path) -> Result<(), CredentialError> {
    let drive = path
        .ancestors()
        .filter(|ancestor| ancestor.has_root())
        .last()
        .and_then(Path::to_str)
        .ok_or(CredentialError::UnsafeFile)?;
    if winsafe::GetDriveType(Some(drive)) != winsafe::co::DRIVE::FIXED {
        return Err(CredentialError::UnsafeFile);
    }
    let mut filesystem = String::new();
    winsafe::GetVolumeInformation(Some(drive), None, None, None, None, Some(&mut filesystem))
        .map_err(|_| CredentialError::FileOperation)?;
    if filesystem != "NTFS" {
        return Err(CredentialError::UnsafeFile);
    }
    Ok(())
}

fn check_profile_base(file: &File, owner: &Sid, system: &Sid) -> Result<(), CredentialError> {
    let security = GetSecurityInfo(
        file,
        SeObjectType::SE_FILE_OBJECT,
        SecurityInformation::Owner | SecurityInformation::Dacl,
    )
    .map_err(operation)?;
    let administrators: LocalBox<Sid> = "BA".parse().map_err(operation)?;
    let acl = security.dacl().ok_or(CredentialError::UnsafeFile)?;
    // Directory additions, deletions, attributes, ACL and ownership can
    // change the meaning of a protected path beneath this profile location.
    let mutate = AccessRights::GenericWrite
        | AccessRights::GenericAll
        | AccessRights::Delete
        | AccessRights::WriteDac
        | AccessRights::WriteOwner
        | AccessRights::Bit1
        | AccessRights::Bit2
        | AccessRights::Bit4
        | AccessRights::Bit6
        | AccessRights::Bit8;
    if security.owner() != Some(owner) {
        return Err(CredentialError::UnsafeFile);
    }
    for index in 0..acl.len() {
        let ace = acl.get_ace(index).ok_or(CredentialError::UnsafeFile)?;
        match ace.ace_type() {
            AceType::ACCESS_DENIED_ACE_TYPE => {}
            AceType::ACCESS_ALLOWED_ACE_TYPE if !ace.mask().intersects(mutate) => {}
            AceType::ACCESS_ALLOWED_ACE_TYPE
                if ace.sid().is_some_and(|sid| {
                    sid == owner || sid == system || sid == &*administrators
                }) => {}
            _ => return Err(CredentialError::UnsafeFile),
        }
    }
    Ok(())
}

fn create_private_directory(
    path: &Path,
    owner: &Sid,
    system: &Sid,
) -> Result<File, CredentialError> {
    let parent = path.parent().ok_or(CredentialError::MissingDirectory)?;
    let temporary = tempfile::tempdir_in(parent).map_err(operation)?;
    {
        let mut file = directory_options(true)
            .open(temporary.path())
            .map_err(operation)?;
        checked_type(&file, true)?;
        let descriptor: LocalBox<SecurityDescriptor> =
            format!("D:P(A;OICI;FA;;;{owner})(A;OICI;FA;;;SY)")
                .parse()
                .map_err(operation)?;
        SetSecurityInfo(
            &mut file,
            SeObjectType::SE_FILE_OBJECT,
            SecurityInformation::Owner
                | SecurityInformation::Dacl
                | SecurityInformation::ProtectedDacl,
            Some(owner),
            None,
            descriptor.dacl(),
            None,
        )
        .map_err(operation)?;
        private(&file, owner, system)?;
    }
    // Publish the already protected directory, without replacing an existing
    // directory. An interruption before publication leaves only an empty temp.
    let existing = temporary
        .path()
        .to_str()
        .ok_or(CredentialError::UnsafeFile)?;
    let new = path.to_str().ok_or(CredentialError::UnsafeFile)?;
    if winsafe::MoveFile(existing, new).is_ok() {
        let _ = temporary.keep();
    }
    let file = directory_options(false).open(path).map_err(operation)?;
    checked_type(&file, true)?;
    private(&file, owner, system)?;
    Ok(file)
}

pub(crate) fn open_directory(
    path: &Path,
    create: bool,
) -> Result<Option<Directory>, CredentialError> {
    let state = crate::windows_worker_state_directory().ok_or(CredentialError::MissingDirectory)?;
    let protected_base = state.parent().ok_or(CredentialError::MissingDirectory)?;
    let profile_base = protected_base
        .parent()
        .ok_or(CredentialError::MissingDirectory)?;
    if !local_disk(path) || !local_disk(&state) || !path.starts_with(&state) {
        return Err(CredentialError::UnsafeFile);
    }
    verify_volume(path)?;
    let owner = current_process_sid().map_err(operation)?;
    let system: LocalBox<Sid> = "SY".parse().map_err(operation)?;
    let mut parents = Vec::new();
    let ancestors = path
        .ancestors()
        .filter(|ancestor| ancestor.has_root())
        .collect::<Vec<_>>();
    for ancestor in ancestors.into_iter().rev() {
        let protected = ancestor.starts_with(protected_base);
        let file = match directory_options(false).open(ancestor) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound && !create => return Ok(None),
            Err(error) if error.kind() == io::ErrorKind::NotFound && protected => {
                create_private_directory(ancestor, &owner, &system)?
            }
            Err(error) => return Err(operation(error)),
        };
        checked_type(&file, true)?;
        if protected {
            private(&file, &owner, &system)?;
        } else if ancestor == profile_base {
            check_profile_base(&file, &owner, &system)?;
        }
        parents.push(file);
    }
    if !fs::canonicalize(path).is_ok_and(|resolved| local_disk(&resolved)) {
        return Err(CredentialError::UnsafeFile);
    }
    Ok(Some(Directory {
        path: path.to_owned(),
        owner,
        system,
        _parents: parents,
    }))
}

impl Directory {
    fn entry(&self, name: &str) -> Result<PathBuf, CredentialError> {
        let mut components = Path::new(name).components();
        if matches!(components.next(), Some(Component::Normal(_)))
            && components.next().is_none()
            && !name.contains(':')
            && !name.ends_with([' ', '.'])
        {
            Ok(self.path.join(name))
        } else {
            Err(CredentialError::UnsafeFile)
        }
    }

    fn check(&self, file: &File) -> Result<(), CredentialError> {
        checked_type(file, false)?;
        private(file, &self.owner, &self.system)
    }
}

pub(crate) fn open_file(root: &Directory, name: &str) -> Result<Option<File>, CredentialError> {
    let file = match OpenOptions::new()
        .read(true)
        .custom_flags(OPEN_REPARSE_POINT | BACKUP_SEMANTICS)
        .open(root.entry(name)?)
    {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(operation(error)),
    };
    root.check(&file)?;
    Ok(Some(file))
}

pub(crate) fn append_file(root: &Directory, name: &str) -> Result<File, CredentialError> {
    open_or_create_file(root, name, OpenOptions::new().append(true))
}

pub(crate) fn lock_file(root: &Directory, name: &str) -> Result<File, CredentialError> {
    let file = open_or_create_file(
        root,
        name,
        OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(SHARE_READ_WRITE),
    )?;
    file.try_lock().map_err(|error| match error {
        std::fs::TryLockError::WouldBlock => CredentialError::EnrollmentBusy,
        std::fs::TryLockError::Error(error) => operation(error),
    })?;
    Ok(file)
}

fn open_or_create_file(
    root: &Directory,
    name: &str,
    options: &mut OpenOptions,
) -> Result<File, CredentialError> {
    let path = root.entry(name)?;
    options.custom_flags(OPEN_REPARSE_POINT);
    let file = match options.open(&path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            create_file(root, name, &[])?;
            options.open(path).map_err(operation)?
        }
        Err(error) => return Err(operation(error)),
    };
    root.check(&file)?;
    Ok(file)
}

pub(crate) fn write_file(
    root: &Directory,
    name: &str,
    contents: &[u8],
) -> Result<(), CredentialError> {
    // The pinned, owner/System-only parent and the caller's writer lock
    // keep this name stable against other accounts and cooperating writers.
    // Validate an existing entry before replacing it. MoveFileEx cannot
    // replace a destination while our own validation handle is open.
    drop(open_file(root, name)?);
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
    let destination = root.entry(name)?;
    let mut staged = tempfile::Builder::new()
        .make_in(&root.path, |path| {
            OpenOptions::new()
                .create_new(true)
                .access_mode(
                    (AccessRights::GenericRead
                        | AccessRights::GenericWrite
                        | AccessRights::WriteOwner)
                        .bits(),
                )
                .open(path)
        })
        .map_err(operation)?;
    SetSecurityInfo(
        staged.as_file_mut(),
        SeObjectType::SE_FILE_OBJECT,
        SecurityInformation::Owner,
        Some(&root.owner),
        None,
        None,
        None,
    )
    .map_err(operation)?;
    root.check(staged.as_file())?;
    staged.write_all(contents).map_err(operation)?;
    staged.as_file().sync_all().map_err(operation)?;
    let installed = if replace {
        staged.persist(destination)
    } else {
        staged.persist_noclobber(destination)
    };
    match installed {
        Ok(_) => Ok(true),
        Err(error) if !replace && error.error.kind() == io::ErrorKind::AlreadyExists => Ok(false),
        Err(error) => Err(operation(error.error)),
    }
}

pub(crate) fn remove_file(root: &Directory, name: &str) -> Result<bool, CredentialError> {
    let Some(checked) = open_file(root, name)? else {
        return Ok(false);
    };
    fs::remove_file(root.entry(name)?).map_err(operation)?;
    drop(checked);
    Ok(true)
}
