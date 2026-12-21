#![cfg(any(target_os = "macos", target_os = "linux"))]

use std::{
    fs,
    io::{self, Read as _, Write as _},
    os::unix::{fs::PermissionsExt as _, net::UnixListener, process::CommandExt as _},
    path::Path,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use nix::sys::signal::{SigSet, SigmaskHow, Signal as NixSignal, pthread_sigmask};
use rustix::{
    process::{
        Pid, Signal, WaitOptions, getpgrp, ioctl_tiocsctty, kill_process, kill_process_group,
        setsid, waitpid,
    },
    termios::{LocalModes, OptionalActions, tcgetattr, tcgetpgrp, tcsetattr, tcsetpgrp},
};

#[path = "support/pairing_terminal.rs"]
#[allow(dead_code)]
mod pairing_terminal;

const DISABLE_REPORTS: &str = "\x1b[?2004l\x1b[?1004l";
const ENABLE_REPORTS: &str = "\x1b[?2004h\x1b[?1004h";
const MASK_KEYS: &str = "\x1b[>0u";
const PUSH_KEYS: &str = "\x1b[>5u";
const POP_KEYS: &str = "\x1b[<u";

#[test]
fn dedicated_codex_yields_and_restores_input_reporting() {
    for cooperative in [false, true] {
        let directory = tempfile::tempdir().unwrap();
        let fake = directory.path().join("codex");
        fs::write(
            &fake,
            r#"#!/bin/sh
export FIXTURE_MODE="$1"
export FIXTURE_ADDRESS="${3-}"
exec "$FIXTURE_TEST" --exact codex_fixture_process --nocapture
"#,
        )
        .unwrap();
        fs::set_permissions(&fake, fs::Permissions::from_mode(0o700)).unwrap();
        let mut terminal = pairing_terminal::Terminal::new();
        let executable = std::env::current_exe().unwrap();
        let mut supervisor = Command::new(&executable)
            .args(["--exact", "codex_fixture_supervisor", "--nocapture"])
            .env_clear()
            .env("FIXTURE_TEST", &executable)
            .env("FIXTURE_AZAMI", env!("CARGO_BIN_EXE_azami"))
            .env("FIXTURE_COOPERATIVE", if cooperative { "1" } else { "0" })
            .env("HOME", directory.path())
            .env("PATH", directory.path())
            .current_dir(directory.path())
            .stdin(Stdio::from(terminal.slave.try_clone().unwrap()))
            .stdout(Stdio::from(terminal.slave.try_clone().unwrap()))
            .stderr(Stdio::from(terminal.slave.try_clone().unwrap()))
            .spawn()
            .unwrap();
        let stopped = terminal.wait_output(&mut supervisor, "Fixture shell has the terminal");
        let handoff = stopped.split_once("Fixture Codex ready").unwrap().1;

        // Drain the suspend output before giving the terminal back to the job.
        fs::write(directory.path().join("continue"), b"").unwrap();
        let resumed = terminal.wait_output(&mut supervisor, "Fixture launcher resumed");
        let mut resume = resumed;
        if cooperative && !resume.contains("Fixture Codex restored") {
            resume.push_str(&terminal.wait_output(&mut supervisor, "Fixture Codex restored"));
        }
        terminal.send(b"x");
        terminal.wait_output(&mut supervisor, "Fixture launcher exited");
        assert!(
            pairing_terminal::finish_with(supervisor, || {
                terminal.output();
            })
            .status
            .success()
        );
        assert_eq!(handoff.matches(DISABLE_REPORTS).count(), 1, "{handoff:?}");
        assert_eq!(
            handoff.matches(MASK_KEYS).count(),
            usize::from(!cooperative),
            "{handoff:?}"
        );
        assert_eq!(
            handoff.matches(POP_KEYS).count(),
            usize::from(cooperative),
            "{handoff:?}"
        );
        assert_eq!(resume.matches(ENABLE_REPORTS).count(), 1, "{resume:?}");
        assert_eq!(
            resume.matches(PUSH_KEYS).count(),
            usize::from(cooperative),
            "{resume:?}"
        );
        assert_eq!(
            resume.matches(POP_KEYS).count(),
            usize::from(!cooperative),
            "{resume:?}"
        );
    }
}

#[test]
fn codex_fixture_supervisor() {
    if std::env::var_os("FIXTURE_AZAMI").is_none() {
        return;
    }
    let tty = io::stdin();
    let shell = setsid().unwrap();
    ioctl_tiocsctty(&tty).unwrap();
    let modes = || {
        let mode = tcgetattr(&tty).unwrap();
        (
            mode.local_modes - LocalModes::PENDIN,
            mode.input_modes,
            mode.output_modes,
            mode.control_modes,
        )
    };
    let original = modes();
    let child = Command::new("/bin/sh")
        .args([
            "-c",
            r#"kill -STOP "$$"; exec "$FIXTURE_AZAMI" agent run codex -- fixture"#,
        ])
        .process_group(0)
        .spawn()
        .unwrap();
    let mut job = FixtureJob::new(child);
    job.wait_stopped();
    set_foreground(shell, job.launcher);
    kill_process(job.launcher, Signal::CONT).unwrap();
    wait_for(|| Path::new("ready").exists().then_some(()));
    let codex = tcgetpgrp(&tty).unwrap();
    assert_ne!(codex, shell);
    assert_ne!(codex, job.launcher);
    job.codex = Some(codex);
    if std::env::var("FIXTURE_COOPERATIVE").as_deref() == Ok("0") {
        kill_process_group(codex, Signal::STOP).unwrap();
    } else {
        fs::write("stop", b"").unwrap();
    }
    job.wait_stopped();
    assert_eq!(tcgetpgrp(&tty).unwrap(), job.launcher);
    set_foreground(job.launcher, shell);
    assert_eq!(modes(), original);
    println!("Fixture shell has the terminal");

    wait_for(|| Path::new("continue").exists().then_some(()));
    kill_process(job.launcher, Signal::CONT).unwrap();
    job.wait_stopped();
    assert_eq!(tcgetpgrp(&tty).unwrap(), shell);
    set_foreground(shell, job.launcher);
    kill_process(job.launcher, Signal::CONT).unwrap();
    wait_for(|| (tcgetpgrp(&tty) == Ok(codex)).then_some(()));
    println!("Fixture launcher resumed");

    job.wait_exit();
    assert_eq!(modes(), original);
    println!("Fixture launcher exited");
}

#[test]
fn codex_fixture_process() {
    match std::env::var("FIXTURE_MODE").as_deref() {
        Ok("app-server") => {
            let address = std::env::var("FIXTURE_ADDRESS").unwrap();
            let _listener = UnixListener::bind(address.strip_prefix("unix://").unwrap()).unwrap();
            loop {
                thread::park();
            }
        }
        Ok("--remote") => {
            let mut tty = io::stdin().lock();
            let original = tcgetattr(&tty).unwrap();
            let mut raw = original.clone();
            raw.make_raw();
            tcsetattr(&tty, OptionalActions::Now, &raw).unwrap();
            print!("{ENABLE_REPORTS}{PUSH_KEYS}Fixture Codex ready");
            io::stdout().flush().unwrap();
            fs::write("ready", b"").unwrap();

            if std::env::var("FIXTURE_COOPERATIVE").as_deref() == Ok("1") {
                wait_for(|| Path::new("stop").exists().then_some(()));
                print!("{DISABLE_REPORTS}{POP_KEYS}");
                io::stdout().flush().unwrap();
                tcsetattr(&tty, OptionalActions::Now, &original).unwrap();
                kill_process_group(getpgrp(), Signal::TSTP).unwrap();
                tcsetattr(&tty, OptionalActions::Now, &raw).unwrap();
                print!("{ENABLE_REPORTS}{PUSH_KEYS}Fixture Codex restored");
                io::stdout().flush().unwrap();
            }
            assert!(
                !tcgetattr(&tty)
                    .unwrap()
                    .local_modes
                    .contains(LocalModes::ICANON)
            );
            let mut key = [0];
            tty.read_exact(&mut key).unwrap();
            assert_eq!(key, *b"x");
            print!("{DISABLE_REPORTS}{POP_KEYS}");
            io::stdout().flush().unwrap();
            tcsetattr(&tty, OptionalActions::Now, &original).unwrap();
        }
        _ => {}
    }
}

fn set_foreground(previous: Pid, next: Pid) {
    let tty = io::stdin();
    assert_eq!(tcgetpgrp(&tty).unwrap(), previous);
    let mut blocked = SigSet::empty();
    blocked.add(NixSignal::SIGTTOU);
    let mut saved = SigSet::empty();
    pthread_sigmask(SigmaskHow::SIG_BLOCK, Some(&blocked), Some(&mut saved)).unwrap();
    let result = tcsetpgrp(&tty, next);
    pthread_sigmask(SigmaskHow::SIG_SETMASK, Some(&saved), None).unwrap();
    result.unwrap();
}

fn wait_for<T>(mut check: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(result) = check() {
            return result;
        }
        assert!(Instant::now() < deadline, "fixture did not make progress");
        thread::sleep(Duration::from_millis(10));
    }
}

struct FixtureJob {
    child: Child,
    launcher: Pid,
    codex: Option<Pid>,
    exited: bool,
}

impl FixtureJob {
    fn new(child: Child) -> Self {
        let launcher = Pid::from_raw(child.id().try_into().unwrap()).unwrap();
        Self {
            child,
            launcher,
            codex: None,
            exited: false,
        }
    }

    fn wait_stopped(&mut self) {
        let (_, status) = wait_for(|| {
            waitpid(
                Some(self.launcher),
                WaitOptions::NOHANG | WaitOptions::UNTRACED,
            )
            .unwrap()
        });
        self.exited = !status.stopped();
        assert!(!self.exited, "launcher exited before stopping: {status:?}");
    }

    fn wait_exit(&mut self) {
        let status = wait_for(|| self.child.try_wait().unwrap());
        self.exited = true;
        assert!(status.success(), "{status}");
    }
}

impl Drop for FixtureJob {
    fn drop(&mut self) {
        if !self.exited {
            if let Some(group) = self.codex {
                let _ = kill_process_group(group, Signal::KILL);
            }
            let _ = kill_process(self.launcher, Signal::CONT);
            let deadline = Instant::now() + Duration::from_secs(1);
            while Instant::now() < deadline {
                if matches!(self.child.try_wait(), Ok(Some(_))) {
                    return;
                }
                thread::sleep(Duration::from_millis(10));
            }
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}
