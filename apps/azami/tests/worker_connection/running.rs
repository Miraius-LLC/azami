use super::*;
use rustix::{
    fs::{Mode, OFlags, fcntl_getfl, fcntl_setfl, open},
    io::{Errno, FdFlags, fcntl_setfd},
    pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt},
};
use std::{
    fs::File,
    io::{self, Read as _},
    process::{Child, Stdio},
};

struct Terminal {
    master: File,
    slave: File,
}
impl Terminal {
    fn new() -> Self {
        let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
        fcntl_setfd(&master, FdFlags::CLOEXEC).unwrap();
        grantpt(&master).unwrap();
        unlockpt(&master).unwrap();
        let slave = open(
            ptsname(&master, Vec::new()).unwrap(),
            OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .unwrap();
        Self {
            master: master.into(),
            slave: slave.into(),
        }
    }
}

struct Capture {
    file: File,
    bytes: Vec<u8>,
}
impl Capture {
    fn new(file: File) -> Self {
        fcntl_setfl(&file, fcntl_getfl(&file).unwrap() | OFlags::NONBLOCK).unwrap();
        Self {
            file,
            bytes: Vec::new(),
        }
    }

    fn text(&mut self) -> String {
        if let Err(error) = self.drain() {
            assert_eq!(error.kind(), io::ErrorKind::WouldBlock, "capture: {error}");
        }
        String::from_utf8_lossy(&self.bytes).replace("\r\n", "\n")
    }

    fn finish(mut self) -> String {
        // The child exited and all fixture-side writers are closed.
        let mut flags = fcntl_getfl(&self.file).unwrap();
        flags.remove(OFlags::NONBLOCK);
        fcntl_setfl(&self.file, flags).unwrap();
        self.drain().unwrap();
        std::str::from_utf8(&self.bytes)
            .unwrap()
            .replace("\r\n", "\n")
    }

    fn drain(&mut self) -> io::Result<()> {
        let mut chunk = [0; 4096];
        loop {
            match self.file.read(&mut chunk) {
                Ok(0) => return Ok(()),
                Ok(size) => self.bytes.extend_from_slice(&chunk[..size]),
                // Linux reports the final slave closing as EIO on the PTY master.
                Err(error) if error.raw_os_error() == Some(Errno::IO.raw_os_error()) => {
                    return Ok(());
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
    }
}
struct Process(Child);
impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
async fn until(checkpoint: &str, mut ready: impl FnMut() -> bool) {
    timeout(Duration::from_secs(10), async {
        while !ready() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("fixture did not reach {checkpoint}"));
}

#[tokio::test]
async fn foreground_notices_use_both_output_terminals_and_preserve_diagnostics_and_json() {
    use rustix::process::{Pid, Signal, kill_process};
    use std::os::fd::OwnedFd;
    for language in ["en", "ja"] {
        for (stdout_terminal, stderr_terminal, stdin_terminal, json) in [
            (true, true, true, false),
            (true, true, false, false),
            (false, true, false, false),
            (true, false, false, false),
            (false, false, false, false),
            (true, true, false, true),
        ] {
            println!(
                "case {language}: stdout={stdout_terminal} stderr={stderr_terminal} stdin={stdin_terminal} json={json}"
            );
            let fixture = ServerFixture::new(&format!(
                "foreground-notices-{language}-{stdout_terminal}-{stderr_terminal}-{stdin_terminal}-{json}"
            ));
            let server = fixture.start().await;
            let enrolled = fixture.enroll_worker().await;
            let target = azami_config::CredentialTarget::new(
                &fixture.origin,
                azami_config::CredentialScope::Worker,
            )
            .unwrap();
            azami_config::CredentialStore::new(
                Some(fixture.directory.0.join("data/azami/credentials")),
                azami_config::OsKeyring,
            )
            .save_enrollment(&target, Ok(enrolled.credential.clone()))
            .unwrap();
            azami_config::save_worker_origin(
                &fixture.directory.0.join("xdg/azami/worker-origin"),
                &fixture.origin,
            )
            .unwrap();
            fixture.directory.write(
                "worker.toml",
                "[worker]\nreconnect_initial_delay_ms = 1\nreconnect_max_delay_ms = 1\n",
            );
            let runtime = tempfile::tempdir_in("/tmp").unwrap();
            let output_terminal = Terminal::new();
            let error_terminal = Terminal::new();
            let input_terminal = Terminal::new();
            let mut command = fixture.directory.azami();
            command.args(["--lang", language]);
            if json {
                command.arg("--json");
            }
            command
                .args(["worker", "start", "--config", "worker.toml"])
                .env("XDG_RUNTIME_DIR", runtime.path());
            command.stdin(if stdin_terminal {
                Stdio::from(input_terminal.slave.try_clone().unwrap())
            } else {
                Stdio::null()
            });
            command.stdout(if stdout_terminal {
                Stdio::from(output_terminal.slave.try_clone().unwrap())
            } else {
                Stdio::piped()
            });
            command.stderr(if stderr_terminal {
                Stdio::from(error_terminal.slave.try_clone().unwrap())
            } else {
                Stdio::piped()
            });
            let mut process = Process(command.spawn().unwrap());
            drop(command);
            drop(output_terminal.slave);
            drop(error_terminal.slave);
            let stdout = Capture::new(if stdout_terminal {
                output_terminal.master
            } else {
                File::from(OwnedFd::from(process.0.stdout.take().unwrap()))
            });
            let mut stderr = Capture::new(if stderr_terminal {
                error_terminal.master
            } else {
                File::from(OwnedFd::from(process.0.stderr.take().unwrap()))
            });
            // A persisted fixture Node selection proves the production connection
            // reached local initialization without relying on presentation output.
            let receipts = fixture.directory.0.join("data/azami/hook-receipts");
            until("local initialization", || {
                std::fs::read_dir(&receipts).ok().is_some_and(|entries| {
                    entries
                        .flatten()
                        .any(|entry| entry.path().join("node-id").exists())
                })
            })
            .await;
            let enabled = stdout_terminal && stderr_terminal && !json;
            if enabled {
                until("first notice", || {
                    stderr.text().contains(if language == "en" {
                        "connected and running"
                    } else {
                        "接続し、稼働"
                    })
                })
                .await;
            }
            let competing = Client::new(
                &fixture.origin,
                1000,
                Credential::Worker(enrolled.credential),
            )
            .unwrap();
            let _replacement = competing.connect_worker(report()).await.unwrap();
            let interruption = if language == "en" {
                "Worker connection interrupted. Waiting for a stable connection."
            } else {
                "Worker の接続が途切れました。安定した接続を待っています。"
            };
            if timeout(Duration::from_secs(3), async {
                loop {
                    let text = stderr.text();
                    // Operational diagnostics and terminal notices have separate writers.
                    // Stopping can replace a notice that is still waiting to be displayed.
                    if text.contains("\"event\":\"worker_reconnected\"")
                        && (!enabled || text.lines().any(|line| line == interruption))
                    {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            })
            .await
            .is_err()
            {
                panic!(
                    "reconnect or foreground interruption notice missing, status={:?}, captured={}",
                    process.0.try_wait().unwrap(),
                    stderr.text()
                );
            }
            kill_process(Pid::from_raw(process.0.id() as i32).unwrap(), Signal::TERM).unwrap();
            let mut status = None;
            until("process exit", || {
                status = process.0.try_wait().unwrap();
                status.is_some()
            })
            .await;
            assert!(status.unwrap().success());
            let out = stdout.finish();
            let err = stderr.finish();
            assert_eq!(out, if json { "{\"result\":null}\n" } else { "" });
            let mut identities = 0;
            let mut diagnostic_events = Vec::new();
            let mut human = Vec::new();
            for line in err.lines() {
                if line.starts_with('{') {
                    let record: serde_json::Value = serde_json::from_str(line).unwrap();
                    if record["event"] == "build_identity" {
                        identities += 1;
                        assert!(diagnostic_events.is_empty() && human.is_empty());
                        assert_eq!(record["role"], "worker");
                        assert_eq!(record["pid"], process.0.id());
                        assert!(record["started_at_unix_ms"].is_u64());
                        assert_eq!(record["version"], azami_cli::build_identity::VERSION);
                        assert_eq!(record["commit"], azami_cli::build_identity::COMMIT);
                        assert_eq!(
                            record["source_state"],
                            azami_cli::build_identity::SOURCE_STATE
                        );
                        assert_eq!(record.as_object().unwrap().len(), 7);
                        continue;
                    }
                    assert_eq!(record["level"], "info");
                    assert!(record["timestamp_unix_ms"].is_u64());
                    let event = record["event"].as_str().unwrap();
                    diagnostic_events.push(event.to_owned());
                    match event {
                        "worker_connection_lost" => {
                            assert!(record["reason"].as_str().unwrap().is_ascii());
                            assert_eq!(record.as_object().unwrap().len(), 4);
                        }
                        "worker_reconnect_attempt" => {
                            assert!(record["attempt"].as_u64().unwrap().is_power_of_two());
                            assert!(record["backoff_ms"].is_u64());
                            assert_eq!(record.as_object().unwrap().len(), 5);
                        }
                        "worker_reconnected" => {
                            assert!(record["disconnected_ms"].is_u64());
                            assert_eq!(record.as_object().unwrap().len(), 4);
                        }
                        other => panic!("unexpected fixture diagnostic {other}"),
                    }
                } else {
                    human.push(line);
                }
            }
            assert_eq!(identities, 1);
            for event in [
                "worker_connection_lost",
                "worker_reconnect_attempt",
                "worker_reconnected",
            ] {
                assert!(diagnostic_events.iter().any(|seen| seen == event));
            }
            if enabled {
                assert_eq!(human.len(), 3, "{language} foreground messages: {human:?}");
                assert!(human[0].contains("Ctrl+C"));
                assert_eq!(human[1], interruption);
                assert_eq!(
                    human[2],
                    if language == "en" {
                        "Stopping Worker..."
                    } else {
                        "Worker を停止しています…"
                    }
                );
                let screen = human.join("\n");
                assert!(!screen.contains(&fixture.origin));
                assert!(!screen.contains(&enrolled.node_id));
                assert!(!screen.contains(OPERATOR));
                println!("{language} foreground screen:\n{screen}");
            } else {
                assert!(human.is_empty(), "unexpected human notice: {human:?}");
            }
            server.abort();
            assert!(server.await.unwrap_err().is_cancelled());
        }
    }
}

#[tokio::test]
async fn enrollment_and_terminal_json_failures_gain_no_running_notices() {
    for language in ["en", "ja"] {
        for (index, args) in [
            vec!["worker", "join", "http://127.0.0.1:1"],
            vec!["worker", "pairing", "http://127.0.0.1:1"],
            vec!["worker", "recover", "http://127.0.0.1:1"],
            vec!["worker", "revoke", "http://127.0.0.1:1", "fixture-node"],
            vec!["--json", "worker", "start"],
        ]
        .into_iter()
        .enumerate()
        {
            let fixture = super::super::ServerConfigFixture::new(&format!(
                "no-running-notices-{language}-{index}"
            ));
            let output_terminal = Terminal::new();
            let error_terminal = Terminal::new();
            let runtime = tempfile::tempdir_in("/tmp").unwrap();
            let mut process = Process(
                fixture
                    .azami()
                    .args(["--lang", language])
                    .args(&args)
                    .env("AZAMI_SERVER_URL", "http://127.0.0.1:1")
                    .env("XDG_RUNTIME_DIR", runtime.path())
                    .stdin(Stdio::null())
                    .stdout(output_terminal.slave.try_clone().unwrap())
                    .stderr(error_terminal.slave.try_clone().unwrap())
                    .spawn()
                    .unwrap(),
            );
            let mut status = None;
            until("rejected command", || {
                status = process.0.try_wait().unwrap();
                status.is_some()
            })
            .await;
            assert!(!status.unwrap().success());
            drop(output_terminal.slave);
            drop(error_terminal.slave);
            assert!(Capture::new(output_terminal.master).finish().is_empty());
            let err = Capture::new(error_terminal.master).finish();
            assert!(!err.contains("Ctrl+C"));
            assert!(!err.contains("稼働") && !err.contains("running") && !err.contains("Stopping"));
            if args[0] == "--json" {
                let diagnostic: serde_json::Value = serde_json::from_str(&err).unwrap();
                assert_eq!(diagnostic["code"], "client_authentication_failed");
                assert_eq!(diagnostic["exit_code"], 12);
                assert!(diagnostic["message"].as_str().unwrap().is_ascii());
            }
        }
    }
}
