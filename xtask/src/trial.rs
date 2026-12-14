//! A disposable development environment, not a deployment or benchmark.
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod local;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod processes;

pub fn run() -> std::process::ExitCode {
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    return local::run();
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        eprintln!("trial_unsupported: cargo xtask trial requires macOS or Linux.");
        std::process::ExitCode::FAILURE
    }
}
