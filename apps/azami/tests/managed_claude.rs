#![cfg(any(target_os = "macos", target_os = "linux"))]

use std::{
    fs, io,
    os::unix::process::{CommandExt as _, ExitStatusExt as _},
    path::Path,
    process::{Child, Command, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};

use rustix::{
    fs::{OFlags, fcntl_getfl},
    process::{ioctl_tiocsctty, setsid},
    termios::{LocalModes, tcgetattr},
};

#[path = "support/pairing_terminal.rs"]
#[allow(dead_code)]
mod pairing_terminal;

#[path = "support/managed_claude.rs"]
mod managed_claude_support;

#[test]
fn managed_claude_retains_its_terminal_without_herdr() {
    let directory = tempfile::tempdir().unwrap();
    let sockets = managed_claude_support::StartupSockets(directory.path().join("startup-sockets"));
    let mut terminal = pairing_terminal::Terminal::new();
    let original = tcgetattr(&terminal.slave).unwrap();
    let mut parent = start_fixture(directory.path(), &sockets.0, &terminal);
    terminal.wait_output(&mut parent, "Fixture Claude child ready");
    terminal.send(b"/exit\n");
    let output = terminal.wait_output(&mut parent, "Press Ctrl+C to leave.");
    assert!(output.contains("Claude Code startup verified."), "{output}");
    let restored = tcgetattr(&terminal.slave).unwrap();
    assert_eq!(restored.local_modes, original.local_modes);
    assert_eq!(restored.input_modes, original.input_modes);
    assert_eq!(restored.output_modes, original.output_modes);
    assert_eq!(restored.control_modes, original.control_modes);
    assert!(restored.local_modes.contains(LocalModes::ECHO));
    assert!(
        !fcntl_getfl(&terminal.slave)
            .unwrap()
            .contains(OFlags::NONBLOCK)
    );
    assert!(parent.try_wait().unwrap().is_none());

    terminal.send(b"\x03");
    // Close the private terminal before reaping its session leader.
    drop(terminal);
    finish_closed_terminal(parent);
}

#[test]
fn closing_a_started_claude_window_leaves_no_startup_directory() {
    let directory = tempfile::tempdir().unwrap();
    let sockets = managed_claude_support::StartupSockets(directory.path().join("startup-sockets"));
    let mut terminal = pairing_terminal::Terminal::new();
    let mut parent = start_fixture(directory.path(), &sockets.0, &terminal);
    terminal.wait_output(&mut parent, "Fixture Claude child ready");
    let socket = fs::read_to_string(&sockets.0).unwrap();
    let startup_directory = Path::new(socket.trim()).parent().unwrap();

    // The hook can see EOF before the launcher drops the startup directory.
    let deadline = Instant::now() + Duration::from_secs(5);
    while startup_directory.exists() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(30));
    }
    let gone_before_hangup = !startup_directory.exists();

    drop(terminal);
    let exit = finish_closed_terminal(parent);
    assert_eq!(exit.signal(), Some(nix::libc::SIGHUP));
    assert!(
        gone_before_hangup,
        "startup directory survived until hangup"
    );
}

fn start_fixture(directory: &Path, sockets: &Path, terminal: &pairing_terminal::Terminal) -> Child {
    let bin = directory.join("bin");
    fs::create_dir(&bin).unwrap();
    let claude = bin.join("claude");
    executable_fixture::write_executable(
        &claude,
        r#"#!/bin/sh
set -eu
test "$1" = --session-id
test "$3" = --settings
case "$4" in *SessionStart*startup*) ;; *) exit 2 ;; esac
printf '%s\n' "$AZAMI_MANAGED_CLAUDE_START_SOCKET" >> "$FIXTURE_STARTUP_SOCKETS"
printf '{"hook_event_name":"SessionStart","source":"startup","session_id":"%s"}' "$2" |
    "$FIXTURE_AZAMI" --azami-managed-claude-start
stty -echo
printf 'Fixture Claude child ready\n'
IFS= read -r line
test "$line" = /exit
"#,
        0o700,
    );
    Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "managed_claude_fixture_terminal_entry",
            "--nocapture",
        ])
        .env_clear()
        .env("FIXTURE_AZAMI", env!("CARGO_BIN_EXE_azami"))
        .env("FIXTURE_STARTUP_SOCKETS", sockets)
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .env("HOME", directory)
        .env("XDG_RUNTIME_DIR", directory)
        .current_dir(directory)
        .stdin(Stdio::from(terminal.slave.try_clone().unwrap()))
        .stdout(Stdio::from(terminal.slave.try_clone().unwrap()))
        .stderr(Stdio::from(terminal.slave.try_clone().unwrap()))
        .spawn()
        .unwrap()
}

fn finish_closed_terminal(mut parent: Child) -> ExitStatus {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(status) = parent.try_wait().unwrap() {
            return status;
        }
        if Instant::now() >= deadline {
            parent.kill().unwrap();
            parent.wait().unwrap();
            panic!("The launcher did not exit after the terminal closed");
        }
        thread::sleep(Duration::from_millis(30));
    }
}

#[test]
fn managed_claude_fixture_terminal_entry() {
    if let Some(binary) = std::env::var_os("FIXTURE_AZAMI") {
        setsid().unwrap();
        ioctl_tiocsctty(io::stdin()).unwrap();
        panic!(
            "{}",
            Command::new(binary)
                .args(["agent", "create", "claude"])
                .exec()
        );
    }
}

#[cfg(unix)]
#[path = "../../../tests/support/executable.rs"]
mod executable_fixture;
