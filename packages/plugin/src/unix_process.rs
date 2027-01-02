//! Local Unix process facts shared by the native owner and terminal adapters.

#[cfg(target_os = "linux")]
use std::path::PathBuf;

/// The kernel facts for one PID at the time of inspection.
pub struct ProcessInfo {
    /// The PID's owner.
    pub uid: u32,
    /// The PID's birth stamp, used to distinguish reuse.
    pub generation: std::num::NonZeroU64,
    /// The current parent PID.
    pub parent: u32,
    /// The process has exited and its PID has not been reaped.
    pub exited: bool,
}

#[cfg(target_os = "linux")]
/// Inspect a PID without waiting or reaping.
pub fn process_info(pid: u32) -> Option<ProcessInfo> {
    use std::os::unix::fs::MetadataExt as _;

    let dir = PathBuf::from(format!("/proc/{pid}"));
    let uid = std::fs::metadata(&dir).ok()?.uid();
    let stat = std::fs::read_to_string(dir.join("stat")).ok()?;
    let mut fields = stat.rsplit_once(") ")?.1.split_whitespace();
    let exited = matches!(fields.next()?, "Z" | "X" | "x");
    let parent = fields.next()?.parse().ok()?;
    let generation = fields.nth(17)?.parse().ok()?;
    Some(ProcessInfo {
        uid,
        generation,
        parent,
        exited,
    })
}

#[cfg(target_os = "macos")]
/// Inspect a PID without waiting or reaping.
pub fn process_info(pid: u32) -> Option<ProcessInfo> {
    use proc_pidinfo::{Pid, ProcBSDInfo, proc_pidinfo};

    i32::try_from(pid).ok()?;
    let info = proc_pidinfo::<ProcBSDInfo>(Pid(pid)).ok()??;
    if info.pbi_pid.0 != pid {
        return None;
    }
    Some(ProcessInfo {
        uid: info.pbi_uid,
        generation: macos_process_generation(info.pbi_start_tvsec, info.pbi_start_tvusec)?,
        parent: info.pbi_ppid.0,
        exited: info.pbi_status == libc::SZOMB,
    })
}

/// Read a process birth stamp and parent PID for the given UID.
pub fn process_stamp(pid: u32, uid: u32) -> Option<(std::num::NonZeroU64, u32)> {
    let process = process_info(pid)?;
    (process.uid == uid).then_some((process.generation, process.parent))
}

/// Confirm an unreaped exit when the platform no longer reports a birth stamp.
pub fn process_is_zombie(pid: u32, uid: u32) -> bool {
    let Ok(output) = std::process::Command::new("/bin/ps")
        .env("LC_ALL", "C")
        .args(["-o", "pid=,uid=,stat=", "-p", &pid.to_string()])
        .output()
    else {
        return false;
    };
    let Ok(stdout) = std::str::from_utf8(&output.stdout) else {
        return false;
    };
    let mut fields = stdout.split_whitespace();
    output.status.success()
        && fields.next().and_then(|pid| pid.parse().ok()) == Some(pid)
        && fields.next().and_then(|uid| uid.parse().ok()) == Some(uid)
        && fields.next().is_some_and(|state| state.starts_with('Z'))
        && fields.next().is_none()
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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
/// Current status of an earlier process generation.
pub enum LaunchState {
    Alive,
    Ended,
    Unknown,
}

/// Inspect a known process generation without treating an unreadable process as ended.
pub fn launch_state((pid, start): (u32, std::num::NonZeroU64), uid: u32) -> LaunchState {
    if let Some(process) = process_info(pid).filter(|process| process.uid == uid) {
        return if process.generation == start && !process.exited {
            LaunchState::Alive
        } else {
            LaunchState::Ended
        };
    }
    let Some(signal_pid) = rustix::process::Pid::from_raw(i32::try_from(pid).ok().unwrap_or(0))
    else {
        return LaunchState::Unknown;
    };
    match rustix::process::test_kill_process(signal_pid) {
        Err(rustix::io::Errno::SRCH) => LaunchState::Ended,
        Ok(()) if process_is_zombie(pid, uid) => LaunchState::Ended,
        #[cfg(target_os = "macos")]
        Err(rustix::io::Errno::PERM) if started_before_boot(start) => LaunchState::Ended,
        _ => LaunchState::Unknown,
    }
}

/// Whether a launch predates this boot. macOS hides when another user's process started, so
/// this is how a PID that now belongs to another user is known to be a later process.
#[cfg(target_os = "macos")]
fn started_before_boot(start: std::num::NonZeroU64) -> bool {
    sysinfo::System::boot_time().is_ok_and(|boot| start.get() / 1_000_000 < boot)
}

/// A verified foreground TUI and its explicit startup resume argument.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ManagedForeground {
    pub process: (u32, std::num::NonZeroU64),
    pub resume: Option<String>,
}

/// The guardian's resume field, before placement selection and Codex arguments.
pub const MANAGED_RESUME_ARGUMENT: &str = "--azami-resume-intent=";

impl ManagedForeground {
    /// Read the launcher's declared intent from already verified process arguments.
    pub fn from_launcher(
        process: (u32, std::num::NonZeroU64),
        args: &[std::ffi::OsString],
    ) -> Self {
        let resume = args
            .get(4)
            .and_then(|argument| argument.to_str())
            .and_then(|argument| argument.strip_prefix(MANAGED_RESUME_ARGUMENT))
            .filter(|id| !id.is_empty())
            .map(str::to_owned);
        Self { process, resume }
    }
}
