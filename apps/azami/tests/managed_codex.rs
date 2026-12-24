#![cfg(any(target_os = "macos", target_os = "linux"))]

use std::{
    fs,
    io::{self, Read as _},
    os::unix::{net::UnixListener, process::CommandExt as _},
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
use tokio::signal::unix::{Signal as ChildChanges, SignalKind, signal};

#[path = "support/pairing_terminal.rs"]
#[allow(dead_code)]
mod pairing_terminal;

#[test]
fn dedicated_codex_restores_foreground_and_termios_after_suspend() {
    for stop in ["group", "cooperative", "tui"] {
        let directory = tempfile::tempdir().unwrap();
        let mut terminal = pairing_terminal::Terminal::new();
        let mut supervisor = start_fixture(directory.path(), &terminal, "FIXTURE_STOP", stop);
        terminal.wait_output(&mut supervisor, "Fixture launcher resumed");
        terminal.send(b"x");
        terminal.wait_output(&mut supervisor, "Fixture launcher exited");
        assert!(
            pairing_terminal::finish_with(supervisor, |until| {
                terminal.read_output(&mut Vec::new(), until);
            })
            .status
            .success()
        );
    }
}

#[test]
fn dedicated_codex_reports_app_server_failure_after_restoring_the_terminal() {
    for failure in ["fresh", "resume"] {
        let directory = tempfile::tempdir().unwrap();
        let mut terminal = pairing_terminal::Terminal::new();
        let mut supervisor = start_fixture(directory.path(), &terminal, "FIXTURE_FAILURE", failure);
        if failure == "resume" {
            let before = terminal.wait_output(&mut supervisor, "Fixture failing TUI ready");
            assert!(
                !before.contains("invalid fixture configuration"),
                "{before}"
            );
            fs::write(directory.path().join("fail"), []).unwrap();
        }
        let output = terminal.wait_output(&mut supervisor, "Fixture launcher failed and restored");
        assert!(output.contains("exit status: 43"), "{output}");
        assert!(output.contains("invalid fixture configuration"), "{output}");
        assert!(output.contains("Check the Codex configuration"), "{output}");
        assert_eq!(
            output.matches("invalid fixture configuration").count(),
            1,
            "{output}"
        );
        assert!(pairing_terminal::finish(supervisor).status.success());
    }
}

fn start_fixture(
    directory: &Path,
    terminal: &pairing_terminal::Terminal,
    mode: &str,
    value: &str,
) -> Child {
    executable_fixture::write_executable(
        directory.join("codex"),
        r#"#!/bin/sh
export FIXTURE_MODE="$1"
export FIXTURE_ADDRESS="${3-}"
exec "$FIXTURE_TEST" --exact codex_fixture_process --nocapture
"#,
        0o700,
    );
    let executable = std::env::current_exe().unwrap();
    Command::new(&executable)
        .args(["--exact", "codex_fixture_supervisor", "--nocapture"])
        .env_clear()
        .env("FIXTURE_TEST", &executable)
        .env("FIXTURE_AZAMI", env!("CARGO_BIN_EXE_azami"))
        .env(mode, value)
        .env("HOME", directory)
        .env("PATH", directory)
        .current_dir(directory)
        .stdin(Stdio::from(terminal.slave.try_clone().unwrap()))
        .stdout(Stdio::from(terminal.slave.try_clone().unwrap()))
        .stderr(Stdio::from(terminal.slave.try_clone().unwrap()))
        .spawn()
        .unwrap()
}

#[tokio::test]
async fn codex_fixture_supervisor() {
    if std::env::var_os("FIXTURE_AZAMI").is_none() {
        return;
    }
    let failure = std::env::var("FIXTURE_FAILURE").ok();
    let invocation = match failure.as_deref() {
        Some("fresh") => r#"kill -STOP "$$"; exec "$FIXTURE_AZAMI" --lang en agent create codex"#,
        Some("resume") => {
            r#"kill -STOP "$$"; exec "$FIXTURE_AZAMI" --lang en agent create codex -- resume 12345678-1234-4234-8234-123456789abc"#
        }
        _ => r#"kill -STOP "$$"; exec "$FIXTURE_AZAMI" agent create codex -- fixture"#,
    };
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
    let mut child_changes = signal(SignalKind::child()).unwrap();
    let child = Command::new("/bin/sh")
        .args(["-c", invocation])
        .process_group(0)
        .spawn()
        .unwrap();
    let mut job = FixtureJob::new(child);
    job.wait_stopped(&mut child_changes, "initial shell stop")
        .await;
    set_foreground(shell, job.launcher);
    kill_process(job.launcher, Signal::CONT).unwrap();
    if let Some(failure) = failure {
        if failure == "resume" {
            wait_for("failing Codex TUI readiness", || {
                Path::new("ready").exists().then_some(())
            });
            job.codex = Some(tcgetpgrp(&tty).unwrap());
            println!("Fixture failing TUI ready");
        }
        assert!(!job.exit_status().success());
        assert_eq!(modes(), original);
        println!("Fixture launcher failed and restored");
        return;
    }
    let stop = std::env::var("FIXTURE_STOP").unwrap();
    println!("Codex PTY fixture stop: {stop}");
    let tui = wait_for("Codex TUI readiness", || {
        let pid = fs::read_to_string("ready").ok()?.parse().ok()?;
        Pid::from_raw(pid)
    });
    let codex = tcgetpgrp(&tty).unwrap();
    assert_ne!(codex, shell);
    assert_ne!(codex, job.launcher);
    job.codex = Some(codex);
    let raw = modes();
    assert!(!raw.0.contains(LocalModes::ICANON));
    match stop.as_str() {
        "group" => kill_process_group(codex, Signal::STOP).unwrap(),
        "cooperative" => fs::write("stop", b"").unwrap(),
        "tui" => kill_process(tui, Signal::STOP).unwrap(),
        _ => unreachable!("unknown fixture stop"),
    }
    job.wait_stopped(&mut child_changes, "Codex foreground stop")
        .await;
    assert_eq!(tcgetpgrp(&tty).unwrap(), job.launcher);
    set_foreground(job.launcher, shell);
    assert_eq!(modes(), original);
    kill_process(job.launcher, Signal::CONT).unwrap();
    job.wait_stopped(
        &mut child_changes,
        "launcher stop after background continue",
    )
    .await;
    assert_eq!(tcgetpgrp(&tty).unwrap(), shell);
    set_foreground(shell, job.launcher);
    kill_process(job.launcher, Signal::CONT).unwrap();
    wait_for("Codex foreground and raw mode after continue", || {
        (tcgetpgrp(&tty) == Ok(codex) && modes() == raw).then_some(())
    });
    println!("Fixture launcher resumed");

    job.wait_exit();
    assert_eq!(modes(), original);
    println!("Fixture launcher exited");
}

#[test]
fn codex_fixture_process() {
    match std::env::var("FIXTURE_MODE").as_deref() {
        Ok("app-server") => {
            let failure = std::env::var("FIXTURE_FAILURE").ok();
            if failure.as_deref() == Some("fresh") {
                fail_app_server();
            }
            let address = std::env::var("FIXTURE_ADDRESS").unwrap();
            let _listener = UnixListener::bind(address.strip_prefix("unix://").unwrap()).unwrap();
            if failure.as_deref() == Some("resume") {
                wait_for("App Server failure request", || {
                    Path::new("fail").exists().then_some(())
                });
                fail_app_server();
            }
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
            fs::write("ready", std::process::id().to_string()).unwrap();

            if std::env::var("FIXTURE_STOP").as_deref() == Ok("cooperative") {
                wait_for("cooperative stop request", || {
                    Path::new("stop").exists().then_some(())
                });
                tcsetattr(&tty, OptionalActions::Now, &original).unwrap();
                kill_process_group(getpgrp(), Signal::TSTP).unwrap();
                tcsetattr(&tty, OptionalActions::Now, &raw).unwrap();
            }
            let mut key = [0];
            tty.read_exact(&mut key).unwrap();
            assert_eq!(key, *b"x");
            tcsetattr(&tty, OptionalActions::Now, &original).unwrap();
        }
        _ => {}
    }
}

fn fail_app_server() -> ! {
    eprintln!("invalid fixture configuration");
    std::process::exit(43)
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

fn wait_for<T>(phase: &str, mut check: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(result) = check() {
            return result;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {phase}");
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

    async fn wait_stopped(&mut self, child_changes: &mut ChildChanges, phase: &str) {
        // Darwin can make the stopped status waitable before suspending the task.
        // Its stop SIGCHLD follows suspension, when SIGCONT can take effect.
        let (_, status) = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                child_changes
                    .recv()
                    .await
                    .expect("receive child status change");
                let status = rustix::io::retry_on_intr(|| {
                    waitpid(
                        Some(self.launcher),
                        WaitOptions::NOHANG | WaitOptions::UNTRACED,
                    )
                })
                .unwrap();
                if let Some(status) = status {
                    break status;
                }
            }
        })
        .await
        .unwrap_or_else(|_| panic!("timed out waiting for {phase}"));
        self.exited = !status.stopped();
        assert!(!self.exited, "launcher exited before stopping: {status:?}");
    }

    fn wait_exit(&mut self) {
        let status = self.exit_status();
        assert!(status.success(), "{status}");
    }

    fn exit_status(&mut self) -> std::process::ExitStatus {
        let status = wait_for("launcher exit", || self.child.try_wait().unwrap());
        self.exited = true;
        status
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

#[cfg(unix)]
#[path = "../../../tests/support/executable.rs"]
mod executable_fixture;
