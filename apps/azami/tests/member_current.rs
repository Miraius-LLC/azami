//! Explicit discovery must not fall back to Operator configuration or expose secrets.
use std::process::Command;

#[test]
fn missing_local_pane_is_failure_without_operator_fallback() {
    let home = tempfile::tempdir().unwrap();
    for args in [
        vec!["member", "show"],
        vec!["member", "list"],
        vec!["member", "show", "coordinator"],
        vec!["task", "list"],
        vec!["member", "add", "helper@pane", "--team", "run:x"],
        vec!["task", "write", "task:x", "--kind", "result"],
        vec!["task", "write", "--kind", "result"],
        vec!["task", "read"],
        vec!["team", "show"],
        vec!["team", "list"],
        vec!["pane", "list"],
    ] {
        for prefix in [vec![], vec!["--lang", "ja"], vec!["--json"]] {
            let output = Command::new(env!("CARGO_BIN_EXE_azami"))
                .env_clear()
                .env("HOME", home.path())
                .env("USERPROFILE", home.path())
                .env("AZAMI_TOKEN", "secret-operator-sentinel")
                .env("AZAMI_SERVER_URL", "not-a-valid-url")
                .current_dir(home.path())
                .args(&prefix)
                .args(&args)
                .output()
                .unwrap();
            assert!(!output.status.success());
            assert!(output.stdout.is_empty());
            let error = String::from_utf8(output.stderr).unwrap();
            assert!(!error.contains("secret-operator-sentinel"));
            assert!(!error.contains("not-a-valid-url"));
            assert!(
                error.contains("client_member_credential_rejected"),
                "{error}"
            );
            if prefix == ["--json"] {
                let value: serde_json::Value = serde_json::from_str(&error).unwrap();
                assert!(
                    value["next_commands"]
                        .as_array()
                        .is_some_and(|v| !v.is_empty())
                );
            }
        }
    }
    assert_eq!(std::fs::read_dir(home.path()).unwrap().count(), 0);
}

#[test]
fn only_an_antigravity_command_learns_to_check_its_title_callback() {
    let home = tempfile::tempdir().unwrap();
    for (variable, language, approval, check) in [
        (
            "ANTIGRAVITY_CONVERSATION_ID",
            "en",
            "through Antigravity's normal approval process",
            Some("check that azami config show reports agy.title as configured"),
        ),
        (
            "ANTIGRAVITY_CONVERSATION_ID",
            "ja",
            "Antigravity の通常の許可手順で sandbox の外",
            Some("azami config show で agy.title が configured か確かめてください"),
        ),
        (
            "CODEX_SANDBOX",
            "en",
            "through Codex's normal approval process",
            None,
        ),
        (
            "CODEX_SANDBOX",
            "ja",
            "Codex の通常の許可手順で sandbox の外",
            None,
        ),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_azami"))
            .env_clear()
            .env("HOME", home.path())
            .env("USERPROFILE", home.path())
            .env(variable, "fixture")
            .current_dir(home.path())
            .args(["--lang", language, "member", "show"])
            .output()
            .unwrap();
        assert!(!output.status.success());
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(error.contains(approval), "{error}");
        match check {
            Some(check) => assert!(error.contains(check), "{error}"),
            None => assert!(!error.contains("agy"), "{error}"),
        }
    }
}

#[test]
fn a_command_in_the_codex_sandbox_learns_how_to_leave_it() {
    let home = tempfile::tempdir().unwrap();
    for (sandbox, language, hint) in [
        (
            "seatbelt",
            "en",
            Some("through Codex's normal approval process"),
        ),
        (
            "seatbelt",
            "ja",
            Some("Codex の通常の許可手順で sandbox の外"),
        ),
        ("", "en", None),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_azami"))
            .env_clear()
            .env("HOME", home.path())
            .env("USERPROFILE", home.path())
            .env("CODEX_SANDBOX", sandbox)
            .current_dir(home.path())
            .args(["--lang", language, "member", "show"])
            .output()
            .unwrap();
        assert!(!output.status.success());
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(
            error.contains("client_member_credential_rejected"),
            "{error}"
        );
        match hint {
            Some(hint) => assert!(error.contains(hint), "{error}"),
            None => assert!(!error.contains("sandbox"), "{error}"),
        }
    }
}

#[cfg(unix)]
#[tokio::test]
async fn reconnect_lookup_preserves_command_id_after_an_unverified_caller() {
    use azami_worker::hook_receipts::socket_path_for_runtime;
    use tokio::{
        io::{AsyncReadExt as _, AsyncWriteExt as _},
        net::UnixListener,
        time::{Duration, timeout},
    };

    let home = tempfile::tempdir_in("/tmp").unwrap();
    let socket = socket_path_for_runtime(Some(home.path())).unwrap();
    std::fs::create_dir(socket.parent().unwrap()).unwrap();
    let listener = UnixListener::bind(socket).unwrap();
    let client = tokio::process::Command::new(env!("CARGO_BIN_EXE_azami"))
        .env_clear()
        .env("HOME", home.path())
        .env("XDG_RUNTIME_DIR", home.path())
        .args([
            "--json",
            "member",
            "move",
            "reviewer",
            "--command-id",
            "reconnect-original",
        ])
        .kill_on_drop(true)
        .output();
    let worker = async {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut input = Vec::new();
        stream.read_to_end(&mut input).await.unwrap();
        let request: serde_json::Value = serde_json::from_slice(&input).unwrap();
        assert_eq!(request["reconnect"]["command"], "reconnect-original");
        assert_eq!(request["reconnect"]["lookup"], true);
        assert_eq!(request["reconnect"]["member"], "reviewer");
        stream
            .write_all(br#"{"status":"caller_unverified"}"#)
            .await
            .unwrap();
    };
    let (output, ()) = timeout(Duration::from_secs(10), async {
        tokio::join!(client, worker)
    })
    .await
    .unwrap();
    let output = output.unwrap();
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let diagnostic: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(diagnostic["code"], "reconnect_caller_unverified");
    assert_eq!(
        diagnostic["next_commands"],
        serde_json::json!(["azami member move 'reviewer' --command-id 'reconnect-original'"])
    );
}

#[cfg(all(
    unix,
    feature = "bundled-herdr",
    any(target_os = "linux", target_os = "macos")
))]
#[path = "support/enrolled_worker.rs"]
mod enrolled_worker;

#[cfg(all(
    unix,
    feature = "bundled-herdr",
    any(target_os = "linux", target_os = "macos")
))]
#[path = "support/herdr_registration.rs"]
mod herdr_registration;

#[cfg(all(
    unix,
    feature = "bundled-herdr",
    any(target_os = "linux", target_os = "macos")
))]
#[test]
fn serve_agy_fixture_server_or_run() {
    antigravity_herdr_seat::run_fixture_child();
}

#[cfg(all(
    unix,
    feature = "bundled-herdr",
    any(target_os = "linux", target_os = "macos")
))]
mod antigravity_herdr_seat {
    use std::{
        fs::{self, File, OpenOptions},
        io::{BufRead as _, BufReader, Read as _, Write as _},
        net::{SocketAddr, TcpListener, TcpStream},
        os::unix::{
            ffi::OsStrExt as _,
            fs::{DirBuilderExt as _, OpenOptionsExt as _, PermissionsExt as _},
            net::{UnixListener as StdUnixListener, UnixStream as StdUnixStream},
        },
        path::{Path, PathBuf},
        process::{Command as StdCommand, Stdio},
        time::{Duration, Instant},
    };

    use rustix::{
        event::{PollFd, PollFlags, Timespec, poll},
        io::{FdFlags, fcntl_setfd},
        pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt},
        termios::{Winsize, tcsetwinsize},
    };
    use serde_json::{Value, json};
    use tempfile::TempDir;
    use tokio::{
        io::{
            AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _,
            BufReader as AsyncBufReader,
        },
        net::{TcpStream as AsyncTcpStream, UnixListener},
        process::{Child as AsyncChild, Command},
        task::JoinHandle,
        time::{sleep, timeout},
    };

    const AZAMI: &str = env!("CARGO_BIN_EXE_azami");
    const AGY_PANE: &str = "agy-pane";
    const CLAUDE_PANE: &str = "claude-pane";
    const CODEX_PANE: &str = "codex-pane";
    const AGY_SESSION: &str = "5f0c2a4e-7d1b-4c39-9a86-2e4b7f61d0c3";
    const CLAUDE_SESSION: &str = "3b7a1c9e-6f24-4d85-b102-8c9d4e5f6a71";
    const CODEX_SESSION: &str = "9a4d2f81-1c53-4e67-89b0-2d3e4f5a6b7c";

    static FIXTURE_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    pub(super) fn run_fixture_child() {
        let Ok(role) = std::env::var("AZAMI_TEST_AGY_ROLE") else {
            return;
        };
        match role.as_str() {
            "daemon" => run_daemon_child(),
            "receiver" => run_receiver_child(),
            "claude" => run_claude_child(),
            other => panic!("unexpected Antigravity fixture role: {other}"),
        }
    }

    fn serve_command_socket(listener: StdUnixListener) {
        for incoming in listener.incoming() {
            let Ok(mut stream) = incoming else {
                break;
            };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap_or(0) == 0 {
                continue;
            }
            let request: Value = serde_json::from_str(&line).unwrap();
            if request["stop"] == true {
                break;
            }
            let mut cmd = StdCommand::new(AZAMI);
            cmd.env_clear();
            for pair in request["env"].as_array().unwrap() {
                cmd.env(pair[0].as_str().unwrap(), pair[1].as_str().unwrap());
            }
            for arg in request["args"].as_array().unwrap() {
                cmd.arg(arg.as_str().unwrap());
            }
            let output = cmd.output().unwrap();
            let reply = json!({
                "code": output.status.code(),
                "stdout": String::from_utf8_lossy(&output.stdout),
                "stderr": String::from_utf8_lossy(&output.stderr),
            });
            writeln!(stream, "{reply}").unwrap();
            stream.flush().unwrap();
        }
    }

    fn run_daemon_child() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let command_socket = PathBuf::from(std::env::var_os("AZAMI_TEST_AGY_CMD_SOCK").unwrap());
        let ready_file = PathBuf::from(std::env::var_os("AZAMI_TEST_AGY_READY").unwrap());
        std::thread::spawn(move || {
            let mut peers = Vec::new();
            for accepted in listener.incoming().flatten() {
                peers.push(accepted);
            }
        });
        let listener = StdUnixListener::bind(&command_socket).unwrap();
        fs::write(ready_file, addr.to_string()).unwrap();
        serve_command_socket(listener);
    }

    fn run_receiver_child() {
        rustix::process::setsid().expect("establish receiver session");
        rustix::process::ioctl_tiocsctty(std::io::stdin())
            .expect("claim receiver controlling terminal");
        let daemon: SocketAddr = std::env::var("AZAMI_TEST_AGY_DAEMON")
            .unwrap()
            .parse()
            .unwrap();
        let _peer = TcpStream::connect(daemon).expect("attach receiver to daemon");
        std::thread::sleep(Duration::from_millis(30));
        let mut callback = StdCommand::new(AZAMI)
            .env_clear()
            .env("HOME", std::env::var_os("HOME").unwrap())
            .env(
                "XDG_RUNTIME_DIR",
                std::env::var_os("XDG_RUNTIME_DIR").unwrap(),
            )
            .env("AZAMI_AGY_STATUS_LINE", "1")
            .arg("hook-receipt")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        write!(
            callback.stdin.take().unwrap(),
            "{}",
            json!({"conversation_id": AGY_SESSION, "agent_state": "idle"})
        )
        .unwrap();
        assert!(callback.wait().unwrap().success());
        let command_socket = PathBuf::from(std::env::var_os("AZAMI_TEST_AGY_CMD_SOCK").unwrap());
        let ready_file = PathBuf::from(std::env::var_os("AZAMI_TEST_AGY_READY").unwrap());
        let listener = StdUnixListener::bind(&command_socket).unwrap();
        fs::write(ready_file, std::process::id().to_string()).unwrap();
        serve_command_socket(listener);
    }

    fn run_claude_child() {
        rustix::process::setsid().expect("establish Claude session");
        rustix::process::ioctl_tiocsctty(std::io::stdin())
            .expect("claim Claude controlling terminal");
        let home = PathBuf::from(std::env::var_os("HOME").unwrap());
        let ready_file = PathBuf::from(std::env::var_os("AZAMI_TEST_AGY_READY").unwrap());
        let pid = std::process::id();
        let sessions = home.join(".claude/sessions");
        let socket = sessions.join(format!("{pid}.sock"));
        let _listener = StdUnixListener::bind(&socket).unwrap();
        fs::set_permissions(&socket, fs::Permissions::from_mode(0o600)).unwrap();
        let path = sessions.join(format!("{pid}.json"));
        let mut file = OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .mode(0o600)
            .open(path)
            .unwrap();
        write!(
            file,
            "{}",
            json!({
                "pid": pid,
                "sessionId": CLAUDE_SESSION,
                "messagingSocketPath": socket,
            })
        )
        .unwrap();
        file.flush().unwrap();
        fs::write(ready_file, pid.to_string()).unwrap();
        loop {
            std::thread::sleep(Duration::from_secs(60));
        }
    }

    fn open_pty() -> (File, File) {
        let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
        fcntl_setfd(&master, FdFlags::CLOEXEC).unwrap();
        grantpt(&master).unwrap();
        unlockpt(&master).unwrap();
        let slave_name = ptsname(&master, Vec::new()).unwrap();
        let slave = OpenOptions::new()
            .read(true)
            .write(true)
            .open(Path::new(std::ffi::OsStr::from_bytes(
                slave_name.to_bytes(),
            )))
            .unwrap();
        (master.into(), slave)
    }

    struct CallerFixture {
        root: TempDir,
        herdr_socket: PathBuf,
        daemon_cmd: PathBuf,
        receiver_cmd: PathBuf,
        _pty_masters: [File; 2],
        daemon: AsyncChild,
        receiver: AsyncChild,
        claude: AsyncChild,
        herdr: JoinHandle<()>,
        worker: AsyncChild,
        server: AsyncChild,
        _process_lock: File,
    }

    impl Drop for CallerFixture {
        fn drop(&mut self) {
            for sock in [&self.receiver_cmd, &self.daemon_cmd] {
                if let Ok(mut stream) = StdUnixStream::connect(sock) {
                    let _ = writeln!(stream, "{{\"stop\":true}}");
                }
            }
            self.herdr.abort();
            let _ = self.receiver.start_kill();
            let _ = self.daemon.start_kill();
            let _ = self.claude.start_kill();
            let _ = self.worker.start_kill();
            let _ = self.server.start_kill();
        }
    }

    fn stage_executable(source: &Path, destination: &Path) {
        fs::copy(source, destination).unwrap();
    }

    fn lock_fixture_across_processes() -> File {
        let uid = rustix::process::geteuid().as_raw();
        let path = std::env::temp_dir().join(format!("azami-test-agy-herdr-seat-{uid}.lock"));
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .mode(0o600)
            .open(path)
            .unwrap();
        file.lock().unwrap();
        file
    }

    fn start_fake_herdr(socket: &Path, agy_pid: u32, claude_pid: u32) -> JoinHandle<()> {
        let listener = UnixListener::bind(socket).unwrap();
        let codex_pid = std::process::id();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let mut stream = AsyncBufReader::new(stream);
                    let mut line = String::new();
                    loop {
                        line.clear();
                        if stream.read_line(&mut line).await.unwrap_or(0) == 0 {
                            return;
                        }
                        let request: Value = serde_json::from_str(&line).unwrap();
                        let panes = vec![
                            json!({
                                "pane_id": AGY_PANE,
                                "terminal_id": "term-agy",
                                "workspace_id": "work",
                                "tab_id": "tab-1",
                                "label": "agy-lead",
                                "agent": "agy",
                                "agent_session": null,
                            }),
                            json!({
                                "pane_id": CLAUDE_PANE,
                                "terminal_id": "term-claude",
                                "workspace_id": "work",
                                "tab_id": "tab-1",
                                "label": "claude-win",
                                "agent_session": {
                                    "source": "herdr:claude",
                                    "agent": "claude",
                                    "kind": "id",
                                    "value": CLAUDE_SESSION,
                                },
                            }),
                            json!({
                                "pane_id": CODEX_PANE,
                                "terminal_id": "term-codex",
                                "workspace_id": "work",
                                "tab_id": "tab-1",
                                "label": "codex-win",
                                "agent_session": {
                                    "source": "fixture",
                                    "agent": "codex",
                                    "kind": "id",
                                    "value": CODEX_SESSION,
                                },
                            }),
                        ];
                        let method = request["method"].as_str();
                        let result = match method {
                            Some("events.subscribe") => json!({"type": "subscription_started"}),
                            Some("session.snapshot") => json!({
                                "type": "session_snapshot",
                                "snapshot": {
                                    "panes": panes,
                                    "tabs": [{"tab_id": "tab-1", "workspace_id": "work", "number": 1}],
                                    "workspaces": [{"workspace_id": "work", "number": 1}],
                                },
                            }),
                            Some("pane.get") => {
                                let id = request["params"]["pane_id"].as_str().unwrap_or_default();
                                let Some(pane) = panes.into_iter().find(|row| row["pane_id"] == id)
                                else {
                                    return;
                                };
                                json!({"type": "pane_info", "pane": pane})
                            }
                            Some("pane.process_info") => {
                                let id = request["params"]["pane_id"].as_str().unwrap_or_default();
                                let foreground = match id {
                                    AGY_PANE => json!([{"pid": agy_pid, "name": "agy"}]),
                                    CLAUDE_PANE => json!([{"pid": claude_pid, "name": "claude"}]),
                                    CODEX_PANE => json!([{"pid": codex_pid, "name": "codex"}]),
                                    _ => json!([]),
                                };
                                json!({
                                    "type": "pane_process_info",
                                    "process_info": {
                                        "pane_id": id,
                                        "foreground_processes": foreground,
                                    },
                                })
                            }
                            _ => return,
                        };
                        let reply = format!("{}\n", json!({"id": request["id"], "result": result}));
                        if stream.get_mut().write_all(reply.as_bytes()).await.is_err() {
                            return;
                        }
                    }
                });
            }
        })
    }

    async fn server_ready(address: SocketAddr) -> bool {
        let Ok(mut stream) = AsyncTcpStream::connect(address).await else {
            return false;
        };
        if stream
            .write_all(b"GET /readyz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
            .await
            .is_err()
        {
            return false;
        }
        let mut response = [0_u8; 12];
        stream.read_exact(&mut response).await.is_ok() && &response == b"HTTP/1.1 200"
    }

    impl CallerFixture {
        async fn start() -> Self {
            let process_lock = tokio::task::spawn_blocking(lock_fixture_across_processes)
                .await
                .unwrap();
            let root = tempfile::Builder::new()
                .permissions(fs::Permissions::from_mode(0o700))
                .tempdir_in("/tmp")
                .unwrap();
            let base = root.path();
            for relative in [
                "home",
                "home/.claude",
                "home/.claude/sessions",
                "home/.local/state",
                "config/azami",
                "data",
                "runtime",
                "runtime/azami-hooks",
                "bin",
            ] {
                fs::DirBuilder::new()
                    .recursive(true)
                    .mode(0o700)
                    .create(base.join(relative))
                    .unwrap();
            }
            let current_test = std::env::current_exe().unwrap();
            let agy_bin = base.join("bin/agy");
            let claude_bin = base.join("bin/claude");
            stage_executable(&current_test, &agy_bin);
            stage_executable(&current_test, &claude_bin);

            let daemon_cmd = base.join("daemon-cmd.sock");
            let daemon_ready = base.join("daemon.ready");
            let daemon = Command::new(&agy_bin)
                .args(["--nocapture", "server", "run"])
                .env_clear()
                .env("AZAMI_TEST_AGY_ROLE", "daemon")
                .env("AZAMI_TEST_AGY_CMD_SOCK", &daemon_cmd)
                .env("AZAMI_TEST_AGY_READY", &daemon_ready)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .kill_on_drop(true)
                .spawn()
                .unwrap();
            let daemon_addr = timeout(Duration::from_secs(5), async {
                loop {
                    if let Ok(text) = fs::read_to_string(&daemon_ready)
                        && !text.trim().is_empty()
                        && daemon_cmd.exists()
                    {
                        break text.trim().to_owned();
                    }
                    sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .expect("Antigravity daemon ready");

            let (agy_master, slave) = open_pty();
            let receiver_cmd = base.join("receiver-cmd.sock");
            let receiver_ready = base.join("receiver.ready");
            let receiver = Command::new(&agy_bin)
                .args(["--exact", "serve_agy_fixture_server_or_run", "--nocapture"])
                .env_clear()
                .env("HOME", base.join("home"))
                .env("XDG_RUNTIME_DIR", base.join("runtime"))
                .env("AZAMI_TEST_AGY_ROLE", "receiver")
                .env("AZAMI_TEST_AGY_DAEMON", &daemon_addr)
                .env("AZAMI_TEST_AGY_CMD_SOCK", &receiver_cmd)
                .env("AZAMI_TEST_AGY_READY", &receiver_ready)
                .stdin(slave.try_clone().unwrap())
                .stdout(slave.try_clone().unwrap())
                .stderr(slave)
                .kill_on_drop(true)
                .spawn()
                .unwrap();
            let agy_pid: u32 = timeout(Duration::from_secs(5), async {
                loop {
                    if let Ok(text) = fs::read_to_string(&receiver_ready)
                        && let Ok(pid) = text.trim().parse()
                        && receiver_cmd.exists()
                    {
                        break pid;
                    }
                    sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .expect("Antigravity PTY receiver ready");
            assert!(
                fs::read_dir(base.join("runtime/azami-hooks/receipt.sock.agy"))
                    .expect("Antigravity status directory created")
                    .filter_map(Result::ok)
                    .any(|entry| entry.path().extension().is_some_and(|ext| ext == "json"))
            );

            let (claude_master, claude_slave) = open_pty();
            let claude_ready = base.join("claude.ready");
            let claude = Command::new(&claude_bin)
                .args(["--exact", "serve_agy_fixture_server_or_run", "--nocapture"])
                .env_clear()
                .env("HOME", base.join("home"))
                .env("XDG_CONFIG_HOME", base.join("config"))
                .env("XDG_RUNTIME_DIR", base.join("runtime"))
                .env("AZAMI_TEST_AGY_ROLE", "claude")
                .env("AZAMI_TEST_AGY_READY", &claude_ready)
                .stdin(claude_slave.try_clone().unwrap())
                .stdout(claude_slave.try_clone().unwrap())
                .stderr(claude_slave)
                .kill_on_drop(true)
                .spawn()
                .unwrap();
            let claude_pid: u32 = timeout(Duration::from_secs(5), async {
                loop {
                    if let Ok(text) = fs::read_to_string(&claude_ready)
                        && let Ok(pid) = text.trim().parse()
                    {
                        break pid;
                    }
                    sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .expect("Claude peer ready");

            let api_listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let health_listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let api_addr = api_listener.local_addr().unwrap();
            let health_addr = health_listener.local_addr().unwrap();
            drop((api_listener, health_listener));
            let origin = format!("http://{api_addr}");
            let database_url =
                format!("sqlite://{}?mode=rwc", base.join("ledger.sqlite").display());
            fs::write(
                base.join("server.toml"),
                format!(
                    "listen = '{api_addr}'\nhealth_port = {}\ndatabase_url = {database_url:?}\n",
                    health_addr.port(),
                ),
            )
            .unwrap();
            let config_toml = base.join("config/azami/config.toml");
            fs::write(
                &config_toml,
                format!("version = 1\nserver_url = '{origin}'\n"),
            )
            .unwrap();
            crate::herdr_registration::register(&base.join("config"));
            azami_config::prepare_worker_adapter(&config_toml, "herdr", true, None).unwrap()()
                .unwrap();

            let enrollment = crate::enrolled_worker::seed(&database_url, &origin).await;
            assert!(!enrollment.node_id.is_empty());
            let target =
                azami_config::CredentialTarget::new(&origin, azami_config::CredentialScope::Worker)
                    .unwrap();
            azami_config::CredentialStore::new(
                Some(base.join("data/azami/credentials")),
                azami_config::OsKeyring,
            )
            .save_enrollment(&target, Ok(enrollment.credential))
            .unwrap();
            azami_config::save_worker_origin(&base.join("config/azami/worker-origin"), &origin)
                .unwrap();

            let herdr_socket = base.join("herdr.sock");
            let herdr = start_fake_herdr(&herdr_socket, agy_pid, claude_pid);

            let mut server = Command::new(AZAMI)
                .env_clear()
                .current_dir(base)
                .env("HOME", base.join("home"))
                .env("XDG_CONFIG_HOME", base.join("config"))
                .env("XDG_DATA_HOME", base.join("data"))
                .env("XDG_STATE_HOME", base.join("home/.local/state"))
                .env("XDG_RUNTIME_DIR", base.join("runtime"))
                .args(["server", "start", "--config"])
                .arg(base.join("server.toml"))
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .kill_on_drop(true)
                .spawn()
                .unwrap();
            timeout(Duration::from_secs(10), async {
                while !server_ready(health_addr).await {
                    assert!(
                        server.try_wait().unwrap().is_none(),
                        "fixture Server exited"
                    );
                    sleep(Duration::from_millis(25)).await;
                }
            })
            .await
            .expect("fixture Server ready");

            let worker = Command::new(AZAMI)
                .env_clear()
                .current_dir(base)
                .env("HOME", base.join("home"))
                .env("XDG_CONFIG_HOME", base.join("config"))
                .env("XDG_DATA_HOME", base.join("data"))
                .env("XDG_STATE_HOME", base.join("home/.local/state"))
                .env("XDG_RUNTIME_DIR", base.join("runtime"))
                .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &herdr_socket)
                .args(["--json", "worker", "start"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .kill_on_drop(true)
                .spawn()
                .unwrap();

            let fixture = Self {
                root,
                herdr_socket,
                daemon_cmd,
                receiver_cmd,
                _pty_masters: [agy_master, claude_master],
                daemon,
                receiver,
                claude,
                herdr,
                worker,
                server,
                _process_lock: process_lock,
            };

            let mut last_create = Value::Null;
            if timeout(Duration::from_secs(10), async {
                loop {
                    let (code, created) =
                        fixture.invoke_via(&fixture.receiver_cmd, &["team", "create", "demo"], &[]);
                    last_create = json!({"code": code, "body": created});
                    if code == Some(0) {
                        break;
                    }
                    sleep(Duration::from_millis(50)).await;
                }
            })
            .await
            .is_err()
            {
                panic!("team create from Antigravity receiver did not succeed: {last_create}");
            }

            let mut last_add = Value::Null;
            if timeout(Duration::from_secs(10), async {
                loop {
                    let (code, added) = fixture.invoke_via(
                        &fixture.receiver_cmd,
                        &[
                            "member",
                            "add",
                            "--team",
                            "demo",
                            "--new-role",
                            "claude-role@claude-win",
                            "--new-role",
                            "codex-role@codex-win",
                        ],
                        &[],
                    );
                    last_add = json!({"code": code, "body": added});
                    if code == Some(0) {
                        break;
                    }
                    sleep(Duration::from_millis(50)).await;
                }
            })
            .await
            .is_err()
            {
                panic!("member add Claude and Codex seats did not succeed: {last_add}");
            }
            fixture
        }

        fn base_env(&self, pane: &str) -> Vec<(String, String)> {
            let base = self.root.path();
            vec![
                ("HOME".into(), base.join("home").display().to_string()),
                (
                    "XDG_CONFIG_HOME".into(),
                    base.join("config").display().to_string(),
                ),
                (
                    "XDG_DATA_HOME".into(),
                    base.join("data").display().to_string(),
                ),
                (
                    "XDG_STATE_HOME".into(),
                    base.join("home/.local/state").display().to_string(),
                ),
                (
                    "XDG_RUNTIME_DIR".into(),
                    base.join("runtime").display().to_string(),
                ),
                ("HERDR_PANE_ID".into(), pane.into()),
                (
                    azami_config::WORKER_PROVIDER_SOCKET_ENV.into(),
                    self.herdr_socket.display().to_string(),
                ),
            ]
        }

        fn invoke_via(
            &self,
            socket: &Path,
            args: &[&str],
            extra_env: &[(&str, &str)],
        ) -> (Option<i32>, Value) {
            let mut env = self.base_env(AGY_PANE);
            for &(k, v) in extra_env {
                env.push((k.into(), v.into()));
            }
            let mut full_args = vec!["--lang", "en", "--json"];
            full_args.extend_from_slice(args);
            let mut stream = StdUnixStream::connect(socket).unwrap();
            writeln!(stream, "{}", json!({"args": full_args, "env": env})).unwrap();
            stream.flush().unwrap();
            let mut reply = String::new();
            BufReader::new(stream).read_line(&mut reply).unwrap();
            let reply: Value = serde_json::from_str(&reply).unwrap();
            let code = reply["code"].as_i64().map(|value| value as i32);
            let stream_text = if code == Some(0) {
                reply["stdout"].as_str().unwrap_or_default()
            } else {
                reply["stderr"].as_str().unwrap_or_default()
            };
            let parsed =
                serde_json::from_str(stream_text).unwrap_or_else(|_| json!({"raw": stream_text}));
            (code, parsed)
        }

        async fn invoke_reparented_to_init(
            &self,
            pane: &str,
            args: &[&str],
            extra_env: &[(&str, &str)],
        ) -> (i32, Value) {
            let id = format!(
                "detached-{}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            );
            let out_path = self.root.path().join(format!("{id}.out"));
            let err_path = self.root.path().join(format!("{id}.err"));
            let code_path = self.root.path().join(format!("{id}.code"));
            let done_path = self.root.path().join(format!("{id}.done"));

            let mut command = Command::new("/bin/sh");
            command.env_clear().current_dir(self.root.path());
            for (k, v) in self.base_env(pane) {
                command.env(k, v);
            }
            for &(k, v) in extra_env {
                command.env(k, v);
            }
            command
                .arg("-c")
                .arg(
                    "(\
                        sleep 0.05; \
                        \"$1\" --lang en --json \"$6\" \"$7\" >\"$2\" 2>\"$3\"; \
                        printf '%s' \"$?\" >\"$4\"; \
                        mv \"$4\" \"$5\"\
                    ) >/dev/null 2>&1 &",
                )
                .arg("sh")
                .arg(AZAMI)
                .arg(&out_path)
                .arg(&err_path)
                .arg(&code_path)
                .arg(&done_path)
                .arg(args[0])
                .arg(args[1]);
            assert!(command.status().await.unwrap().success());

            let code: i32 = timeout(Duration::from_secs(10), async {
                loop {
                    if let Ok(text) = fs::read_to_string(&done_path) {
                        break text.trim().parse().unwrap();
                    }
                    sleep(Duration::from_millis(20)).await;
                }
            })
            .await
            .expect("detached CLI invocation finished");
            let bytes = fs::read(if code == 0 { &out_path } else { &err_path }).unwrap();
            let parsed: Value = serde_json::from_slice(&bytes).unwrap_or_else(|error| {
                panic!("{args:?}: {error}: {}", String::from_utf8_lossy(&bytes))
            });
            (code, parsed)
        }
    }

    #[tokio::test]
    async fn detached_herdr_caller_cannot_authorize_an_antigravity_seat() {
        let _guard = FIXTURE_LOCK.lock().await;
        let fixture = CallerFixture::start().await;
        for args in [["member", "show"], ["task", "list"]] {
            let (code, output) = fixture
                .invoke_reparented_to_init(AGY_PANE, &args, &[])
                .await;
            assert_eq!(
                code, 15,
                "detached Herdr caller authorized Antigravity seat for {args:?}: {output}"
            );
            assert_eq!(
                output["code"], "client_member_credential_rejected",
                "{output}"
            );
            assert_eq!(
                output["diagnostic"]["reason"], "member_pane_context_missing",
                "{output}"
            );
        }
    }

    fn shown_role(shown: &Value) -> Option<&str> {
        shown["result"]["contexts"][0]["result"]["member_overview"]["members"][0]["role_id"]
            .as_str()
    }

    #[tokio::test]
    async fn verified_antigravity_shared_callers_still_authorize_their_seat() {
        let _guard = FIXTURE_LOCK.lock().await;
        let fixture = CallerFixture::start().await;
        let daemon_env = [("ANTIGRAVITY_CONVERSATION_ID", AGY_SESSION)];
        for (label, socket, env) in [
            ("receiver", &fixture.receiver_cmd, &[][..]),
            ("daemon", &fixture.daemon_cmd, &daemon_env[..]),
        ] {
            let (code, shown) = fixture.invoke_via(socket, &["member", "show"], env);
            assert_eq!(code, Some(0), "{label} member show: {shown}");
            assert_eq!(shown_role(&shown), Some("lead"), "{shown}");
            let (code, tasks) = fixture.invoke_via(socket, &["task", "list"], env);
            assert_eq!(code, Some(0), "{label} task list: {tasks}");
        }
    }

    /// The record published by the receiver's title callback.
    struct WindowStatus {
        path: PathBuf,
        reported: Value,
    }

    impl WindowStatus {
        fn of(fixture: &CallerFixture) -> Self {
            let directory = fixture
                .root
                .path()
                .join("runtime/azami-hooks/receipt.sock.agy");
            let path = fs::read_dir(directory)
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .find(|path| path.extension().is_some_and(|ext| ext == "json"))
                .unwrap();
            let reported = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            Self { path, reported }
        }

        /// Publish atomically, as the callback does.
        fn report(&self, conversation: Option<&str>) {
            let mut status = self.reported.clone();
            status["conversation_id"] = conversation.into();
            status["fresh_window"] = conversation.is_none().into();
            let next = self.path.with_extension("next");
            fs::write(&next, status.to_string()).unwrap();
            fs::set_permissions(&next, fs::Permissions::from_mode(0o600)).unwrap();
            fs::rename(&next, &self.path).unwrap();
        }
    }

    /// Run a daemon command and report `conversation` while it is still waiting.
    fn show_member_before_report(
        fixture: &CallerFixture,
        status: &WindowStatus,
        conversation: &str,
    ) -> (Option<i32>, Value) {
        status.report(None);
        std::thread::scope(|scope| {
            let (reply, replies) = std::sync::mpsc::channel();
            scope.spawn(move || reply.send(show_member_from_daemon(fixture)));
            let early = replies.recv_timeout(Duration::from_millis(500));
            status.report(Some(conversation));
            assert!(
                early.is_err(),
                "the command was refused before its window reported the conversation: {early:?}"
            );
            replies.recv_timeout(Duration::from_secs(20)).unwrap()
        })
    }

    fn show_member_from_daemon(fixture: &CallerFixture) -> (Option<i32>, Value) {
        fixture.invoke_via(
            &fixture.daemon_cmd,
            &["member", "show"],
            &[("ANTIGRAVITY_CONVERSATION_ID", AGY_SESSION)],
        )
    }

    #[tokio::test]
    async fn antigravity_command_waits_for_its_window_to_report_the_conversation() {
        let _guard = FIXTURE_LOCK.lock().await;
        let fixture = CallerFixture::start().await;
        let status = WindowStatus::of(&fixture);
        let (code, shown) = show_member_before_report(&fixture, &status, AGY_SESSION);
        assert_eq!(code, Some(0), "member show after the report: {shown}");
        assert_eq!(shown_role(&shown), Some("lead"), "{shown}");
    }

    #[tokio::test]
    async fn antigravity_command_never_borrows_an_unreported_or_different_window() {
        const OTHER_SESSION: &str = "0d9b6c1e-2f47-4a83-8c15-7e6a5b4c3d21";
        let _guard = FIXTURE_LOCK.lock().await;
        let fixture = CallerFixture::start().await;
        let status = WindowStatus::of(&fixture);
        let assert_refused = |label: &str, (code, output): (Option<i32>, Value), reason, retry| {
            assert_ne!(code, Some(0), "{label}: {output}");
            assert_eq!(output["diagnostic"]["reason"], reason, "{label}: {output}");
            assert_eq!(output["retry_safe"], retry, "{label}: {output}");
        };
        let missing = "member_pane_context_missing";

        // The only window reports another conversation by the end of the wait.
        assert_refused(
            "late different conversation",
            show_member_before_report(&fixture, &status, OTHER_SESSION),
            missing,
            false,
        );
        // Nothing can still arrive, so these are refused without waiting.
        assert_refused(
            "different conversation",
            show_member_from_daemon(&fixture),
            missing,
            false,
        );
        fs::remove_file(&status.path).unwrap();
        assert_refused(
            "no title callback",
            show_member_from_daemon(&fixture),
            missing,
            false,
        );

        // A lone unreported window is not proof that it is the caller.
        let config = fixture.root.path().join("config/azami/config.toml");
        let mut settings = fs::read_to_string(&config).unwrap();
        settings.push_str("\n[client]\nunary_deadline_ms = 1000\n");
        fs::write(&config, settings).unwrap();
        status.report(None);
        assert_refused(
            "unreported",
            show_member_from_daemon(&fixture),
            "member_observation_unavailable",
            true,
        );
    }

    #[tokio::test]
    async fn herdr_claude_seat_still_authorizes_member_commands() {
        let _guard = FIXTURE_LOCK.lock().await;
        let fixture = CallerFixture::start().await;
        let env = [("CLAUDE_CODE_SESSION_ID", CLAUDE_SESSION)];
        let (code, shown) = fixture
            .invoke_reparented_to_init(CLAUDE_PANE, &["member", "show"], &env)
            .await;
        assert_eq!(code, 0, "Claude member show: {shown}");
        assert_eq!(shown_role(&shown), Some("claude-role"), "{shown}");
        let (code, tasks) = fixture
            .invoke_reparented_to_init(CLAUDE_PANE, &["task", "list"], &env)
            .await;
        assert_eq!(code, 0, "Claude task list: {tasks}");
    }

    #[tokio::test]
    async fn herdr_codex_seat_still_authorizes_member_commands() {
        let _guard = FIXTURE_LOCK.lock().await;
        let fixture = CallerFixture::start().await;
        let (code, shown) = fixture
            .invoke_reparented_to_init(CODEX_PANE, &["member", "show"], &[])
            .await;
        assert_eq!(code, 0, "Codex member show: {shown}");
        assert_eq!(shown_role(&shown), Some("codex-role"), "{shown}");
        let (code, tasks) = fixture
            .invoke_reparented_to_init(CODEX_PANE, &["task", "list"], &[])
            .await;
        assert_eq!(code, 0, "Codex task list: {tasks}");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn adopted_herdr_picker_still_authorizes_an_antigravity_seat() {
        let _guard = FIXTURE_LOCK.lock().await;
        let fixture = CallerFixture::start().await;
        let base = fixture.root.path();

        let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
        fcntl_setfd(&master, FdFlags::CLOEXEC).unwrap();
        grantpt(&master).unwrap();
        unlockpt(&master).unwrap();
        let slave_name = ptsname(&master, Vec::new()).unwrap();
        let slave = OpenOptions::new()
            .read(true)
            .write(true)
            .open(Path::new(std::ffi::OsStr::from_bytes(
                slave_name.to_bytes(),
            )))
            .unwrap();
        tcsetwinsize(
            &slave,
            Winsize {
                ws_row: 29,
                ws_col: 92,
                ws_xpixel: 0,
                ws_ypixel: 0,
            },
        )
        .unwrap();
        let mut popup = StdCommand::new(AZAMI)
            .env_clear()
            .current_dir(base)
            .env("HOME", base.join("home"))
            .env("XDG_CONFIG_HOME", base.join("config"))
            .env("XDG_DATA_HOME", base.join("data"))
            .env("XDG_STATE_HOME", base.join("home/.local/state"))
            .env("XDG_RUNTIME_DIR", base.join("runtime"))
            .env("HERDR_PANE_ID", "not-the-launching-window")
            .env("NO_COLOR", "1")
            .env("HERDR_SOCKET_PATH", &fixture.herdr_socket)
            .env(
                azami_config::WORKER_PROVIDER_SOCKET_ENV,
                &fixture.herdr_socket,
            )
            .env(
                "HERDR_PLUGIN_CONTEXT_JSON",
                json!({
                    "focused_pane_id": AGY_PANE,
                    "workspace_id": "work",
                    "focused_pane_cwd": base,
                })
                .to_string(),
            )
            .args(["--lang", "en", "herdr-picker-popup"])
            .stdin(slave.try_clone().unwrap())
            .stdout(slave.try_clone().unwrap())
            .stderr(slave)
            .spawn()
            .unwrap();
        let mut terminal: File = master.into();

        let wait_frame = |terminal: &mut File, expected: &str, settled: bool| {
            let deadline = Instant::now() + Duration::from_secs(8);
            let mut screen = Vec::new();
            let mut buffer = [0_u8; 4096];
            loop {
                let remaining = deadline.saturating_duration_since(Instant::now());
                assert!(
                    !remaining.is_zero(),
                    "missing {expected:?} in picker output: {}",
                    String::from_utf8_lossy(&screen)
                );
                let wait = Timespec {
                    tv_sec: remaining.as_secs() as i64,
                    tv_nsec: remaining.subsec_nanos().into(),
                };
                let mut fds = [PollFd::new(&*terminal, PollFlags::IN)];
                match poll(&mut fds, Some(&wait)) {
                    Ok(0) | Err(rustix::io::Errno::INTR) => continue,
                    other => {
                        other.unwrap();
                    }
                }
                match terminal.read(&mut buffer) {
                    Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                    Ok(0) => panic!("picker closed before {expected:?}"),
                    Ok(count) => {
                        screen.extend_from_slice(&buffer[..count]);
                        let rendered = String::from_utf8_lossy(&screen);
                        if rendered.contains(expected)
                            && (!settled || rendered.contains("Connected"))
                        {
                            return;
                        }
                    }
                    Err(error) => panic!("picker read failed: {error}"),
                }
            }
        };

        tokio::task::block_in_place(|| {
            wait_frame(&mut terminal, "Team demo", true);
            terminal.write_all(b"\t\x1b[C\r").unwrap();
            wait_frame(&mut terminal, "confirm closure", false);
            terminal.write_all(b"\r").unwrap();
        });

        timeout(Duration::from_secs(8), async {
            loop {
                let (code, teams) =
                    fixture.invoke_via(&fixture.receiver_cmd, &["team", "list"], &[]);
                if code == Some(0)
                    && teams["result"]["teams"]
                        .as_array()
                        .is_some_and(|rows| rows.is_empty())
                {
                    break;
                }
                sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .expect("adopted Herdr picker closed Team demo from Antigravity seat");
        let _ = popup.kill();
        let _ = popup.wait();
    }
}
