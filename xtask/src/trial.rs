//! A disposable development environment, not a deployment or benchmark.
use std::process::ExitCode;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod enrollment;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod processes;

pub fn check_image_enrollment(container: &str, origin: &str) -> ExitCode {
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        match enrollment::check_image(container, origin) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("Image enrollment failed: {error}");
                ExitCode::FAILURE
            }
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        let _ = (container, origin);
        eprintln!("Image enrollment requires a Unix PTY.");
        ExitCode::FAILURE
    }
}
