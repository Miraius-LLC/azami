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
const WRITE_DAC: u32 = 0x0004_0000;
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

// Keep CI diagnostics out of the CLI's structured error output.
fn reject(stage: &'static str, error: CredentialError, code: Option<i64>) -> CredentialError {
    if cfg!(debug_assertions)
        && let Some(path) = std::env::var_os("AZAMI_TEST_WINDOWS_PROTECTED_LOG")
        && let Ok(mut log) = OpenOptions::new().create(true).append(true).open(path)
    {
        let reason = code.map_or_else(|| "ok=false".into(), |code| format!("os_error={code}"));
        let _ = log.write_all(format!("windows_protected_storage {stage} {reason}\n").as_bytes());
    }
    error
}

fn unsafe_entry(stage: &'static str) -> CredentialError {
    reject(stage, CredentialError::UnsafeFile, None)
}

fn os_failure(stage: &'static str) -> impl FnOnce(io::Error) -> CredentialError {
    move |error| {
        reject(
            stage,
            CredentialError::FileOperation,
            error.raw_os_error().map(i64::from),
        )
    }
}

fn checked_type(file: &File, directory: bool) -> Result<(), CredentialError> {
    let metadata = file.metadata().map_err(os_failure("metadata"))?;
    if metadata.file_attributes() & REPARSE_POINT != 0 {
        return Err(unsafe_entry("reparse_point_absent"));
    }
    if if directory {
        !metadata.is_dir()
    } else {
        !metadata.is_file()
    } {
        return Err(unsafe_entry("entry_type"));
    }
    Ok(())
}

fn directory_options(write_acl: bool) -> OpenOptions {
    let mut options = OpenOptions::new();
    options
        .access_mode(LIST_DIRECTORY | READ_CONTROL | if write_acl { WRITE_DAC } else { 0 })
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
    .map_err(os_failure("protected_security_info"))?;
    if security.owner() != Some(owner) {
        return Err(unsafe_entry("protected_owner"));
    }
    let invalid_acl = || unsafe_entry("protected_dacl");
    let acl = security
        .dacl()
        .filter(|acl| acl.len() != 0)
        .ok_or_else(invalid_acl)?;
    for index in 0..acl.len() {
        let ace = acl.get_ace(index).ok_or_else(invalid_acl)?;
        if ace.ace_type() != AceType::ACCESS_ALLOWED_ACE_TYPE
            || !ace.sid().is_some_and(|sid| sid == owner || sid == system)
        {
            return Err(invalid_acl());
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
        return Err(unsafe_entry("fixed_volume"));
    }
    let mut filesystem = String::new();
    winsafe::GetVolumeInformation(Some(drive), None, None, None, None, Some(&mut filesystem))
        .map_err(|error| {
            reject(
                "volume_information",
                CredentialError::FileOperation,
                Some(i64::from(error.raw())),
            )
        })?;
    if filesystem != "NTFS" {
        return Err(unsafe_entry("ntfs_volume"));
    }
    Ok(())
}

fn check_profile_base(file: &File, owner: &Sid, system: &Sid) -> Result<(), CredentialError> {
    let security = GetSecurityInfo(
        file,
        SeObjectType::SE_FILE_OBJECT,
        SecurityInformation::Owner | SecurityInformation::Dacl,
    )
    .map_err(os_failure("profile_security_info"))?;
    let administrators: LocalBox<Sid> = "BA".parse().map_err(operation)?;
    let invalid_acl = || unsafe_entry("profile_dacl");
    let acl = security.dacl().ok_or_else(invalid_acl)?;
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
        return Err(unsafe_entry("profile_owner"));
    }
    for index in 0..acl.len() {
        let ace = acl.get_ace(index).ok_or_else(invalid_acl)?;
        match ace.ace_type() {
            AceType::ACCESS_DENIED_ACE_TYPE => {}
            AceType::ACCESS_ALLOWED_ACE_TYPE if !ace.mask().intersects(mutate) => {}
            AceType::ACCESS_ALLOWED_ACE_TYPE
                if ace.sid().is_some_and(|sid| {
                    sid == owner || sid == system || sid == &*administrators
                }) => {}
            _ => return Err(invalid_acl()),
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
    let temporary = tempfile::tempdir_in(parent).map_err(os_failure("stage_directory"))?;
    {
        let mut file = directory_options(true)
            .open(temporary.path())
            .map_err(os_failure("open_staged_directory"))?;
        checked_type(&file, true)?;
        let descriptor: LocalBox<SecurityDescriptor> =
            format!("D:P(A;OICI;FA;;;{owner})(A;OICI;FA;;;SY)")
                .parse()
                .map_err(operation)?;
        SetSecurityInfo(
            &mut file,
            SeObjectType::SE_FILE_OBJECT,
            SecurityInformation::Dacl | SecurityInformation::ProtectedDacl,
            None,
            None,
            descriptor.dacl(),
            None,
        )
        .map_err(os_failure("set_directory_dacl"))?;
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
    let file = directory_options(false)
        .open(path)
        .map_err(os_failure("open_protected_directory"))?;
    checked_type(&file, true)?;
    private(&file, owner, system)?;
    Ok(file)
}

pub(crate) fn open_directory(
    path: &Path,
    create: bool,
) -> Result<Option<Directory>, CredentialError> {
    let state = crate::windows_worker_state_directory()
        .ok_or_else(|| reject("local_app_data", CredentialError::MissingDirectory, None))?;
    let protected_base = state.parent().ok_or(CredentialError::MissingDirectory)?;
    let profile_base = protected_base
        .parent()
        .ok_or(CredentialError::MissingDirectory)?;
    if !local_disk(path) || !local_disk(&state) || !path.starts_with(&state) {
        return Err(unsafe_entry("local_protected_path"));
    }
    verify_volume(path)?;
    let owner = current_process_sid().map_err(os_failure("process_sid"))?;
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
            Err(error) => return Err(os_failure("open_directory")(error)),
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
        return Err(unsafe_entry("canonical_local_path"));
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
        Err(error) => return Err(os_failure("open_protected_file")(error)),
    };
    root.check(&file)?;
    Ok(Some(file))
}

pub(crate) fn append_file(root: &Directory, name: &str) -> Result<File, CredentialError> {
    let file = OpenOptions::new()
        .append(true)
        .create(true)
        .custom_flags(OPEN_REPARSE_POINT)
        .open(root.entry(name)?)
        .map_err(os_failure("open_append_file"))?;
    root.check(&file)?;
    Ok(file)
}

pub(crate) fn lock_file(root: &Directory, name: &str) -> Result<File, CredentialError> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .custom_flags(OPEN_REPARSE_POINT)
        .share_mode(SHARE_READ_WRITE)
        .open(root.entry(name)?)
        .map_err(os_failure("open_writer_lock"))?;
    root.check(&file)?;
    file.try_lock().map_err(|error| match error {
        std::fs::TryLockError::WouldBlock => CredentialError::EnrollmentBusy,
        std::fs::TryLockError::Error(error) => os_failure("writer_lock")(error),
    })?;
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
    let mut staged =
        tempfile::NamedTempFile::new_in(&root.path).map_err(os_failure("stage_file"))?;
    root.check(staged.as_file())?;
    staged
        .write_all(contents)
        .map_err(os_failure("write_staged_file"))?;
    staged
        .as_file()
        .sync_all()
        .map_err(os_failure("sync_staged_file"))?;
    let installed = if replace {
        staged.persist(destination)
    } else {
        staged.persist_noclobber(destination)
    };
    match installed {
        Ok(_) => Ok(true),
        Err(error) if !replace && error.error.kind() == io::ErrorKind::AlreadyExists => Ok(false),
        Err(error) => Err(os_failure("publish_file")(error.error)),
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
