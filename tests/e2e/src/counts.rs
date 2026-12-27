//! Workload sizes and run counts for the independent E2E suite.

#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::time::Duration;

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) const SUBSTITUTE_SCENE_TIMEOUT: Duration = Duration::from_secs(60);
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) const REAL_SCENE_TIMEOUT: Duration = Duration::from_secs(120);
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) const REAL_SCENE_LIMIT: Duration = Duration::from_secs(240);

pub const COORDINATOR_WINDOWS: usize = 1;
pub const MEMBER_WINDOWS: usize = 2;
pub const TEAM_WINDOWS: usize = COORDINATOR_WINDOWS + MEMBER_WINDOWS;
pub const NEIGHBOR_TEAMS: usize = 1;
pub const REBUILD_ROUNDS: usize = 3;
pub const RESTART_ROUNDS: usize = 3;

pub const SEQUENTIAL_MESSAGES: usize = 10;
pub const CONCURRENT_MESSAGES: usize = 14;
pub const OVERLAPPING_REPLIES: usize = 13;
pub const SEQUENTIAL_TASKS: usize = 3;
pub const CONCURRENT_TASKS: usize = 2;
pub const TASKS_DURING_WORK: usize = 1;

pub const QUICK_RUNS: usize = 1;
pub const DEFAULT_JOBS: usize = 1;
pub const CONFIDENCE_RUNS: usize = 5;
pub const REAL_RUNS: usize = 3;
pub const FIX_VERIFICATION_RUNS: usize = 20;
