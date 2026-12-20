//! Local Unix process facts shared by the native owner and terminal adapters.

#[cfg(target_os = "linux")]
use std::path::PathBuf;

#[cfg(target_os = "linux")]
/// Read a process birth stamp and parent PID for the given UID.
pub fn process_stamp(pid: u32, uid: u32) -> Option<(std::num::NonZeroU64, u32)> {
    use std::os::unix::fs::MetadataExt as _;

    let dir = PathBuf::from(format!("/proc/{pid}"));
    if std::fs::metadata(&dir).ok()?.uid() != uid {
        return None;
    }
    let stat = std::fs::read_to_string(dir.join("stat")).ok()?;
    let mut fields = stat.rsplit_once(") ")?.1.split_whitespace();
    let parent = fields.nth(1)?.parse().ok()?;
    let generation = fields.nth(17)?.parse().ok()?;
    Some((generation, parent))
}

#[cfg(target_os = "macos")]
/// Read a process birth stamp and parent PID for the given UID.
pub fn process_stamp(pid: u32, uid: u32) -> Option<(std::num::NonZeroU64, u32)> {
    use proc_pidinfo::{Pid, ProcBSDInfo, proc_pidinfo};

    i32::try_from(pid).ok()?;
    let info = proc_pidinfo::<ProcBSDInfo>(Pid(pid)).ok()??;
    if info.pbi_pid.0 != pid || info.pbi_uid != uid {
        return None;
    }
    Some((
        macos_process_generation(info.pbi_start_tvsec, info.pbi_start_tvusec)?,
        info.pbi_ppid.0,
    ))
}

#[cfg(target_os = "macos")]
/// Read the current Worker process UID.
pub fn worker_effective_uid() -> Option<u32> {
    use proc_pidinfo::{ProcBSDInfo, proc_pidinfo_self};

    let info = proc_pidinfo_self::<ProcBSDInfo>().ok()??;
    (info.pbi_pid.0 == std::process::id()).then_some(info.pbi_uid)
}

#[cfg(target_os = "linux")]
/// Read the current Worker process UID.
pub fn worker_effective_uid() -> Option<u32> {
    use std::os::unix::fs::MetadataExt as _;
    Some(std::fs::metadata("/proc/self").ok()?.uid())
}

#[cfg(target_os = "macos")]
/// Convert a BSD process start time into a generation stamp.
pub fn macos_process_generation(seconds: u64, microseconds: u64) -> Option<std::num::NonZeroU64> {
    if microseconds >= 1_000_000 {
        return None;
    }
    seconds
        .checked_mul(1_000_000)
        .and_then(|seconds| seconds.checked_add(microseconds))
        .and_then(std::num::NonZeroU64::new)
}
