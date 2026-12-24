#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
#[path = "support/pairing_terminal.rs"]
mod pairing_terminal;

use std::{
    fs,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[test]
fn loss_of_owner_stops_a_stalled_provider_and_its_child() {
    let root = tempfile::tempdir().unwrap();
    let fixture = root.path().join("codex");
    executable_fixture::write_executable(
        &fixture,
        r#"#!/bin/sh
sleep 30 &
descendant=$!
printf '%s %s\n' "$$" "$descendant" > "$FIXTURE_PIDS"
wait "$descendant"
"#,
        0o700,
    );
    let pids_file = root.path().join("pids");
    let search_path =
        std::env::join_paths([root.path().to_path_buf(), "/usr/bin".into(), "/bin".into()])
            .unwrap();
    let mut owner = Command::new(env!("CARGO_BIN_EXE_azami"))
        .args(["--json", "agent", "create", "codex"])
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
    executable_fixture::write_executable(
        &wrapper,
        r#"#!/bin/sh
set -eu
[ "$#" -eq 3 ] && [ "$1" = app-server ] && [ "$2" = --listen ] && [ "$3" = stdio:// ]
[ -z "${AZAMI_OWNED_MCP_REFERENCE+x}${AZAMI_OWNED_MCP_ENDPOINT+x}" ]
exec "$FIXTURE_PROVIDER" "$@"
"#,
        0o700,
    );
    executable_fixture::write_executable(
        &provider,
        r#"#!/bin/sh
set -eu
while IFS= read -r request; do
    printf '%s\n' "$request" >> "$FIXTURE_REQUESTS"
    case "$request" in
        *'"method":"initialize"'*) printf '%s\n' '{"id":1,"result":{}}' ;;
        *'"method":"initialized"'*) ;;
        *'"method":"thread/start"'*) printf '%s\n' '{"id":2,"result":{"thread":{"id":"fixture-thread"}}}' ;;
        *'"method":"turn/start"'*)
            printf '%s\n' '{"id":3,"result":{"turn":{"id":"fixture-turn"}}}'
            printf '%s\n' '{"method":"turn/completed","params":{"threadId":"fixture-thread","turn":{"id":"fixture-turn"}}}'
            ;;
        *) exit 1 ;;
    esac
done
"#,
        0o700,
    );

    let mut terminal = pairing_terminal::Terminal::new();
    let mut owner = Command::new(env!("CARGO_BIN_EXE_azami"))
        .args(["--lang", "en", "agent", "create", "codex"])
        .env_clear()
        .env("HOME", root.path())
        .env("TERM", "xterm")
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
    assert!(
        !relay.is_finished(),
        "a local launch contacted the owned relay"
    );
    relay.abort();
    assert!(relay.await.unwrap_err().is_cancelled());

    terminal.send(b"m");
    terminal.wait_output(&mut owner, "Typing | Enter to send");
    terminal.send(b"anual after relay shutdown\r");
    let log = wait_for(|| {
        let log = fs::read_to_string(&request_log).ok()?;
        log.contains("manual after relay shutdown").then_some(log)
    })
    .expect("manual input still reaches the local conversation");
    terminal.wait_output(&mut owner, "Waiting | Enter to type");
    terminal.send(b"\x04");
    assert!(pairing_terminal::finish(owner).status.success());

    let methods: Vec<_> = log
        .lines()
        .map(|request| {
            serde_json::from_str::<serde_json::Value>(request).unwrap()["method"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect();
    assert_eq!(
        methods,
        ["initialize", "initialized", "thread/start", "turn/start"]
    );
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

#[test]
fn typing_mode_preserves_direct_input_paste_and_cancellation() {
    let root = tempfile::tempdir().unwrap();
    let provider = root.path().join("codex");
    let requests = root.path().join("requests");
    let release = root.path().join("release-approval");
    let decision = root.path().join("decision");
    executable_fixture::write_executable(
        &provider,
        r#"#!/bin/sh
set -eu
while IFS= read -r request; do
    case "$request" in
        *'"method":"initialize"'*) printf '%s\n' '{"id":1,"result":{}}' ;;
        *'"method":"initialized"'*) ;;
        *'"method":"thread/start"'*) printf '%s\n' '{"id":2,"result":{"thread":{"id":"fixture-thread"}}}' ;;
        *'"method":"turn/start"'*)
            printf '%s\n' "$request" >> "$FIXTURE_REQUESTS"
            id=${request#*\"id\":}
            id=${id%%,*}
            printf '{"id":%s,"result":{"turn":{"id":"fixture-turn"}}}\n' "$id"
            while [ ! -f "$FIXTURE_RELEASE" ]; do /bin/sleep 0.02; done
            printf '%s\n' '{"id":"fixture-approval","method":"item/commandExecution/requestApproval","params":{"threadId":"fixture-thread","turnId":"fixture-turn","command":"fixture command","cwd":"fixture directory"}}'
            ;;
        *'"id":"fixture-approval"'*)
            printf '%s\n' "$request" > "$FIXTURE_DECISION"
            printf '%s\n' '{"method":"turn/completed","params":{"threadId":"fixture-thread","turn":{"id":"fixture-turn"}}}'
            ;;
        *) exit 1 ;;
    esac
done
"#,
        0o700,
    );

    let mut terminal = pairing_terminal::Terminal::new();
    // Darwin reports whether a file description was written. Keep the
    // output description separate so the test can compare input flags.
    let output = rustix::fs::open(
        rustix::termios::ttyname(&terminal.slave, Vec::new()).unwrap(),
        rustix::fs::OFlags::WRONLY | rustix::fs::OFlags::NOCTTY | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    )
    .unwrap();
    let output = fs::File::from(output);
    let mut owner = Command::new(env!("CARGO_BIN_EXE_azami"))
        .args(["--lang", "en", "agent", "create", "codex"])
        .env_clear()
        .env("TERM", "xterm")
        .env("HOME", root.path())
        .env("PATH", root.path())
        .env("FIXTURE_REQUESTS", &requests)
        .env("FIXTURE_RELEASE", &release)
        .env("FIXTURE_DECISION", &decision)
        .current_dir(root.path())
        .stdin(terminal.slave.try_clone().unwrap())
        .stdout(output.try_clone().unwrap())
        .stderr(output)
        .spawn()
        .unwrap();

    let waiting = terminal.wait_output(&mut owner, "Waiting | Enter to type");
    terminal.send(b"discard");
    let typing = terminal.wait_output(&mut owner, "Typing | Enter to send");
    for transcript in [waiting, typing] {
        for line in transcript.lines().filter_map(|line| {
            line.find("Waiting |")
                .or_else(|| line.find("Typing |"))
                .map(|start| &line[start..])
        }) {
            println!("{line}");
        }
    }
    terminal.send(b"\x03");
    terminal.wait_output(&mut owner, "Waiting | Enter to type");
    assert!(!requests.exists());
    terminal.send(b"Enter"); // The first ordinary letter belongs to this draft.
    terminal.wait_output(&mut owner, "Typing | Enter to send");
    terminal.send(b"\x7f!\x1b[200~\nsecond line\x1b[201~\x04");
    terminal.wait_output(&mut owner, "Draft kept.");
    assert!(!requests.exists());
    terminal.send(b"\r");
    terminal.wait_output(&mut owner, "Waiting | Enter to type");

    terminal.send(b"second draft");
    terminal.wait_output(&mut owner, "Typing | Enter to send");
    fs::write(&release, []).unwrap();
    terminal.wait_output(&mut owner, "/approve once");
    // The provider asks for approval only after writing the complete request.
    let lines = fs::read_to_string(&requests).unwrap();
    let mut requests = lines.lines();
    let frame: serde_json::Value = serde_json::from_str(requests.next().unwrap()).unwrap();
    assert_eq!(frame["params"]["input"][0]["text"], "Ente!\nsecond line");
    assert!(requests.next().is_none());
    assert!(!decision.exists());
    terminal.send(b"\x03");
    terminal.wait_output(&mut owner, "Waiting | Enter to type");
    terminal.send(b"/deny\r");
    let reply = wait_for(|| {
        fs::read_to_string(&decision)
            .ok()
            .filter(|line| line.ends_with('\n'))
    })
    .unwrap();
    let reply: serde_json::Value = serde_json::from_str(&reply).unwrap();
    assert_eq!(reply["result"]["decision"], "decline");
    terminal.send(b"\x04");
    assert!(pairing_terminal::finish(owner).status.success());
    terminal.assert_restored();
}

#[cfg(unix)]
#[path = "../../../tests/support/executable.rs"]
mod executable_fixture;
