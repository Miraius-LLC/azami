#![cfg(any(target_os = "macos", target_os = "linux"))]

use std::{
    fs, io,
    os::unix::process::CommandExt as _,
    process::{Command, Stdio},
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

#[test]
fn managed_claude_retains_its_terminal_without_herdr() {
    let directory = tempfile::tempdir().unwrap();
    let bin = directory.path().join("bin");
    fs::create_dir(&bin).unwrap();
    let claude = bin.join("claude");
    executable_fixture::write_executable(
        &claude,
        r#"#!/bin/sh
set -eu
test "$1" = --session-id
test "$3" = --settings
case "$4" in *SessionStart*startup*) ;; *) exit 2 ;; esac
printf '{"hook_event_name":"SessionStart","source":"startup","session_id":"%s"}' "$2" |
    "$FIXTURE_AZAMI" --azami-managed-claude-start
stty -echo
printf 'Fixture Claude child ready\n'
IFS= read -r line
test "$line" = /exit
"#,
        0o700,
    );
    let mut terminal = pairing_terminal::Terminal::new();
    let original = tcgetattr(&terminal.slave).unwrap();
    let mut parent = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "managed_claude_fixture_terminal_entry",
            "--nocapture",
        ])
        .env_clear()
        .env("FIXTURE_AZAMI", env!("CARGO_BIN_EXE_azami"))
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .env("HOME", directory.path())
        .env("XDG_RUNTIME_DIR", directory.path())
        .current_dir(directory.path())
        .stdin(Stdio::from(terminal.slave.try_clone().unwrap()))
        .stdout(Stdio::from(terminal.slave.try_clone().unwrap()))
        .stderr(Stdio::from(terminal.slave.try_clone().unwrap()))
        .spawn()
        .unwrap();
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
    let deadline = Instant::now() + Duration::from_secs(5);
    while parent.try_wait().unwrap().is_none() {
        if Instant::now() >= deadline {
            parent.kill().unwrap();
            parent.wait().unwrap();
            panic!("The waiting launcher did not exit after Ctrl+C");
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
