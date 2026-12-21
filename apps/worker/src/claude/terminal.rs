//! Identity of an ordinary controlling terminal.

use std::num::NonZeroU64;

use azami_plugin::claude_process::process_stamp;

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
        let stamp = process_stamp(pid, uid)?.0;
        let (device, group, foreground) = terminal_groups(pid, uid)?;
        if group == 0 || group != foreground {
            return None;
        }
        let process = rustix::process::Pid::from_raw(i32::try_from(pid).ok()?)?;
        let leader = rustix::process::getsid(Some(process)).ok()?;
        let leader = u32::try_from(leader.as_raw_nonzero().get()).ok()?;
        let leader_start = process_stamp(leader, uid)?.0;
        if terminal_groups(leader, uid)?.0 != device
            || process_stamp(pid, uid)?.0 != stamp
            || terminal_groups(pid, uid)? != (device, group, foreground)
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
fn linux_boot_id() -> Option<&'static str> {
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

    #[test]
    #[ignore = "requires Python 3 and a disposable controlling terminal"]
    fn live_terminal_identity_survives_foreground_process_replacement() {
        use std::{
            io::{BufRead as _, BufReader, Write as _},
            process::{Command, Stdio},
        };

        let lab = r#"
import os
import pty
import signal

control_input, control_output = os.dup(0), os.dup(1)
leader, master = pty.fork()
if leader:
    _, status = os.waitpid(leader, 0)
    os.close(master)
    raise SystemExit(os.waitstatus_to_exitcode(status))

signal.signal(signal.SIGTTOU, signal.SIG_IGN)
for _ in range(2):
    foreground = os.fork()
    if foreground == 0:
        os.setpgid(0, 0)
        signal.pause()
        os._exit(0)
    try:
        os.setpgid(foreground, foreground)
        os.tcsetpgrp(0, foreground)
        os.write(control_output, f"{os.getpid()} {foreground}\n".encode())
        if not os.read(control_input, 1):
            break
    finally:
        os.kill(foreground, signal.SIGTERM)
        os.waitpid(foreground, 0)
os._exit(0)
"#;

        let mut fixture = Command::new("python3")
            .args(["-c", lab])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("start controlling terminal fixture");
        let mut input = fixture.stdin.take().unwrap();
        let output = BufReader::new(fixture.stdout.take().unwrap());
        let uid = azami_plugin::claude_process::worker_effective_uid().unwrap();
        let samples: Vec<_> = output
            .lines()
            .take(2)
            .map(|line| {
                let line = line.unwrap();
                let (leader, process) = line.split_once(' ').unwrap();
                let leader: u32 = leader.parse().unwrap();
                let process: u32 = process.parse().unwrap();
                let window = TerminalWindow::foreground(process, uid);
                input.write_all(b"\n").unwrap();
                (leader, process, window)
            })
            .collect();
        drop(input);
        assert!(fixture.wait().unwrap().success());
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

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires Python 3 and a disposable controlling terminal"]
    fn native_terminal_observer_requires_pty_master_hangup() {
        use std::io::{BufRead as _, BufReader, Write as _};
        use std::process::{Command, Stdio};

        // The control pipe stays live after closing the disposable PTY master.
        let lab = r#"
import os
import pty
import signal

control_in, control_out = os.dup(0), os.dup(1)
pid, master = pty.fork()
if pid:
    os.read(control_in, 1)
    os.close(master)
    os.write(control_out, b"closed\n")
    os.kill(pid, signal.SIGTERM)
    os.waitpid(pid, 0)
else:
    signal.signal(signal.SIGHUP, signal.SIG_IGN)
    os.write(control_out, f"{os.getpid()}\n".encode())
    signal.pause()
"#;
        let mut child = Command::new("python3")
            .args(["-c", lab])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let pid = lines.next().unwrap().unwrap().parse().unwrap();
        let uid = azami_plugin::claude_process::worker_effective_uid().unwrap();
        let window = TerminalWindow::foreground(pid, uid).unwrap();
        let watcher = TerminalHangup::open(window, pid, uid).unwrap();
        assert!(!watcher.closed());
        input.write_all(b"\n").unwrap();
        assert_eq!(lines.next().unwrap().unwrap(), "closed");
        assert!(watcher.closed());
        drop(input);
        assert!(child.wait().unwrap().success());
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
