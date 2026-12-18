#[cfg(not(unix))]
#[path = "support/child.rs"]
mod child;
#[cfg(unix)]
#[path = "support/pairing_terminal.rs"]
mod pairing_terminal;

#[cfg(not(unix))]
use child::finish;
#[cfg(unix)]
use pairing_terminal::{Terminal, finish};
use std::{
    io::Write as _,
    process::{Command, Stdio},
};

fn command(root: &std::path::Path, language: &str) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_azami"));
    command
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", root)
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env("XDG_DATA_HOME", root.join("data"))
        .current_dir(root)
        .args(["--lang", language])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

#[test]
#[cfg(unix)]
fn terminal_join_hides_input_and_restores_after_rejection_eof_and_cancellation() {
    use rustix::process::{Pid, Signal, kill_process};
    for language in ["en", "ja"] {
        for (input, expected) in [
            (&b"fixture-pairing\n"[..], 8),
            (&b"\x04"[..], 2),
            (&b"\n"[..], 2),
            (&b"fixture-pairing\x04"[..], 8),
            (&b"cancel"[..], 130),
            (&b"\xff\n"[..], 74),
        ] {
            let root = tempfile::tempdir().unwrap();
            let mut terminal = Terminal::new();
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let origin = if expected == 8 {
                "http://127.0.0.1:1".to_owned()
            } else {
                format!("http://{}", listener.local_addr().unwrap())
            };
            let mut command = command(root.path(), language);
            command
                .args(["worker", "join", &origin])
                .stdin(terminal.slave.try_clone().unwrap());
            let mut child = command.spawn().unwrap();
            terminal.wait_hidden(&mut child);
            if input == b"cancel" {
                terminal.send(b"fixture-private-unfinished");
                kill_process(Pid::from_raw(child.id() as i32).unwrap(), Signal::INT).unwrap();
            } else {
                terminal.send(input);
            }
            let output = finish(child);
            terminal.assert_restored();
            if expected != 8 {
                assert_eq!(
                    listener.accept().unwrap_err().kind(),
                    std::io::ErrorKind::WouldBlock
                );
            }
            assert!(terminal.output().is_empty(), "input was echoed");
            assert_eq!(output.status.code(), Some(expected));
            assert!(output.stdout.is_empty());
            let stderr = String::from_utf8(output.stderr).unwrap();
            assert!(stderr.contains(if language == "en" {
                "input is hidden"
            } else {
                "入力は表示されません"
            }));
            assert!(!stderr.contains("fixture-pairing"));
            assert!(!stderr.contains("fixture-private-unfinished"));
            assert!(!root.path().join("data/azami/credentials").exists());
        }
    }
}

#[test]
#[cfg(unix)]
fn terminal_json_suppresses_prompt_and_restores_after_input() {
    let root = tempfile::tempdir().unwrap();
    let mut terminal = Terminal::new();
    let mut command = command(root.path(), "ja");
    command
        .args(["--json", "worker", "join", "http://127.0.0.1:1"])
        .stdin(terminal.slave.try_clone().unwrap());
    let mut child = command.spawn().unwrap();
    terminal.wait_hidden(&mut child);
    terminal.send(b"\n");
    let output = finish(child);
    terminal.assert_restored();
    assert!(terminal.output().is_empty());
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.starts_with('{') && stderr.ends_with("}\n"));
    assert_eq!(stderr.lines().count(), 1);
    let diagnostic: serde_json::Value = serde_json::from_str(&stderr).unwrap();
    assert_eq!(diagnostic["code"], "worker_input_empty");
    assert!(!stderr.contains("入力"));
}

#[test]
#[cfg(unix)]
fn join_keeps_unverified_previous_origin_and_serializes_local_changes() {
    let root = tempfile::tempdir().unwrap();
    let saved_origin = "http://127.0.0.1:1";
    let origin_path = root.path().join("config/azami/worker-origin");
    azami_config::save_worker_origin(&origin_path, saved_origin).unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let target = format!("http://{}", listener.local_addr().unwrap());

    let mut terminal = Terminal::new();
    let mut diagnostics = Terminal::new();
    let mut join = command(root.path(), "en");
    let mut child = join
        .args(["worker", "join", &target])
        .stdin(terminal.slave.try_clone().unwrap())
        .stderr(diagnostics.slave.try_clone().unwrap())
        .spawn()
        .unwrap();
    let prompt = diagnostics.wait_output(&mut child, "Replace the existing enrollment?");
    assert!(prompt.contains(saved_origin));
    assert!(prompt.contains("could not be verified"));
    let concurrent = command(root.path(), "en")
        .args(["--json", "worker", "recover", saved_origin])
        .output()
        .unwrap();
    let diagnostic: serde_json::Value = serde_json::from_slice(&concurrent.stderr).unwrap();
    assert_eq!(diagnostic["code"], "worker_enrollment_busy");
    assert_eq!(concurrent.status.code(), Some(75));
    assert_eq!(diagnostic["retry_safe"], true);
    let japanese = command(root.path(), "ja")
        .args(["worker", "recover", saved_origin])
        .output()
        .unwrap();
    assert_eq!(japanese.status.code(), Some(75));
    assert!(
        String::from_utf8(japanese.stderr)
            .unwrap()
            .contains("別の登録または復旧が進行中です。")
    );
    terminal.send(b"\x04");
    assert_eq!(finish(child).status.code(), Some(78));
    terminal.assert_restored();

    // A terminal on stdin must not enable confirmation in JSON mode.
    let child = command(root.path(), "ja")
        .args(["--json", "worker", "join", &target])
        .stdin(terminal.slave.try_clone().unwrap())
        .spawn()
        .unwrap();
    let blocked = finish(child);
    let diagnostic: serde_json::Value = serde_json::from_slice(&blocked.stderr).unwrap();
    assert_eq!(diagnostic["code"], "worker_replacement_required");
    assert_eq!(
        diagnostic["previous_enrollments"],
        serde_json::json!([{"origin":saved_origin,"node_id":null,"team_seat_counts":{}}]),
    );
    assert!(!diagnostic["message"].as_str().unwrap().contains("Type yes"));
    assert_eq!(
        azami_config::load_worker_origin(&origin_path).unwrap(),
        saved_origin
    );
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[test]
#[cfg(unix)]
fn pipe_reads_first_line_while_writer_remains_open_without_prompt() {
    let root = tempfile::tempdir().unwrap();
    let mut command = command(root.path(), "en");
    let mut child = command
        .args(["worker", "join", "http://127.0.0.1:1"])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut writer = child.stdin.take().unwrap();
    writer.write_all(b"fixture-pairing\nsecond-line\n").unwrap();
    let output = finish(child);
    drop(writer);
    assert_eq!(output.status.code(), Some(8));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(!stderr.contains("Paste"));
    assert!(!stderr.contains("fixture-pairing"));
    assert!(!stderr.contains("second-line"));
}

#[test]
#[cfg(unix)]
fn terminal_pairing_reports_empty_operator_input_without_requesting_a_secret() {
    let root = tempfile::tempdir().unwrap();
    let mut terminal = Terminal::new();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let output = finish(
        command(root.path(), "ja")
            .args(["worker", "pairing", &origin])
            .stdout(terminal.slave.try_clone().unwrap())
            .stdin(Stdio::null())
            .spawn()
            .unwrap(),
    );
    assert_eq!(output.status.code(), Some(2));
    assert!(terminal.output().is_empty());
    let diagnostic = String::from_utf8(output.stderr).unwrap();
    assert!(diagnostic.contains("入力が空です"));
    assert!(diagnostic.contains("azami worker pairing --help"));
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[test]
fn pairing_rejects_json_and_redirected_stdout_before_reading_operator_input() {
    for json in [true, false] {
        let root = tempfile::tempdir().unwrap();
        let mut command = command(root.path(), "en");
        #[cfg(unix)]
        let mut terminal = Terminal::new();
        if json {
            command.arg("--json");
            #[cfg(unix)]
            command.stdout(terminal.slave.try_clone().unwrap());
        }
        let mut child = command
            .args(["worker", "pairing", "http://127.0.0.1:1"])
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let writer = child.stdin.take().unwrap();
        let output = finish(child);
        drop(writer);
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        #[cfg(unix)]
        assert!(terminal.output().is_empty());
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stderr.contains("needs terminal standard output"));
        assert!(stderr.contains("azami worker pairing --help"));
        if json {
            let report: serde_json::Value = serde_json::from_str(&stderr).unwrap();
            assert_eq!(report["code"], "invalid_arguments");
            assert_eq!(report["exit_code"], 2);
            assert_eq!(report["retry_safe"], false);
            assert_eq!(report["next_commands"][0], "azami worker pairing --help");
        }
    }
}

#[test]
fn revoke_distinguishes_local_input_problems_before_contacting_the_server() {
    let root = tempfile::tempdir().unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let private = "private-fixture";
    for (node, input, code, exit, retry_safe, message) in [
        (
            private,
            b"fixture-token\n".to_vec(),
            "invalid_configuration",
            78,
            false,
            "only hexadecimal digits",
        ),
        (
            private,
            Vec::new(),
            "worker_input_empty",
            2,
            true,
            "The input is empty",
        ),
        (
            "a01b",
            private.repeat(350).into_bytes(),
            "client_authentication_failed",
            12,
            false,
            "exceeds the 4 KiB limit",
        ),
        (
            "a01b",
            [private.as_bytes(), &[0xff]].concat(),
            "invalid_configuration",
            78,
            false,
            "is not valid UTF-8",
        ),
    ] {
        let mut child = command(root.path(), "ja")
            .args(["--json", "worker", "revoke", &origin, node])
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(&input).unwrap();
        let output = finish(child);
        assert_eq!(output.status.code(), Some(exit));
        assert!(output.stdout.is_empty());
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stderr.contains(message), "{stderr}");
        assert!(!stderr.contains(private));
        assert!(!stderr.contains("fixture-token"));
        let report: serde_json::Value = serde_json::from_str(&stderr).unwrap();
        assert_eq!(report["code"], code);
        assert_eq!(report["exit_code"], exit);
        assert_eq!(report["retry_safe"], retry_safe);
        assert_eq!(report["next_commands"][0], "azami worker revoke --help");
    }
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[test]
#[cfg(unix)]
fn terminal_prompt_write_failure_restores_echo_without_enrollment() {
    let root = tempfile::tempdir().unwrap();
    let terminal = Terminal::new();
    let (stderr, peer) = std::os::unix::net::UnixStream::pair().unwrap();
    drop(peer);
    let mut command = command(root.path(), "en");
    let child = command
        .args(["worker", "join", "http://127.0.0.1:1"])
        .stdin(terminal.slave.try_clone().unwrap())
        .stderr(Stdio::from(std::os::fd::OwnedFd::from(stderr)))
        .spawn()
        .unwrap();
    let output = finish(child);
    terminal.assert_restored();
    assert_eq!(output.status.code(), Some(74));
    assert!(output.stdout.is_empty());
    assert!(!root.path().join("data/azami/credentials").exists());
}

#[test]
#[cfg(unix)]
fn terminal_join_cancels_while_enrollment_response_is_pending() {
    use rustix::process::{Pid, Signal, kill_process};
    use std::{
        io::Read as _,
        thread,
        time::{Duration, Instant},
    };
    for signal in [Signal::INT, Signal::TERM, Signal::HUP, Signal::QUIT] {
        let root = tempfile::tempdir().unwrap();
        let mut terminal = Terminal::new();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let mut command = command(root.path(), "en");
        let mut child = command
            .args(["worker", "join", &origin])
            .stdin(terminal.slave.try_clone().unwrap())
            .spawn()
            .unwrap();
        terminal.wait_hidden(&mut child);
        terminal.send(b"fixture-pending-enrollment\n");
        let until = Instant::now() + Duration::from_secs(5);
        let (mut stream, _) = loop {
            match listener.accept() {
                Ok(connection) => break connection,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    if Instant::now() >= until {
                        child.kill().unwrap();
                        child.wait().unwrap();
                        panic!("enrollment request did not arrive");
                    }
                    thread::sleep(Duration::from_millis(10));
                }
                Err(error) => panic!("fixture accept failed: {error}"),
            }
        };
        // Accepted sockets can inherit the listener's nonblocking mode.
        // Wait for request bytes under the existing read timeout before signalling.
        stream.set_nonblocking(false).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut request = [0; 1024];
        assert!(stream.read(&mut request).unwrap() > 0);
        terminal.assert_restored();
        kill_process(Pid::from_raw(child.id() as i32).unwrap(), signal).unwrap();
        let output = finish(child);
        assert_eq!(output.status.code(), Some(130));
        terminal.assert_restored();
        assert!(terminal.output().is_empty());
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stderr.contains("may have completed"));
        assert!(stderr.contains("Do not reuse the pairing input"));
        assert!(stderr.contains("worker revoke"));
        assert!(!stderr.contains("No enrollment was attempted"));
        assert!(!stderr.contains("fixture-pending-enrollment"));
        assert!(!root.path().join("data/azami/credentials").exists());
    }
}

#[test]
#[cfg(unix)]
fn terminal_join_restores_input_after_termination_and_hangup_signals() {
    use rustix::process::{Pid, Signal, kill_process};
    for signal in [Signal::TERM, Signal::HUP, Signal::QUIT] {
        let root = tempfile::tempdir().unwrap();
        let mut terminal = Terminal::new();
        let mut command = command(root.path(), "en");
        let mut child = command
            .args(["--json", "worker", "join", "http://127.0.0.1:1"])
            .stdin(terminal.slave.try_clone().unwrap())
            .spawn()
            .unwrap();
        terminal.wait_hidden(&mut child);
        terminal.send(b"fixture-unfinished");
        kill_process(Pid::from_raw(child.id() as i32).unwrap(), signal).unwrap();
        let output = finish(child);
        terminal.assert_restored();
        assert_eq!(output.status.code(), Some(130));
        assert!(terminal.output().is_empty());
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stderr.contains("worker_input_cancelled"));
        assert!(stderr.contains("No enrollment was attempted"));
        assert!(!stderr.contains("fixture-unfinished"));
    }
}

#[test]
#[cfg(unix)]
fn terminal_join_handles_disappearing_terminal_without_enrollment() {
    let root = tempfile::tempdir().unwrap();
    let terminal = Terminal::new();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let mut command = command(root.path(), "en");
    let mut child = command
        .args(["worker", "join", &origin])
        .stdin(terminal.slave.try_clone().unwrap())
        .spawn()
        .unwrap();
    terminal.wait_hidden(&mut child);
    drop(terminal.master);
    let output = finish(child);
    // A disconnected PTY may report EOF (empty input) or an I/O error.
    // Both are handled failures before enrollment on macOS and Linux.
    assert!(matches!(output.status.code(), Some(2 | 74)));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("worker_input_failed") || stderr.contains("worker_input_empty"));
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    // The PTY no longer exists: restoration cannot be asserted or guaranteed.
    assert!(!root.path().join("data/azami/credentials").exists());
}

#[test]
#[cfg(unix)]
fn terminal_pairing_treats_suspend_as_hidden_input_cancellation() {
    use rustix::process::{Pid, Signal, kill_process};

    let root = tempfile::tempdir().unwrap();
    let mut terminal = Terminal::new();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let mut child = command(root.path(), "en")
        .args(["worker", "pairing", &origin])
        .stdin(terminal.slave.try_clone().unwrap())
        .stdout(terminal.slave.try_clone().unwrap())
        .spawn()
        .unwrap();
    terminal.wait_hidden(&mut child);
    terminal.send(b"fixture-unfinished-operator-input");
    // This disposable PTY has no controlling process group. Deliver the
    // signal that the terminal would send on Ctrl+Z directly to the child.
    let pid = Pid::from_raw(i32::try_from(child.id()).unwrap()).unwrap();
    kill_process(pid, Signal::TSTP).unwrap();

    let output = finish(child);
    terminal.assert_restored();
    assert!(terminal.output().is_empty());
    assert_eq!(output.status.code(), Some(130));
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("No request was sent"));
    assert!(!stderr.contains("fixture-unfinished-operator-input"));
}

#[tokio::test]
#[cfg(unix)]
async fn terminal_pairing_interrupted_after_request_explains_unseen_input() {
    use rustix::process::{Pid, Signal, kill_process};
    use std::time::Duration;
    use tokio::io::{AsyncBufReadExt, BufReader};
    use tokio::net::TcpListener;

    for (language, fresh_input, expiry) in [
        (
            "en",
            "run azami worker pairing again",
            "Any unseen pairing input expires on the server.",
        ),
        (
            "ja",
            "azami worker pairing をもう一度実行",
            "受け取っていないペアリング入力はサーバー側で期限切れ",
        ),
    ] {
        let root = tempfile::tempdir().unwrap();
        let mut terminal = Terminal::new();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let mut child = command(root.path(), language)
            .args(["worker", "pairing", &origin])
            .stdin(terminal.slave.try_clone().unwrap())
            .stdout(terminal.slave.try_clone().unwrap())
            .spawn()
            .unwrap();
        terminal.wait_hidden(&mut child);
        terminal.send(b"fixture-pending-pairing-operator\n");

        let request = tokio::time::timeout(Duration::from_secs(5), async {
            let (stream, _) = listener.accept().await.unwrap();
            let mut request = BufReader::new(stream);
            let mut line = String::new();
            request.read_line(&mut line).await.unwrap();
            (request, line.starts_with("POST /worker/pairing "))
        })
        .await;
        let Ok((_held_response, is_pairing)) = request else {
            let _ = child.kill();
            let _ = child.wait();
            panic!("the pairing request did not reach the fixture");
        };
        assert!(is_pairing);
        terminal.assert_restored();
        let pid = Pid::from_raw(i32::try_from(child.id()).unwrap()).unwrap();
        kill_process(pid, Signal::INT).unwrap();
        let output = finish(child);

        assert_eq!(output.status.code(), Some(130));
        terminal.assert_restored();
        assert!(terminal.output().is_empty());
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stderr.contains("worker_pairing_interrupted"));
        assert!(stderr.contains(fresh_input));
        assert!(stderr.contains(expiry));
        assert!(!stderr.contains("fixture-pending-pairing-operator"));
    }
}
