#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
#[path = "support/pairing_terminal.rs"]
mod pairing_terminal;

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

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_path_wrapper_starts_a_local_conversation_beside_a_capable_relay() {
    use tokio::{
        io::{AsyncReadExt as _, AsyncWriteExt as _},
        net::UnixListener,
    };

    let root = tempfile::tempdir_in("/tmp").unwrap();
    let runtime = root.path().join("azami-hooks");
    fs::create_dir(&runtime).unwrap();
    let listener = UnixListener::bind(runtime.join("owned.sock")).unwrap();
    let relay = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let len = stream.read_u16().await.unwrap();
        let mut hello = vec![0; usize::from(len)];
        stream.read_exact(&mut hello).await.unwrap();
        assert_eq!(hello, br#"{"kind":"probe"}"#);
        stream.write_u8(1).await.unwrap();
        stream.write_u16(5).await.unwrap();
        stream.write_all(b"epoch").await.unwrap();
    });

    let wrapper = root.path().join("codex");
    let provider = root.path().join("provider");
    let request_log = root.path().join("requests");
    fs::write(
        &wrapper,
        r#"#!/bin/sh
set -eu
[ "$#" -eq 3 ] && [ "$1" = app-server ] && [ "$2" = --listen ] && [ "$3" = stdio:// ]
[ -z "${AZAMI_OWNED_MCP_REFERENCE+x}${AZAMI_OWNED_MCP_ENDPOINT+x}" ]
exec "$FIXTURE_PROVIDER" "$@"
"#,
    )
    .unwrap();
    fs::write(
        &provider,
        r#"#!/bin/sh
set -eu
while IFS= read -r request; do
    printf '%s\n' "$request" >> "$FIXTURE_REQUESTS"
    case "$request" in
        *'"method":"initialize"'*) printf '%s\n' '{"id":1,"result":{}}' ;;
        *'"method":"initialized"'*) ;;
        *'"method":"thread/start"'*) printf '%s\n' '{"id":2,"result":{"thread":{"id":"fixture-thread"}}}' ;;
        *) exit 1 ;;
    esac
done
"#,
    )
    .unwrap();
    for executable in [&wrapper, &provider] {
        fs::set_permissions(executable, fs::Permissions::from_mode(0o700)).unwrap();
    }

    let mut terminal = pairing_terminal::Terminal::new();
    let mut owner = Command::new(env!("CARGO_BIN_EXE_azami"))
        .args(["agent", "run", "codex"])
        .env_clear()
        .env("HOME", root.path())
        .env("PATH", root.path())
        .env("HERDR_PANE_ID", "fixture-pane")
        .env("XDG_RUNTIME_DIR", root.path())
        .env("FIXTURE_PROVIDER", &provider)
        .env("FIXTURE_REQUESTS", &request_log)
        .current_dir(root.path())
        .stdin(terminal.slave.try_clone().unwrap())
        .stdout(terminal.slave.try_clone().unwrap())
        .stderr(terminal.slave.try_clone().unwrap())
        .spawn()
        .unwrap();
    terminal.wait_output(&mut owner, "Codex conversation ready (local only).");
    terminal.send(b"/exit\n");
    assert!(pairing_terminal::finish(owner).status.success());
    assert!(
        !relay.is_finished(),
        "a local launch contacted the owned relay"
    );
    relay.abort();
    let methods: Vec<_> = fs::read_to_string(request_log)
        .unwrap()
        .lines()
        .map(|request| {
            serde_json::from_str::<serde_json::Value>(request).unwrap()["method"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect();
    assert_eq!(methods, ["initialize", "initialized", "thread/start"]);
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
