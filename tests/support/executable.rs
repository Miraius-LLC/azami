// Share the Unix executable fixtures without adding a production dependency.
use std::path::Path;

#[cfg(target_os = "linux")]
use std::{ffi::OsStr, os::unix::ffi::OsStrExt as _, process::Command};

#[allow(dead_code)] // Shared by test targets that only copy built executables.
pub(crate) fn write_executable(path: impl AsRef<Path>, script: impl AsRef<[u8]>, mode: u32) {
    #[cfg(target_os = "linux")]
    {
        // The test runner can fork on another thread. Keep the writable descriptor
        // in a subprocess and wait for it before any test runs the resulting script.
        let status = Command::new("/bin/sh")
            .args([
                "-c",
                "umask 077; printf '%s' \"$2\" > \"$1\"",
                "write-fixture",
            ])
            .arg(path.as_ref())
            .arg(OsStr::from_bytes(script.as_ref()))
            .status()
            .unwrap();
        assert!(
            status.success(),
            "writing fixture {:?}: {status}",
            path.as_ref()
        );
    }
    #[cfg(not(target_os = "linux"))]
    std::fs::write(&path, script).unwrap();
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

#[allow(dead_code)] // Shared by test targets that only need the script writer.
pub(crate) fn copy_executable(source: impl AsRef<Path>, destination: impl AsRef<Path>) {
    #[cfg(target_os = "linux")]
    {
        let status = Command::new("cp")
            .env("PATH", "/usr/bin:/bin")
            .arg("--")
            .arg(source.as_ref())
            .arg(destination.as_ref())
            .status()
            .unwrap();
        assert!(
            status.success(),
            "copying fixture {:?}: {status}",
            destination.as_ref()
        );
    }
    #[cfg(not(target_os = "linux"))]
    std::fs::copy(source, destination).unwrap();
}
