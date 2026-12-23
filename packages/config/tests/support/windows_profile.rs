use std::io;

use windows_permissions::{
    constants::{SeObjectType, SecurityInformation},
    utilities::current_process_sid,
    wrappers::SetNamedSecurityInfo,
};

pub fn windows_profile() -> io::Result<tempfile::TempDir> {
    let local = std::env::var_os("LOCALAPPDATA")
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Missing LocalAppData"))?;
    let profile = tempfile::tempdir_in(local)?;
    let user = current_process_sid()?;
    // This fixture stands in for the user's existing LocalAppData. The
    // product still has to create everything beneath it.
    SetNamedSecurityInfo(
        profile.path().as_os_str(),
        SeObjectType::SE_FILE_OBJECT,
        SecurityInformation::Owner,
        Some(&user),
        None,
        None,
        None,
    )?;
    Ok(profile)
}
