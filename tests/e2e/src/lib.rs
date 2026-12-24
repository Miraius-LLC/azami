//! Black-box process harness for the Azami end-to-end scenarios.

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub mod world;

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub use world::{Member, Result, World};
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub mod providers;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub mod scenarios;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub mod team;

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod peer;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub use peer::run as run_peer;
