//! Identity of an ordinary controlling terminal.

use std::num::NonZeroU64;

use azami_plugin::{
    claude_process::process_stamp,
    unix_process::{LaunchState, launch_state},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct TerminalWindow {
    device: u32,
    leader: u32,
    leader_start: NonZeroU64,
    #[cfg(target_os = "linux")]
    boot_id: &'static str,
}

impl TerminalWindow {
    /// Check whether this process still has a controlling terminal.
    pub(super) fn attached(pid: u32, uid: u32) -> bool {
        terminal_groups(pid, uid).is_some()
    }

    /// Read a local foreground process's terminal and its session leader.
    pub(super) fn foreground(pid: u32, uid: u32) -> Option<Self> {
        Self::observe(pid, uid, true)
    }

    pub(super) fn still_hosts(self, pid: u32, uid: u32, start: NonZeroU64) -> bool {
        Self::observe(pid, uid, false) == Some(self)
            && process_stamp(pid, uid).is_some_and(|(observed, _)| observed == start)
    }

    fn observe(pid: u32, uid: u32, require_foreground: bool) -> Option<Self> {
        let stamp = process_stamp(pid, uid)?.0;
        let (device, group, foreground) = terminal_groups(pid, uid)?;
        if require_foreground && (group == 0 || group != foreground) {
            return None;
        }
        let process = rustix::process::Pid::from_raw(i32::try_from(pid).ok()?)?;
        let leader = rustix::process::getsid(Some(process)).ok()?;
        let leader = u32::try_from(leader.as_raw_nonzero().get()).ok()?;
        let leader_start = process_stamp(leader, uid)?.0;
        let confirmed = terminal_groups(pid, uid)?;
        if terminal_groups(leader, uid)?.0 != device
            || process_stamp(pid, uid)?.0 != stamp
            || confirmed.0 != device
            || (require_foreground && confirmed != (device, group, foreground))
        {
            return None;
        }
        Some(Self {
            device,
            leader,
            leader_start,
            #[cfg(target_os = "linux")]
            boot_id: linux_boot_id()?,
        })
    }

    pub(super) fn leader(self) -> super::window_pins::Leader {
        super::window_pins::Leader(self.leader, self.leader_start)
    }

    /// Stable across foreground child and conversation changes.
    pub(super) fn id(self) -> String {
        #[cfg(target_os = "linux")]
        let boot = self.boot_id;
        #[cfg(target_os = "macos")]
        let boot = "";
        format!(
            "tty:{boot}:{:x}:{:x}:{:x}",
            self.device, self.leader, self.leader_start
        )
    }
}

/// Read a recorded terminal's session leader and whether that process ended.
/// Names that cannot be checked on this machine return nothing.
pub(super) fn recorded_leader(window: &str, uid: u32) -> Option<((u32, NonZeroU64), LaunchState)> {
    let (boot, terminal) = window.strip_prefix("tty:")?.split_once(':')?;
    let (device, leader) = terminal.split_once(':')?;
    let (pid, start) = leader.split_once(':')?;
    u32::from_str_radix(device, 16).ok()?;
    let pid = u32::from_str_radix(pid, 16).ok()?;
    let start = NonZeroU64::new(u64::from_str_radix(start, 16).ok()?)?;
    let leader = (pid, start);
    // Linux start times count from boot, so they only compare within one.
    #[cfg(target_os = "linux")]
    if boot != linux_boot_id()? {
        return (!boot.is_empty()).then_some((leader, LaunchState::Ended));
    }
    #[cfg(target_os = "macos")]
    if !boot.is_empty() {
        return None;
    }
    Some((leader, launch_state(leader, uid)))
}

#[cfg(target_os = "linux")]
pub(super) struct TerminalHangup(rustix::fd::OwnedFd);

#[cfg(target_os = "linux")]
impl TerminalHangup {
    pub(super) fn open(window: TerminalWindow, pid: u32, uid: u32) -> Option<Self> {
        use rustix::fs::{FileType, Mode, OFlags, fstat, open};

        // Only hold the slave of the already verified controlling terminal.
        // Do not open the master, read keystrokes or acquire a controlling terminal.
        for fd in 0..3 {
            let Ok(slave) = open(
                format!("/proc/{pid}/fd/{fd}"),
                OFlags::RDONLY | OFlags::NOCTTY | OFlags::NONBLOCK | OFlags::CLOEXEC,
                Mode::empty(),
            ) else {
                continue;
            };
            let stat = fstat(&slave).ok()?;
            if FileType::from_raw_mode(stat.st_mode) == FileType::CharacterDevice
                && stat.st_rdev == u64::from(window.device)
                && TerminalWindow::foreground(pid, uid) == Some(window)
            {
                return Some(Self(slave));
            }
        }
        None
    }

    pub(super) fn closed(&self) -> bool {
        use rustix::event::{PollFd, PollFlags, Timespec, poll};

        let mut descriptors = [PollFd::new(&self.0, PollFlags::empty())];
        poll(&mut descriptors, Some(&Timespec::default())).is_ok()
            && descriptors[0].revents().contains(PollFlags::HUP)
    }
}

#[cfg(target_os = "macos")]
fn terminal_groups(pid: u32, uid: u32) -> Option<(u32, u32, u32)> {
    use proc_pidinfo::{Pid, ProcBSDInfo, proc_pidinfo};

    let info = proc_pidinfo::<ProcBSDInfo>(Pid(pid)).ok()??;
    (info.pbi_pid.0 == pid && info.pbi_uid == uid && info.e_tdev != u32::MAX).then_some((
        info.e_tdev,
        info.pbi_pgid,
        info.e_tpgid,
    ))
}

#[cfg(target_os = "linux")]
pub(super) fn linux_boot_id() -> Option<&'static str> {
    use std::sync::OnceLock;

    static BOOT_ID: OnceLock<String> = OnceLock::new();
    if let Some(id) = BOOT_ID.get() {
        return Some(id);
    }
    let id = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()?;
    let id = id.trim();
    if id.len() != 36
        || !id
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
    {
        return None;
    }
    Some(BOOT_ID.get_or_init(|| id.to_owned()))
}

#[cfg(target_os = "linux")]
fn terminal_groups(pid: u32, uid: u32) -> Option<(u32, u32, u32)> {
    process_stamp(pid, uid)?;
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let mut fields = stat.rsplit_once(") ")?.1.split_ascii_whitespace();
    let group = fields.nth(2)?.parse().ok()?;
    let device = fields.nth(1)?.parse::<i32>().ok()?;
    let foreground = fields.next()?.parse().ok()?;
    (device != 0).then_some((u32::from_ne_bytes(device.to_ne_bytes()), group, foreground))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ended_native_terminal(window: &str, uid: u32) -> bool {
        recorded_leader(window, uid).is_some_and(|(_, state)| state == LaunchState::Ended)
    }

    #[test]
    #[ignore = "requires a disposable controlling terminal"]
    fn live_terminal_identity_survives_foreground_process_replacement() {
        use std::io::Write as _;

        let mut terminal = crate::test_terminal::TerminalPeer::spawn("replace", None);
        let mut input = terminal.input();
        let uid = azami_plugin::claude_process::worker_effective_uid().unwrap();
        let samples: Vec<_> = (0..2)
            .map(|_| {
                let ids = terminal.ready();
                let [leader, process] = ids.as_slice() else {
                    panic!("expected two terminal process IDs");
                };
                let window = TerminalWindow::foreground(*process, uid);
                input.write_all(b"\n").unwrap();
                (*leader, *process, window)
            })
            .collect();
        drop(input);
        assert!(terminal.child.wait().unwrap().success());
        let [(leader, first, Some(before)), (_, replacement, Some(after))] = samples.as_slice()
        else {
            panic!("expected two verified foreground processes");
        };
        assert_ne!(first, replacement);
        assert_ne!(leader, first);
        assert_eq!(before.leader, *leader);
        assert_eq!(after.leader, *leader);
        assert_eq!(before.id(), after.id());
        assert!(before.id().len() <= 256);
    }

    #[test]
    fn a_recorded_terminal_ends_only_with_its_own_session_leader() {
        let uid = azami_plugin::claude_process::worker_effective_uid().unwrap();
        #[cfg(target_os = "linux")]
        let (boot, other_boot) = (
            linux_boot_id().unwrap(),
            "00000000-0000-0000-0000-000000000000",
        );
        #[cfg(target_os = "macos")]
        let (boot, other_boot) = ("", "00000000-0000-0000-0000-000000000000");
        let mut leader = std::process::Command::new("/bin/sleep")
            .arg("60")
            .spawn()
            .unwrap();
        let pid = leader.id();
        let start = process_stamp(pid, uid).unwrap().0;
        let name = |boot: &str, start: NonZeroU64| format!("tty:{boot}:8800:{pid:x}:{start:x}");
        let recorded = name(boot, start);
        let while_open = ended_native_terminal(&recorded, uid);
        let reused = ended_native_terminal(&name(boot, start.checked_add(1).unwrap()), uid);
        let rebooted = ended_native_terminal(&name(other_boot, start), uid);
        let unreadable = [
            format!("tty:{boot}:8800:{pid:x}"),
            format!("tty:{boot}:8800:{pid:x}:0"),
            format!("tty:{boot}:8800:{pid:x}:{start:x}:1"),
            format!("tty:8800:{pid:x}:{start:x}"),
            "adapter-window".into(),
        ]
        .map(|window| ended_native_terminal(&window, uid));
        leader.kill().unwrap();
        leader.wait().unwrap();

        assert!(!while_open, "the terminal was still open");
        assert!(reused, "another process reused the leader PID");
        assert_eq!(rebooted, cfg!(target_os = "linux"));
        assert_eq!(unreadable, [false; 5]);
        assert!(ended_native_terminal(&recorded, uid));
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires a disposable controlling terminal"]
    fn native_terminal_observer_requires_pty_master_hangup() {
        let mut terminal = crate::test_terminal::TerminalPeer::spawn("idle", None);
        let input = terminal.input();
        let pid = terminal.ready()[0];
        let uid = azami_plugin::claude_process::worker_effective_uid().unwrap();
        let window = TerminalWindow::foreground(pid, uid).unwrap();
        let watcher = TerminalHangup::open(window, pid, uid).unwrap();
        assert!(!watcher.closed());
        drop(terminal.master.take());
        assert!(watcher.closed());
        drop(input);
        assert!(terminal.child.wait().unwrap().success());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn cold_terminal_proof_requires_a_known_local_scope_and_an_ended_generation() {
        let uid = azami_plugin::claude_process::worker_effective_uid().unwrap();
        let pid = std::process::id();
        let (start, _) = process_stamp(pid, uid).unwrap();

        let results = [
            (format!("tty::11:{pid:x}:{start:x}"), false),
            (String::new(), false),
            (format!("tty:::{pid:x}:1"), false),
            (format!("tty:other-boot:11:{pid:x}:1"), false),
            (format!("tty::11:{pid:x}:1"), true),
        ];
        let observed = results
            .each_ref()
            .map(|(id, _)| ended_native_terminal(id, uid));
        assert_eq!(observed, results.map(|(_, ended)| ended));
    }

    #[test]
    fn reused_terminal_device_has_a_distinct_window_identity() {
        let original = TerminalWindow {
            device: 17,
            leader: 42,
            leader_start: NonZeroU64::new(100).unwrap(),
            #[cfg(target_os = "linux")]
            boot_id: "fixture-boot",
        };
        let replacement = TerminalWindow {
            leader_start: NonZeroU64::new(101).unwrap(),
            ..original
        };
        assert_ne!(original.id(), replacement.id());
        assert_ne!(
            TerminalWindow {
                device: 18,
                ..original
            }
            .id(),
            original.id()
        );
        assert!(original.id().len() <= 256);
    }
}
