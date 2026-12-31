//! Disposable controlling terminals for native session tests.

use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    fs::{Mode, OFlags, open},
    io::{FdFlags, fcntl_setfd},
    pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt},
};
use std::{
    io::{self, BufRead as _, BufReader, Read, Write as _},
    os::fd::OwnedFd,
    os::unix::{fs::PermissionsExt as _, net::UnixListener, process::CommandExt as _},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    time::{Duration, Instant},
};

pub(crate) struct TerminalPeer {
    pub(crate) child: Child,
    pub(crate) output: BufReader<ChildStdout>,
    pub(crate) master: Option<OwnedFd>,
}

impl TerminalPeer {
    pub(crate) fn spawn(mode: &str, socket: Option<&Path>) -> Self {
        Self::spawn_with_config(mode, socket, None)
    }

    pub(crate) fn spawn_with_config(
        mode: &str,
        socket: Option<&Path>,
        claude_config: Option<&Path>,
    ) -> Self {
        let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
        fcntl_setfd(&master, FdFlags::CLOEXEC).unwrap();
        grantpt(&master).unwrap();
        unlockpt(&master).unwrap();
        let slave = ptsname(&master, Vec::new()).unwrap();
        let mut command = Command::new("/bin/sh");
        command
            .args(["-c", "trap '' HUP; exec \"$@\"", "terminal-fixture"])
            .arg(std::env::current_exe().unwrap())
            .args(["--exact", "test_terminal::entry", "--nocapture"])
            .env("AZAMI_TEST_TERMINAL_SLAVE", slave.to_str().unwrap())
            .env("AZAMI_TEST_TERMINAL_MODE", mode)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        if let Some(socket) = socket {
            command.env("AZAMI_TEST_TERMINAL_SOCKET", socket);
        }
        if let Some(config) = claude_config {
            command.env("CLAUDE_CONFIG_DIR", config);
        }
        #[cfg(target_os = "linux")]
        if matches!(mode, "idle" | "accept") {
            // The observer finds the slave through the foreground process's stdio.
            let terminal = open(
                Path::new(slave.to_str().unwrap()),
                OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .unwrap();
            command.stderr(Stdio::from(terminal));
        }
        let mut child = command.spawn().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            output,
            master: Some(master),
        }
    }

    pub(crate) fn input(&mut self) -> ChildStdin {
        self.child.stdin.take().unwrap()
    }

    pub(crate) fn ready(&mut self) -> Vec<u32> {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if self.output.buffer().is_empty() {
                let remaining = deadline.saturating_duration_since(Instant::now());
                let budget = Timespec {
                    tv_sec: remaining.as_secs().try_into().unwrap(),
                    tv_nsec: remaining.subsec_nanos().into(),
                };
                let mut wait = [PollFd::new(self.output.get_ref(), PollFlags::IN)];
                assert_ne!(
                    rustix::io::retry_on_intr(|| poll(&mut wait, Some(&budget))).unwrap(),
                    0,
                    "controlling terminal readiness deadline"
                );
            }
            let mut line = String::new();
            assert_ne!(
                self.output.read_line(&mut line).unwrap(),
                0,
                "controlling terminal fixture exited"
            );
            if let Some(ids) = line.strip_prefix("fixture-ready ") {
                return ids
                    .split_whitespace()
                    .map(|id| id.parse().unwrap())
                    .collect();
            }
        }
    }
}

impl Drop for TerminalPeer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        drop(self.master.take());
    }
}

fn read_signal(input: &mut impl Read) -> bool {
    input.read(&mut [0]).unwrap() != 0
}

#[test]
fn entry() {
    let Some(slave) = std::env::var_os("AZAMI_TEST_TERMINAL_SLAVE") else {
        return;
    };
    let mode = std::env::var("AZAMI_TEST_TERMINAL_MODE").unwrap();
    let pid = rustix::process::setsid().unwrap();
    let terminal = open(
        PathBuf::from(slave),
        OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .unwrap();
    rustix::process::ioctl_tiocsctty(&terminal).unwrap();
    let mut input = io::stdin().lock();
    match mode.as_str() {
        "replace" => {
            use nix::sys::signal::{SigSet, SigmaskHow, Signal, pthread_sigmask};
            let mut ignored = SigSet::empty();
            ignored.add(Signal::SIGTTOU);
            pthread_sigmask(SigmaskHow::SIG_BLOCK, Some(&ignored), None).unwrap();
            for _ in 0..2 {
                let mut foreground = Command::new("/bin/sh")
                    .args(["-c", "read -r _"])
                    .stdin(Stdio::piped())
                    .process_group(0)
                    .spawn()
                    .unwrap();
                let group =
                    rustix::process::Pid::from_raw(foreground.id().try_into().unwrap()).unwrap();
                rustix::termios::tcsetpgrp(&terminal, group).unwrap();
                println!("fixture-ready {} {}", pid.as_raw_nonzero(), foreground.id());
                let more = read_signal(&mut input);
                foreground.kill().unwrap();
                foreground.wait().unwrap();
                if !more {
                    break;
                }
            }
        }
        "idle" => {
            println!("fixture-ready {}", pid.as_raw_nonzero());
            let _ = read_signal(&mut input);
        }
        "capture" | "accept" => {
            let path = PathBuf::from(std::env::var_os("AZAMI_TEST_TERMINAL_SOCKET").unwrap());
            let listener = UnixListener::bind(&path).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
            listener.set_nonblocking(true).unwrap();
            println!("fixture-ready {}", pid.as_raw_nonzero());
            if mode == "capture" {
                let _ = read_signal(&mut input);
                while let Ok((mut stream, _)) = listener.accept() {
                    io::copy(&mut stream, &mut io::stdout()).unwrap();
                }
                io::stdout().flush().unwrap();
                // Leave only the captured bytes on the control stream.
                std::process::exit(0);
            }
            // Keep accepted peers alive until teardown so the observer can read their credentials.
            let mut peers = Vec::new();
            loop {
                let control = io::stdin();
                let mut descriptors = [
                    PollFd::new(&control, PollFlags::IN),
                    PollFd::new(&listener, PollFlags::IN),
                ];
                rustix::io::retry_on_intr(|| poll(&mut descriptors, None)).unwrap();
                if !descriptors[0].revents().is_empty() {
                    break;
                }
                while let Ok((stream, _)) = listener.accept() {
                    peers.push(stream);
                }
            }
        }
        _ => panic!("unexpected terminal fixture mode {mode}"),
    }
}
