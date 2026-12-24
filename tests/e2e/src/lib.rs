//! Black-box process harness for the Azami end-to-end scenarios.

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
