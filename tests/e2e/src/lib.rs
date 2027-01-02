//! Black-box process harness for the Azami end-to-end scenarios.

/// Stop a hung test. A correct run finishes long before this.
#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
const HANG_GUARD: std::time::Duration = std::time::Duration::from_secs(20);

pub mod counts;

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub mod trace;

#[cfg(windows)]
pub mod platform;

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub mod world;

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub use world::{Member, World};
pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub mod providers;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub mod scenarios;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub mod team;

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod peer;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub use peer::run as run_peer;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub mod real;

#[cfg(windows)]
pub use platform::windows::world;
#[cfg(windows)]
pub use world::{Member, World};
#[cfg(windows)]
#[path = "providers/codex/windows_substitute.rs"]
pub mod providers;
#[cfg(windows)]
#[path = "scenarios/team/create.rs"]
pub mod windows_team_create;

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
fn codex_task_prompt(task: &str) -> String {
    format!("Read your assigned Task {task} with task_list and submit its Result with task_result.")
}
