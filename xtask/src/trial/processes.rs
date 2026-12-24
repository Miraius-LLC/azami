//! Signal only groups pinned by our unreaped direct children. Process listings
//! are diagnostics, never authority to send a signal.
use nix::sys::signal::{Signal, killpg};
use nix::unistd::Pid;
use rustix::io::{FdFlags, fcntl_setfd};
use rustix::process::{WaitId, WaitIdOptions, waitid};
use serde::Serialize;
use std::collections::BTreeSet;
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

pub static INTERRUPTED: AtomicI32 = AtomicI32::new(0);
pub static SIGNAL_COUNT: AtomicUsize = AtomicUsize::new(0);

/// Install handlers before starting children. Repeated signals cannot interrupt cleanup.
pub fn signals() -> io::Result<()> {
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        match rt {
            Err(error) => {
                let _ = tx.send(Err(error));
            }
            Ok(rt) => rt.block_on(async {
                use tokio::signal::unix::{SignalKind, signal};
                let streams = signal(SignalKind::interrupt())
                    .and_then(|int| signal(SignalKind::terminate()).map(|term| (int, term)));
                match streams {
                    Err(error) => {
                        let _ = tx.send(Err(error));
                    }
                    Ok((mut int, mut term)) => {
                        let _ = tx.send(Ok(()));
                        loop {
                            let number = tokio::select! {
                                _ = int.recv() => 2,
                                _ = term.recv() => 15,
                            };
                            SIGNAL_COUNT.fetch_add(1, Ordering::SeqCst);
                            INTERRUPTED.store(number, Ordering::SeqCst);
                        }
                    }
                }
            }),
        }
    });
    rx.recv().map_err(io::Error::other)?
}

#[derive(Clone, Debug)]
struct Process {
    pid: i32,
    parent: i32,
    group: i32,
    zombie: bool,
}

fn snapshot() -> io::Result<Vec<Process>> {
    let output = Command::new("/bin/ps")
        .env_clear()
        .env("LC_ALL", "C")
        .args(["-axo", "pid=,ppid=,pgid=,stat="])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()?;
    if !output.status.success() {
        return Err(io::Error::other("process inspection failed"));
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|line| {
            let fields: Vec<_> = line.split_whitespace().collect();
            let invalid = || io::Error::other("invalid process inspection");
            if fields.len() != 4 {
                return Err(invalid());
            }
            Ok(Process {
                pid: fields[0].parse().map_err(|_| invalid())?,
                parent: fields[1].parse().map_err(|_| invalid())?,
                group: fields[2].parse().map_err(|_| invalid())?,
                zombie: fields[3].starts_with('Z'),
            })
        })
        .collect()
}

// Observation never reaps. Even after exit the PID remains reserved to us until
// the final Child::wait, so a group cannot be confused with a reused leader PID.
fn peek(pid: u32) -> io::Result<Option<i32>> {
    let pid = rustix::process::Pid::from_raw(pid as i32)
        .ok_or_else(|| io::Error::other("invalid child"))?;
    let status = waitid(
        WaitId::Pid(pid),
        WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT,
    )?;
    Ok(status.and_then(|s| {
        s.exit_status()
            .or_else(|| s.terminating_signal().map(|n| 128 + n))
    }))
}

// Recheck child ownership immediately before every group signal. ECHILD or any
// other failed check means no signal, regardless of what an earlier ps saw.
fn signal_held_group(
    held: bool,
    probe: impl FnOnce() -> io::Result<Option<i32>>,
    send: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    if !held {
        return Err(io::Error::other("child ownership released"));
    }
    probe()?;
    send()
}

fn descendants(rows: &[Process], groups: &BTreeSet<i32>) -> BTreeSet<i32> {
    let mut ids = groups.clone();
    loop {
        let count = ids.len();
        for p in rows {
            if groups.contains(&p.group) || ids.contains(&p.parent) {
                ids.insert(p.pid);
            }
        }
        if ids.len() == count {
            return ids;
        }
    }
}

#[derive(Default)]
struct Capture {
    bytes: Mutex<Zeroizing<Vec<u8>>>,
    changed: Condvar,
    drained: AtomicBool,
}
fn capture(reader: impl Read + Send + 'static, keep: bool) -> Arc<Capture> {
    let output = Arc::new(Capture::default());
    let capture = output.clone();
    thread::spawn(move || {
        let mut reader = reader;
        let mut chunk = Zeroizing::new(vec![0; 8192]);
        loop {
            match reader.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    if keep {
                        let mut bytes = capture.bytes.lock().expect("capture lock");
                        // Bound memory and continue draining without exposing raw output.
                        let n = n.min(1024 * 1024 - bytes.len());
                        bytes.extend_from_slice(&chunk[..n]);
                        capture.changed.notify_all();
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => break, // PTYs report EIO when their final slave closes.
            }
        }
        let _bytes = capture.bytes.lock().expect("capture lock");
        capture.drained.store(true, Ordering::SeqCst);
        capture.changed.notify_all();
    });
    output
}

pub struct OwnedChild {
    child: Child,
    pub name: &'static str,
    output: Arc<Capture>,
    terminal_input: Option<File>,
    held: bool,
}

#[derive(Serialize)]
pub struct Cleanup {
    pub remaining_pids: Vec<i32>,
    pub inspection_failed: bool,
    pub signal_failed: bool,
    /// Observed outside pinned groups; never signalled using this list.
    pub unverified_pids: Vec<i32>,
}

#[derive(Default)]
pub struct Processes {
    children: Vec<OwnedChild>,
}

impl Processes {
    pub fn spawn(
        &mut self,
        command: &mut Command,
        name: &'static str,
        input: Option<&[u8]>,
        keep: bool,
        terminal: bool,
    ) -> io::Result<usize> {
        let index = self.spawn_inner(command, name, keep, terminal, false, input.is_some())?;
        if let Some(input) = input {
            let mut stdin = self.children[index]
                .child
                .stdin
                .take()
                .expect("piped stdin");
            stdin.write_all(input)?;
        }
        Ok(index)
    }

    pub fn interactive(&mut self, command: &mut Command, name: &'static str) -> io::Result<usize> {
        self.spawn_inner(command, name, true, true, true, false)
    }

    fn spawn_inner(
        &mut self,
        command: &mut Command,
        name: &'static str,
        keep: bool,
        terminal: bool,
        interactive: bool,
        piped_input: bool,
    ) -> io::Result<usize> {
        command.process_group(0).stdin(if piped_input {
            Stdio::piped()
        } else {
            Stdio::null()
        });
        let master = if terminal {
            let size = nix::pty::Winsize {
                ws_row: 24,
                ws_col: 120,
                ws_xpixel: 0,
                ws_ypixel: 0,
            };
            let pty = nix::pty::openpty(Some(&size), None).map_err(io::Error::other)?;
            // Only the selected child receives the slave on stdio.
            fcntl_setfd(&pty.master, FdFlags::CLOEXEC)?;
            fcntl_setfd(&pty.slave, FdFlags::CLOEXEC)?;
            let slave = File::from(pty.slave);
            if interactive {
                command.stdin(slave.try_clone()?);
            }
            command.stdout(slave.try_clone()?).stderr(slave);
            Some(File::from(pty.master))
        } else {
            command.stdout(Stdio::piped()).stderr(Stdio::null());
            None
        };
        let terminal_input = master
            .as_ref()
            .filter(|_| interactive)
            .map(File::try_clone)
            .transpose()?;
        let result = command.spawn();
        // Drop the parent's slave handles even when spawning fails.
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let mut child = result?;
        let output = match master {
            Some(master) => capture(master, keep),
            None => capture(child.stdout.take().expect("piped stdout"), keep),
        };
        let index = self.children.len();
        self.children.push(OwnedChild {
            child,
            name,
            output,
            terminal_input,
            held: true,
        });
        Ok(index)
    }

    pub fn send(&mut self, index: usize, bytes: &[u8]) -> io::Result<()> {
        self.children[index]
            .terminal_input
            .as_mut()
            .expect("interactive child")
            .write_all(bytes)
    }

    pub fn wait_output(
        &self,
        index: usize,
        deadline: Instant,
        matches: impl Fn(&[u8]) -> bool,
    ) -> io::Result<()> {
        let capture = &self.children[index].output;
        let mut bytes = capture.bytes.lock().expect("capture lock");
        loop {
            if matches(&bytes) {
                return Ok(());
            }
            if capture.drained.load(Ordering::SeqCst) {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "terminal closed before expected prompt",
                ));
            }
            if INTERRUPTED.load(Ordering::SeqCst) != 0 {
                return Err(io::Error::new(
                    io::ErrorKind::Interrupted,
                    "trial interrupted",
                ));
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "terminal prompt timed out",
                ));
            }
            bytes = capture
                .changed
                .wait_timeout(bytes, remaining.min(Duration::from_millis(100)))
                .expect("capture lock")
                .0;
        }
    }

    pub fn code(&mut self, index: usize) -> io::Result<Option<i32>> {
        if !self.children[index].held {
            return Err(io::Error::other("child already reaped"));
        }
        peek(self.children[index].child.id())
    }

    pub fn output(&self, index: usize) -> Zeroizing<Vec<u8>> {
        self.children[index]
            .output
            .bytes
            .lock()
            .expect("capture lock")
            .clone()
    }

    pub fn wait(&mut self, index: usize, timeout: Duration) -> io::Result<i32> {
        self.wait_for_exit(index, timeout, true)
    }

    pub fn wait_for_cleanup(&mut self, index: usize, timeout: Duration) -> io::Result<i32> {
        self.wait_for_exit(index, timeout, false)
    }

    fn wait_for_exit(
        &mut self,
        index: usize,
        timeout: Duration,
        interruptible: bool,
    ) -> io::Result<i32> {
        let end = Instant::now() + timeout;
        loop {
            if interruptible && INTERRUPTED.load(Ordering::SeqCst) != 0 {
                return Err(io::Error::new(
                    io::ErrorKind::Interrupted,
                    "trial interrupted",
                ));
            }
            if let Some(code) = self.code(index)?
                && self.children[index].output.drained.load(Ordering::SeqCst)
            {
                return Ok(code);
            }
            // A descendant may retain the pipe; stay bounded and interruptible.
            if Instant::now() >= end {
                return Err(io::Error::new(io::ErrorKind::TimedOut, "stage timed out"));
            }
            thread::sleep(Duration::from_millis(50));
        }
    }

    pub fn children(&self) -> Vec<(&'static str, u32)> {
        self.children
            .iter()
            .map(|c| (c.name, c.child.id()))
            .collect()
    }

    pub fn cleanup(&mut self) -> Cleanup {
        self.cleanup_inner(false)
    }

    /// Finite image checks already wait for their children and output.
    pub fn cleanup_completed(&mut self) -> Cleanup {
        self.cleanup_inner(true)
    }

    fn cleanup_inner(&mut self, skip_signals_if_completed: bool) -> Cleanup {
        let mut result = Cleanup {
            remaining_pids: vec![],
            inspection_failed: false,
            signal_failed: false,
            unverified_pids: vec![],
        };
        let groups: BTreeSet<_> = self
            .children
            .iter()
            .filter(|c| c.held)
            .map(|c| c.child.id() as i32)
            .collect();
        // A bounded observation for diagnostics, not a process-tracking service.
        let observed = match snapshot() {
            Ok(rows) => {
                let observed = descendants(&rows, &groups);
                // Exited leaders stay unreaped, pinning the owned groups until
                // the snapshot also confirms that no live descendants remain.
                if skip_signals_if_completed
                    && !rows.iter().any(|p| !p.zombie && observed.contains(&p.pid))
                    && self
                        .children
                        .iter()
                        .filter(|child| child.held)
                        .all(|child| {
                            child.output.drained.load(Ordering::SeqCst)
                                && matches!(peek(child.child.id()), Ok(Some(_)))
                        })
                {
                    self.reap(&mut result);
                    return result;
                }
                observed
            }
            Err(_) => {
                result.inspection_failed = true;
                BTreeSet::new()
            }
        };
        for signal in [Signal::SIGTERM, Signal::SIGKILL] {
            for owned in self.children.iter().filter(|child| child.held) {
                let pid = owned.child.id();
                let sent = signal_held_group(
                    owned.held,
                    || peek(pid),
                    || match killpg(Pid::from_raw(pid as i32), signal) {
                        Ok(()) | Err(nix::errno::Errno::ESRCH) => Ok(()),
                        // macOS can return EPERM for a group containing only
                        // unreaped zombies. This check can only suppress an
                        // error; it never authorizes signalling another PID.
                        Err(nix::errno::Errno::EPERM)
                            if !snapshot()?
                                .iter()
                                .any(|p| p.group == pid as i32 && !p.zombie) =>
                        {
                            Ok(())
                        }
                        Err(error) => Err(io::Error::other(error)),
                    },
                );
                if sent.is_err() {
                    result.signal_failed = true;
                }
            }
            if signal == Signal::SIGTERM {
                println!("trial_cleanup_started");
            }
            // Keep every direct child unreaped throughout TERM and KILL, even
            // when observation says it exited. No ps snapshot authorizes killpg.
            thread::sleep(Duration::from_secs(2));
        }
        match snapshot() {
            Ok(rows) => {
                for p in rows.iter().filter(|p| !p.zombie) {
                    if groups.contains(&p.group) || observed.contains(&p.pid) {
                        result.remaining_pids.push(p.pid);
                        if !groups.contains(&p.group) {
                            result.unverified_pids.push(p.pid);
                        }
                    }
                }
            }
            Err(_) => result.inspection_failed = true,
        }
        self.reap(&mut result);
        result
    }

    fn reap(&mut self, result: &mut Cleanup) {
        // This is the only reaping point. No later signal is allowed, even if a
        // caller retries cleanup or a recorded numeric PID is reused.
        for owned in &mut self.children {
            if !owned.held {
                continue;
            }
            match peek(owned.child.id()) {
                Ok(Some(_)) => {
                    owned.held = false;
                    if owned.child.wait().is_err() {
                        result.inspection_failed = true;
                    }
                }
                Ok(None) => {
                    result.remaining_pids.push(owned.child.id() as i32);
                }
                Err(_) => {
                    owned.held = false;
                    result.inspection_failed = true;
                }
            }
        }
        result.remaining_pids.sort_unstable();
        result.remaining_pids.dedup();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleanup_reaches_descendants_after_group_leader_exits_and_spares_others() {
        let mut owned = Processes::default();
        let mut unrelated = Command::new("/bin/sleep")
            .arg("30")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut cmd = Command::new("/bin/sh");
        cmd.env_clear()
            .env("PATH", "/usr/bin:/bin")
            .args(["-c", "trap '' TERM; sleep 30 >/dev/null 2>&1 & exit 0"]);
        let index = owned
            .spawn(&mut cmd, "orphan-fixture", None, false, false)
            .unwrap();
        assert_eq!(owned.wait(index, Duration::from_secs(3)).unwrap(), 0);
        let result = owned.cleanup_completed();
        assert!(!result.inspection_failed);
        assert!(!result.signal_failed);
        assert!(
            result.remaining_pids.is_empty(),
            "{:?}",
            result.remaining_pids
        );
        assert!(unrelated.try_wait().unwrap().is_none());
        unrelated.kill().unwrap();
        unrelated.wait().unwrap();
    }

    #[test]
    fn exit_after_observation_keeps_the_child_waitable_until_cleanup() {
        let mut child = Command::new("/bin/sh")
            .args(["-c", "read line; exit 0"])
            .process_group(0)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let pid = child.id();
        assert_eq!(peek(pid).unwrap(), None);
        // The child exits immediately after that observation. Do not reap it.
        child.stdin.take().unwrap().write_all(b"done\n").unwrap();
        let mut owned = Processes::default();
        owned.children.push(OwnedChild {
            child,
            name: "exit-race",
            held: true,
            output: Arc::new(Capture {
                drained: AtomicBool::new(true),
                ..Capture::default()
            }),
            terminal_input: None,
        });
        assert_eq!(owned.wait(0, Duration::from_secs(3)).unwrap(), 0);
        assert_eq!(peek(pid).unwrap(), Some(0));
        let result = owned.cleanup();
        assert!(!result.signal_failed);
        assert!(result.remaining_pids.is_empty());
        assert!(peek(pid).is_err());
    }

    #[test]
    fn reused_pid_or_lost_child_ownership_never_authorizes_a_signal() {
        let sent = AtomicBool::new(false);
        // A saved PID now belongs to another process: the old child was reaped.
        assert!(
            signal_held_group(
                false,
                || panic!("released child must not be probed"),
                || {
                    sent.store(true, Ordering::SeqCst);
                    Ok(())
                }
            )
            .is_err()
        );
        // Even with a stale held flag, the kernel's ECHILD wins over any ps data.
        assert!(
            signal_held_group(
                true,
                || Err(io::Error::from_raw_os_error(
                    nix::errno::Errno::ECHILD as i32
                )),
                || {
                    sent.store(true, Ordering::SeqCst);
                    Ok(())
                }
            )
            .is_err()
        );
        assert!(!sent.load(Ordering::SeqCst));
    }

    #[test]
    fn captured_output_is_complete_and_cleanup_handles_multiple_groups() {
        let mut owned = Processes::default();
        for terminal in [false, true] {
            let mut cmd = Command::new("/bin/sh");
            cmd.env_clear()
                .args(["-c", "printf 'node\\nprivate-input\\n'"]);
            let index = owned
                .spawn(&mut cmd, "capture", None, true, terminal)
                .unwrap();
            assert_eq!(owned.wait(index, Duration::from_secs(3)).unwrap(), 0);
            let text = String::from_utf8(owned.output(index).to_vec()).unwrap();
            assert!(text.contains("private-input"));
            assert_eq!(text.lines().count(), 2);
        }
        assert!(owned.cleanup().remaining_pids.is_empty());
    }
}
