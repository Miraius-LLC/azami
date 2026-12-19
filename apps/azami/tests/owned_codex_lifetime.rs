#![cfg(any(target_os = "macos", target_os = "linux"))]

use std::{
    fs,
    os::unix::fs::PermissionsExt as _,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[test]
fn loss_of_owner_stops_a_stalled_provider_and_its_child() {
    let root = tempfile::tempdir().unwrap();
    let fixture = root.path().join("codex");
    fs::write(
        &fixture,
        r#"#!/bin/sh
sleep 30 &
descendant=$!
printf '%s %s\n' "$$" "$descendant" > "$FIXTURE_PIDS"
wait "$descendant"
"#,
    )
    .unwrap();
    fs::set_permissions(&fixture, fs::Permissions::from_mode(0o700)).unwrap();
    let pids_file = root.path().join("pids");
    let search_path =
        std::env::join_paths([root.path().to_path_buf(), "/usr/bin".into(), "/bin".into()])
            .unwrap();
    let mut owner = Command::new(env!("CARGO_BIN_EXE_azami"))
        .args(["--json", "agent", "run", "codex"])
        .env_clear()
        .env("HOME", root.path())
        .env("PATH", search_path)
        .env("FIXTURE_PIDS", &pids_file)
        .current_dir(root.path())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();

    let pids = wait_for(|| {
        let contents = fs::read_to_string(&pids_file).ok()?;
        let pids: Vec<i32> = contents
            .split_whitespace()
            .map(str::parse)
            .collect::<Result<_, _>>()
            .ok()?;
        (pids.len() == 2).then_some(pids)
    });
    let owner_was_running = owner.kill().is_ok();
    let _ = owner.wait().unwrap();
    let pids = pids.expect("fixture provider and child did not start");
    let stopped = wait_for(|| pids.iter().all(|&pid| !running(pid)).then_some(()));
    if stopped.is_none() {
        for pid in pids {
            if running(pid) {
                let _ = nix::sys::signal::kill(
                    nix::unistd::Pid::from_raw(pid),
                    nix::sys::signal::Signal::SIGKILL,
                );
            }
        }
    }
    assert!(owner_was_running);
    assert!(stopped.is_some(), "a launch process survived owner loss");
}

fn wait_for<T>(mut read: impl FnMut() -> Option<T>) -> Option<T> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(value) = read() {
            return Some(value);
        }
        if Instant::now() >= deadline {
            return None;
        }
        thread::sleep(Duration::from_millis(25));
    }
}

fn running(pid: i32) -> bool {
    let status = Command::new("ps")
        .args(["-o", "stat=", "-p", &pid.to_string()])
        .output()
        .unwrap();
    let state = String::from_utf8_lossy(&status.stdout);
    let state = state.trim_start();
    status.status.success() && !state.is_empty() && !state.starts_with('Z')
}
