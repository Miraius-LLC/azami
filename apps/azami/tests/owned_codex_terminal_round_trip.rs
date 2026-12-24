//! Opt-in macOS acceptance using the real Codex CLI and a local Responses endpoint.
#![cfg(target_os = "macos")]

#[path = "support/enrolled_worker.rs"]
mod enrolled_worker;
#[path = "support/fixture_operator.rs"]
mod fixture_operator;
#[allow(dead_code)]
#[path = "support/pairing_terminal.rs"]
mod pairing_terminal;
#[cfg(feature = "bundled-herdr")]
#[path = "../src/worker_service/restart_request.rs"]
mod restart_request;

use std::{
    collections::HashMap,
    ffi::OsString,
    fs::{self, File},
    io,
    os::unix::process::CommandExt as _,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use axum::{Json, Router, body::Body, extract::State, http::Response, routing::get};
use azami_cli::quote_shell_word as shell;
use azami_config::{CredentialScope, CredentialStore, CredentialTarget, OsKeyring};
use azami_formation::{DeliveryReceiptSource, DeliveryReceiptStage, RunId, RunTransition};
use azami_storage::{MigrationMode, Storage, test_fixtures::fixture_ledger_write_counts};
use pairing_terminal::Terminal;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _},
    net::{TcpListener, UnixStream},
    process::Command as AsyncCommand,
    sync::Notify,
    time::{sleep, timeout},
};

const TEAM: &str = "fixture";
const OPERATOR: &str = "fixture-codex-operator";
const BOOTSTRAP: &str = "fixture-codex-bootstrap";
const COMMAND_ID: &str = "native-owned-fixture-task";
const TASK: &str = "task:native-owned-fixture-task";
const SUMMARY: &str = "Fresh terminal fixture: return the sum of 2 and 2";
const TASK_PROMPT: &str = "Read your assigned Task task:native-owned-fixture-task ";
#[cfg(feature = "bundled-herdr")]
const CLOSED_TASK: &str = "task:closed-window-fixture-task";
const REOPEN_TASK: &str = "task:reopened-owned-fixture-task";
const REOPEN_TASK_LIST_CALL: &str = "fixture-reopened-task-list";
const BUSY_PROMPT: &str = "Hold the fixture model response";
const BUSY_MESSAGE: &str = "Fixture Message for the working Codex window.";
const REBOUND_MESSAGE: &str = "Fixture Message for the rebound Codex window.";
const REOPEN_MESSAGE: &str = "Fixture Message for the reopened Codex window.";
#[cfg(feature = "bundled-herdr")]
const REOPEN_REPLY: &str = "The reopened Codex window replied from its Member seat.";
const IDLE_MESSAGE: &str = "Fixture Message for the idle Codex window.";
const READY: &str = "Codex conversation ready.";
const IDLE: &str = "Ctrl+D";
const TIMEOUT: Duration = Duration::from_secs(20);

type Steps = Arc<Mutex<HashMap<String, String>>>;

#[derive(Default)]
struct BusyTurn {
    entered: Notify,
    release: Notify,
    released: AtomicBool,
    received: Notify,
    idle_received: Notify,
    reopened_task_list: Mutex<Option<Value>>,
    reopened_task_list_requested: AtomicBool,
    first_task_tool_call: Mutex<Option<String>>,
}

impl BusyTurn {
    fn resume(&self) {
        self.released.store(true, Ordering::Relaxed);
        self.release.notify_one();
    }
}

async fn response(
    State((steps, busy)): State<(Steps, Arc<BusyTurn>)>,
    Json(body): Json<Value>,
) -> Response<Body> {
    let user_text = body["input"]
        .as_array()
        .into_iter()
        .flatten()
        .rev()
        .find(|item| item["role"] == "user")
        .into_iter()
        .flat_map(|item| item["content"].as_array().into_iter().flatten())
        .filter_map(|part| part["text"].as_str())
        .collect::<Vec<_>>();
    if let Some(output) = body["input"]
        .as_array()
        .into_iter()
        .flatten()
        .find_map(|item| {
            (item["type"] == "function_call_output" && item["call_id"] == REOPEN_TASK_LIST_CALL)
                .then(|| item["output"].clone())
        })
    {
        *busy.reopened_task_list.lock().unwrap() = Some(output);
    }
    let list_reopened_task = user_text.iter().any(|text| text.contains(REOPEN_TASK))
        && !busy
            .reopened_task_list_requested
            .swap(true, Ordering::SeqCst);
    let holding = user_text.contains(&BUSY_PROMPT);
    let has_first_task = user_text.iter().any(|text| text.contains(TASK));
    if has_first_task {
        let call = busy.first_task_tool_call.lock().unwrap();
        let returned = call.as_ref().is_some_and(|id| {
            body["input"].as_array().into_iter().flatten().any(|item| {
                item["type"] == "function_call_output" && item["call_id"] == id.as_str()
            })
        });
        eprintln!("First Task reached the model (tool result present: {returned})");
    }
    if user_text.iter().any(|text| {
        text.contains(IDLE_MESSAGE)
            || text.contains(REBOUND_MESSAGE)
            || text.contains(REOPEN_MESSAGE)
    }) {
        busy.idle_received.notify_one();
    } else if user_text.iter().any(|text| text.contains(BUSY_MESSAGE)) {
        busy.received.notify_one();
    } else if holding && !busy.released.load(Ordering::Relaxed) {
        busy.entered.notify_one();
        busy.release.notified().await;
    }

    let mut commands = steps.lock().unwrap();
    let command = body["input"]
        .as_array()
        .into_iter()
        .flatten()
        .rev()
        .filter(|item| item["role"] == "user")
        .flat_map(|item| item["content"].as_array().into_iter().flatten())
        .filter_map(|part| part["text"].as_str())
        .find_map(|text| {
            commands.remove(if text.contains(TASK) {
                TASK_PROMPT
            } else if text.contains(REOPEN_MESSAGE) {
                REOPEN_MESSAGE
            } else {
                text
            })
        })
        // The Worker logs its submission before the owner writes to Codex.
        // Keep the same turn alive while Codex takes up that input.
        .or_else(|| holding.then(|| "/usr/bin/true".to_owned()));
    drop(commands);

    let id = uuid::Uuid::new_v4().simple().to_string();
    if has_first_task && command.is_some() {
        *busy.first_task_tool_call.lock().unwrap() = Some(id.clone());
        eprintln!("The model requested the first Task inbox command");
    }
    let mut response = json!({"id": id, "object": "response", "model": "gpt-6-sol", "output": []});
    let item = match command {
        _ if list_reopened_task => {
            json!({
                "type":"function_call",
                "namespace":format!("mcp__{}", azami_mcp::MEMBER_SERVER_NAME),
                "name":azami_mcp::TASK_LIST,
                "call_id":REOPEN_TASK_LIST_CALL,
                "arguments":"{}"
            })
        }
        Some(cmd) => json!({"type":"function_call", "name":"exec_command", "call_id":id,
            "arguments":json!({"cmd":cmd, "login":false, "yield_time_ms":1000}).to_string()}),
        None => json!({"type":"message", "role":"assistant", "id":id,
            "content":[{"type":"output_text", "text":"Fixture complete."}]}),
    };
    let created = json!({"type":"response.created", "response":response});
    response["status"] = json!("completed");
    response["usage"] = json!({"input_tokens":1, "output_tokens":2, "total_tokens":3});
    let events = [
        created,
        json!({"type":"response.output_item.done", "item":item}),
        json!({"type":"response.completed", "response":response}),
    ];
    let body = events
        .iter()
        .map(|event| {
            format!(
                "event: {}\ndata: {event}\n\n",
                event["type"].as_str().unwrap()
            )
        })
        .collect::<String>();
    Response::builder()
        .header("content-type", "text/event-stream")
        .body(Body::from(body))
        .unwrap()
}

async fn until<T>(label: &str, mut check: impl AsyncFnMut() -> Option<T>) -> T {
    timeout(TIMEOUT, async {
        loop {
            if let Some(result) = check().await {
                return result;
            }
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("Timed out waiting for {label}"))
}

async fn wait_for_owned_submission(fixture: &Fixture, log: &str, message_id: &str) {
    let log = fixture.root.join(log);
    let submission = format!("Submitting owned Message delivery:{message_id}");
    until("Worker submits to the working Codex", async || {
        fs::read_to_string(&log)
            .ok()?
            .lines()
            .any(|line| line == submission)
            .then_some(())
    })
    .await;
}

struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        let Ok(None) = self.0.try_wait() else { return };
        let pid = rustix::process::Pid::from_raw(i32::try_from(self.0.id()).unwrap()).unwrap();
        let _ = rustix::process::kill_process(pid, rustix::process::Signal::TERM);
        for grace in [Duration::from_secs(2), Duration::from_secs(2)] {
            let deadline = Instant::now() + grace;
            while Instant::now() < deadline {
                if !matches!(self.0.try_wait(), Ok(None)) {
                    return;
                }
                thread::sleep(Duration::from_millis(10));
            }
            let _ = self.0.kill();
        }
        eprintln!("Fixture child {pid:?} did not exit after termination");
    }
}

struct Launch {
    terminal: Terminal,
    process: Process,
}

impl Launch {
    async fn wait_output(&mut self, expected: &str) {
        let mut output = Vec::new();
        let deadline = Instant::now() + TIMEOUT;
        until(expected, async || {
            self.terminal.read_output(&mut output, deadline);
            let display = String::from_utf8_lossy(&output);
            assert!(self.process.0.try_wait().unwrap().is_none(), "{display}");
            display.contains(expected).then_some(())
        })
        .await;
    }
}

struct Fixture {
    root: PathBuf,
    work: PathBuf,
    profile: PathBuf,
    azami: PathBuf,
    sandbox: PathBuf,
    environment: Vec<(&'static str, OsString)>,
    steps: Steps,
}

impl Fixture {
    fn new(root: &Path, codex: &Path, model_port: u16) -> Self {
        let home = root.join("h");
        let bin = root.join("bin");
        let profile = home.join("codex");
        let work = root.join("work");
        for path in [&bin, &work, &profile, &home.join("runtime")] {
            fs::create_dir_all(path).unwrap();
        }
        let azami = bin.join("azami");
        let source = std::env::var_os("AZAMI_TEST_BINARY")
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_azami").into());
        fs::copy(source, &azami).unwrap();
        fs::hard_link(std::env::current_exe().unwrap(), bin.join("terminal-entry")).unwrap();
        fs::hard_link(codex, bin.join("codex")).unwrap();
        let sandbox = root.join("sandbox.sb");
        let actual_home = json!(std::env::var("HOME").unwrap());
        let codex = json!(codex.to_str().unwrap());
        fs::write(&sandbox, format!(r#"
(version 1)
(allow default)
(deny network-outbound (remote ip))
(allow process-info*)
(allow network-outbound (remote ip "localhost:*"))
(deny process-exec (literal "/bin/launchctl"))
(deny file-read* (subpath {actual_home}))
(allow file-read* (literal {codex}))
(deny file-write* (subpath {actual_home}))
(deny mach-lookup (global-name "com.apple.securityd") (global-name "com.apple.securityd.xpc") (global-name "com.apple.SecurityServer"))
"#)).unwrap();
        let work_key = json!(work.canonicalize().unwrap());
        fs::write(
            profile.join("config.toml"),
            format!(
                r#"
model = "gpt-6-sol"
model_provider = "fixture"
cli_auth_credentials_store = "file"
approval_policy = "never"
sandbox_mode = "danger-full-access"
web_search = "disabled"
check_for_update_on_startup = false
[analytics]
enabled = false
[features]
daemon_updates = false
responses_websockets = false
[projects.{work_key}]
trust_level = "trusted"
[model_providers.fixture]
name = "Local fixture"
base_url = "http://127.0.0.1:{model_port}/v1"
wire_api = "responses"
supports_websockets = false
"#
            ),
        )
        .unwrap();
        fs::write(
            profile.join("auth.json"),
            r#"{"OPENAI_API_KEY":"local-fixture"}"#,
        )
        .unwrap();
        let environment = vec![
            (
                "PATH",
                std::env::join_paths([bin, "/usr/bin".into(), "/bin".into()]).unwrap(),
            ),
            ("HOME", home.clone().into()),
            ("CODEX_HOME", profile.clone().into()),
            ("XDG_CONFIG_HOME", home.join("config").into()),
            ("XDG_DATA_HOME", home.join("data").into()),
            ("XDG_RUNTIME_DIR", home.join("runtime").into()),
            ("TMPDIR", root.into()),
            ("TERM", "xterm-256color".into()),
            ("LANG", "en_US.UTF-8".into()),
            ("SHELL", "/bin/sh".into()),
            ("OPENAI_API_KEY", "local-fixture".into()),
            ("NO_PROXY", "*".into()),
            ("AZAMI_TEST_PTY_BINARY", azami.clone().into()),
            ("HERDR_PANE_ID", "unrelated-pane".into()),
            ("HERDR_SOCKET_PATH", root.join("stale-herdr.sock").into()),
        ];
        Self {
            root: root.into(),
            work,
            profile,
            azami,
            sandbox,
            environment,
            steps: Steps::default(),
        }
    }

    fn command(&self, program: &Path) -> Command {
        let mut command = Command::new("/usr/bin/sandbox-exec");
        command
            .args(["-f"])
            .arg(&self.sandbox)
            .arg(program)
            .env_clear()
            .envs(self.environment.iter().cloned())
            .current_dir(&self.work);
        command
    }

    async fn cli(&self, args: &[&str], input: Option<&str>) -> std::process::Output {
        self.cli_from(self.command(&self.azami), args, input).await
    }

    async fn cli_from(
        &self,
        command: Command,
        args: &[&str],
        input: Option<&str>,
    ) -> std::process::Output {
        let mut child = AsyncCommand::from(command)
            .arg("--json")
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        if let Some(input) = input {
            child
                .stdin
                .take()
                .unwrap()
                .write_all(input.as_bytes())
                .await
                .unwrap();
        }
        timeout(TIMEOUT, child.wait_with_output())
            .await
            .unwrap()
            .unwrap()
    }

    fn start(&self, name: &str, command: &mut Command) -> Process {
        let log = File::create(self.root.join(name)).unwrap();
        Process(
            command
                .stdin(Stdio::null())
                .stdout(log.try_clone().unwrap())
                .stderr(log)
                .spawn()
                .unwrap(),
        )
    }

    async fn launch(&self) -> Launch {
        let terminal = Terminal::new();
        let process = Process(
            self.command(&self.root.join("bin/terminal-entry"))
                .args(["--exact", "fixture_terminal_entry", "--nocapture"])
                .stdin(terminal.slave.try_clone().unwrap())
                .stdout(terminal.slave.try_clone().unwrap())
                .stderr(terminal.slave.try_clone().unwrap())
                .spawn()
                .unwrap(),
        );
        let mut launch = Launch { terminal, process };
        launch.wait_output(READY).await;
        launch
    }

    fn tool(&self, args: &[&str], input: Option<&str>) -> String {
        let command = std::iter::once(self.azami.to_str().unwrap())
            .chain(["--json"])
            .chain(args.iter().copied())
            .map(shell)
            .collect::<Vec<_>>()
            .join(" ");
        input.map_or_else(
            || command.clone(),
            |input| format!("printf '%s' {} | {command}", shell(input)),
        )
    }

    async fn step(
        &self,
        launch: &mut Launch,
        name: &str,
        args: &[&str],
        input: Option<&str>,
    ) -> Value {
        let marker = format!("FIXTURE-STEP-{name}");
        let out = self.root.join(format!("{name}.json"));
        let err = self.root.join(format!("{name}.err"));
        let done = self.root.join(format!("{name}.done"));
        let quote = |path: &Path| shell(path.to_str().unwrap());
        self.steps.lock().unwrap().insert(
            marker.clone(),
            format!(
                "{} > {} 2> {}; printf '%s' $? > {}",
                self.tool(args, input),
                quote(&out),
                quote(&err),
                quote(&done)
            ),
        );
        assert!(
            launch
                .terminal
                .read_output(&mut Vec::new(), Instant::now() + TIMEOUT),
            "PTY output did not drain before {name}"
        );
        launch.terminal.send(format!("{marker}\r").as_bytes());
        let status = until(name, async || {
            fs::read_to_string(&done).ok().filter(|s| !s.is_empty())
        })
        .await;
        assert_eq!(status, "0", "{name}: {}", fs::read_to_string(&err).unwrap());
        launch.wait_output(IDLE).await;
        eprintln!("{name}");
        serde_json::from_slice(&fs::read(out).unwrap()).unwrap()
    }
}

#[cfg(feature = "bundled-herdr")]
struct HerdrFixture {
    executable: PathBuf,
    _server: Process,
}

#[cfg(feature = "bundled-herdr")]
impl HerdrFixture {
    async fn start(fixture: &Fixture, path: &Path) -> Self {
        let executable = fixture.root.join("bin/herdr");
        fs::hard_link(path.canonicalize().unwrap(), &executable).unwrap();
        let log = File::create(fixture.root.join("herdr.log")).unwrap();
        let server = Process(
            fixture
                .command(&executable)
                .args(["--session", "fresh-codex-fixture", "server"])
                .stdout(log.try_clone().unwrap())
                .stderr(log)
                .spawn()
                .unwrap(),
        );
        let herdr = Self {
            executable,
            _server: server,
        };
        until("isolated Herdr ready", async || {
            herdr
                .command(fixture, &["pane", "list"])
                .await
                .status
                .success()
                .then_some(())
        })
        .await;
        herdr
    }

    async fn command(&self, fixture: &Fixture, args: &[&str]) -> std::process::Output {
        timeout(
            TIMEOUT,
            AsyncCommand::from(fixture.command(&self.executable))
                .args(["--session", "fresh-codex-fixture"])
                .args(args)
                .kill_on_drop(true)
                .output(),
        )
        .await
        .unwrap()
        .unwrap()
    }

    async fn empty_pane(&self, fixture: &Fixture) -> String {
        let created = self
            .command(
                fixture,
                &[
                    "workspace",
                    "create",
                    "--cwd",
                    fixture.work.to_str().unwrap(),
                ],
            )
            .await;
        assert!(
            created.status.success(),
            "{}",
            String::from_utf8_lossy(&created.stderr)
        );
        let created: Value = serde_json::from_slice(&created.stdout).unwrap();
        let pane = created["result"]["root_pane"]["pane_id"].as_str().unwrap();
        check(
            self.command(fixture, &["pane", "rename", pane, "fixture-reviewer"])
                .await,
        );
        pane.to_owned()
    }

    async fn run_codex(&self, fixture: &Fixture, pane: &str, args: &[&str]) {
        let mut command = vec![
            "pane",
            "run",
            pane,
            fixture.azami.to_str().unwrap(),
            "--lang",
            "en",
            "agent",
            "create",
            "codex",
        ];
        command.extend_from_slice(args);
        check(self.command(fixture, &command).await);
    }

    async fn enter(&self, fixture: &Fixture, pane: &str, prompt: &str) {
        check(
            self.command(fixture, &["pane", "send-text", pane, prompt])
                .await,
        );
        check(
            self.command(fixture, &["pane", "send-keys", pane, "enter"])
                .await,
        );
    }

    async fn step(
        &self,
        fixture: &Fixture,
        pane: &str,
        name: &str,
        args: &[&str],
        input: Option<&str>,
    ) -> Value {
        let output = fixture.root.join(format!("{name}.json"));
        let error = fixture.root.join(format!("{name}.err"));
        let done = fixture.root.join(format!("{name}.done"));
        fixture.steps.lock().unwrap().insert(
            name.into(),
            format!(
                "{} > {} 2> {}; printf '%s' $? > {}",
                fixture.tool(args, input),
                shell(output.to_str().unwrap()),
                shell(error.to_str().unwrap()),
                shell(done.to_str().unwrap())
            ),
        );
        self.enter(fixture, pane, name).await;
        let status = until(name, async || {
            fs::read_to_string(&done)
                .ok()
                .filter(|status| !status.is_empty())
        })
        .await;
        assert_eq!(
            status,
            "0",
            "{name}: {}",
            fs::read_to_string(error).unwrap()
        );
        until(IDLE, async || {
            let screen = self.command(fixture, &["pane", "read", pane]).await;
            String::from_utf8_lossy(&screen.stdout)
                .contains(IDLE)
                .then_some(())
        })
        .await;
        eprintln!("{name}");
        serde_json::from_slice(&fs::read(output).unwrap()).unwrap()
    }
}

#[cfg(feature = "bundled-herdr")]
async fn trust_fixture_hooks(fixture: &Fixture) {
    use tokio::io::{AsyncBufReadExt as _, BufReader};

    let mut server = AsyncCommand::from(fixture.command(&fixture.root.join("bin/codex")))
        .args(["app-server", "--listen", "stdio://"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut input = server.stdin.take().unwrap();
    let mut lines = BufReader::new(server.stdout.take().unwrap()).lines();
    let requests = [
        json!({"id":1,"method":"initialize","params":{"clientInfo":{"name":"fixture","version":"1"},"capabilities":{"experimentalApi":true}}}),
        json!({"method":"initialized"}),
        json!({"id":2,"method":"hooks/list","params":{"cwds":[fixture.work.canonicalize().unwrap()]}}),
    ];
    for request in requests {
        input
            .write_all(format!("{request}\n").as_bytes())
            .await
            .unwrap();
        let Some(id) = request.get("id") else {
            continue;
        };
        let reply = timeout(TIMEOUT, async {
            loop {
                let line = lines
                    .next_line()
                    .await
                    .unwrap()
                    .expect("Codex fixture response");
                let reply: Value = serde_json::from_str(&line).unwrap();
                if reply["id"] == *id {
                    break reply;
                }
            }
        })
        .await
        .unwrap();
        assert!(reply.get("error").is_none(), "{reply}");
        if id == 2 {
            use std::io::Write as _;
            let [hook] = reply["result"]["data"][0]["hooks"]
                .as_array()
                .unwrap()
                .as_slice()
            else {
                panic!("Expected a single fixture hook: {reply}")
            };
            let mut config = fs::OpenOptions::new()
                .append(true)
                .open(fixture.profile.join("config.toml"))
                .unwrap();
            writeln!(
                config,
                "\n[hooks.state.{}]\ntrusted_hash = {}",
                hook["key"], hook["currentHash"]
            )
            .unwrap();
        }
    }
    server.kill().await.unwrap();
}

#[test]
fn fixture_terminal_entry() {
    if let Some(binary) = std::env::var_os("AZAMI_TEST_PTY_BINARY") {
        rustix::process::setsid().unwrap();
        rustix::process::ioctl_tiocsctty(io::stdin()).unwrap();
        let error = Command::new(binary)
            .env_remove("AZAMI_TEST_PTY_BINARY")
            .args(["--lang", "en", "agent", "create", "codex"])
            .exec();
        panic!("Could not exec the isolated Azami launcher: {error}");
    }
}

fn check(output: std::process::Output) {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

async fn receipts(storage: &Storage, team: &RunId) -> Vec<azami_storage::LedgerEvent> {
    storage
        .read_run_events(team)
        .await
        .unwrap()
        .into_iter()
        .filter(|event| {
            matches!(
                event.entry.event.transition,
                RunTransition::RecordDeliveryReceipt { .. }
            )
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires the macOS sandbox and a native Codex binary in AZAMI_TEST_CODEX"]
async fn owned_codex_terminal_round_trip() {
    let database = if std::env::var_os("AZAMI_TEST_POSTGRES_ADMIN_URL").is_some() {
        Some(azami_storage::PostgresDatabase::create().await.unwrap())
    } else {
        None
    };
    terminal_round_trip(
        None,
        false,
        false,
        database.as_ref().map(azami_storage::PostgresDatabase::url),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires the macOS sandbox and a native Codex binary in AZAMI_TEST_CODEX"]
async fn message_reaches_busy_owned_codex_terminal() {
    terminal_round_trip(None, true, false, None).await;
}

#[cfg(feature = "bundled-herdr")]
#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires the macOS sandbox and native binaries in AZAMI_TEST_CODEX and AZAMI_TEST_HERDR"]
async fn dedicated_codex_terminal_receives_the_first_task() {
    let database = if std::env::var_os("AZAMI_TEST_POSTGRES_ADMIN_URL").is_some() {
        Some(azami_storage::PostgresDatabase::create().await.unwrap())
    } else {
        None
    };
    terminal_round_trip(
        Some(PathBuf::from(
            std::env::var_os("AZAMI_TEST_HERDR").expect("native Herdr binary"),
        )),
        false,
        false,
        database.as_ref().map(azami_storage::PostgresDatabase::url),
    )
    .await;
}

#[cfg(feature = "bundled-herdr")]
#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires macOS and native Codex and Herdr binaries"]
async fn owned_codex_recovers_after_server_and_link_reconnect() {
    let database = if std::env::var_os("AZAMI_TEST_POSTGRES_ADMIN_URL").is_some() {
        Some(azami_storage::PostgresDatabase::create().await.unwrap())
    } else {
        None
    };
    terminal_round_trip(
        Some(PathBuf::from(
            std::env::var_os("AZAMI_TEST_HERDR").expect("native Herdr binary"),
        )),
        false,
        true,
        database.as_ref().map(azami_storage::PostgresDatabase::url),
    )
    .await;
}

async fn terminal_round_trip(
    herdr_binary: Option<PathBuf>,
    check_busy: bool,
    reconnect: bool,
    postgres_url: Option<&str>,
) {
    let codex =
        fs::canonicalize(std::env::var_os("AZAMI_TEST_CODEX").expect("native Codex binary"))
            .unwrap();
    let root = tempfile::Builder::new()
        .prefix("az-ow-")
        .tempdir_in("/tmp")
        .unwrap();
    let model = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut fixture = Fixture::new(root.path(), &codex, model.local_addr().unwrap().port());
    if herdr_binary.is_some() {
        fixture
            .environment
            .push(("HERDR_SESSION", "fresh-codex-fixture".into()));
    }
    let busy = Arc::new(BusyTurn::default());
    let app = Router::new()
        .route("/v1/responses", axum::routing::post(response))
        .route(
            "/v1/models",
            get(async || Json(json!({"data":[],"models":[]}))),
        )
        .with_state((fixture.steps.clone(), Arc::clone(&busy)));
    let _model = tokio::spawn(async move { axum::serve(model, app).await.unwrap() });

    let api = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let health = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = api.local_addr().unwrap().port();
    let health_port = health.local_addr().unwrap().port();
    let origin = format!("http://127.0.0.1:{port}");
    #[cfg(not(feature = "bundled-herdr"))]
    assert!(!reconnect, "the reconnect scenario uses the Herdr fixture");
    #[cfg(feature = "bundled-herdr")]
    let (cut, origin) = if reconnect {
        let proxy = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", proxy.local_addr().unwrap());
        let (cut, links) = tokio::sync::watch::channel(false);
        tokio::spawn(async move {
            while let Ok((mut client, _)) = proxy.accept().await {
                let mut link = links.clone();
                if *link.borrow_and_update() {
                    continue;
                }
                tokio::spawn(async move {
                    let Ok(mut backend) = tokio::net::TcpStream::connect(("127.0.0.1", port)).await
                    else {
                        return;
                    };
                    tokio::select! {
                        _ = link.changed() => {}
                        _ = tokio::io::copy_bidirectional(&mut client, &mut backend) => {}
                    }
                });
            }
        });
        (Some(cut), origin)
    } else {
        (None, origin)
    };
    let database_url = postgres_url.map_or_else(
        || format!("sqlite://{}/ledger.db?mode=rwc", root.path().display()),
        str::to_owned,
    );
    let settings = root.path().join("server.toml");
    fs::write(&settings, format!("listen = '127.0.0.1:{port}'\nhealth_port = {health_port}\ndatabase_url = '{database_url}'\n")).unwrap();
    let settings = settings.to_str().unwrap();
    drop((api, health));
    let mut server = fixture.start(
        "server.log",
        fixture
            .command(&fixture.azami)
            .args(["server", "start", "--config", settings]),
    );
    until("Server ready", async || {
        assert!(
            server.0.try_wait().unwrap().is_none(),
            "Server exited before readiness: {}",
            fs::read_to_string(root.path().join("server.log")).unwrap()
        );
        fixture
            .cli(&["server", "show", "--config", settings], None)
            .await
            .status
            .success()
            .then_some(())
    })
    .await;
    check(
        fixture
            .cli(&["setup", "--yes", "--agent", "codex"], None)
            .await,
    );
    #[cfg(feature = "bundled-herdr")]
    let herdr = if let Some(path) = &herdr_binary {
        trust_fixture_hooks(&fixture).await;
        Some(HerdrFixture::start(&fixture, path).await)
    } else {
        None
    };
    let home = fixture.root.join("h");
    // Enroll through the registry so this delivery fixture can use loopback HTTP.
    let worker = enrolled_worker::register(&database_url, &origin, BOOTSTRAP).await;
    #[cfg(feature = "bundled-herdr")]
    let worker_inventory = azami_client::Client::new(
        &origin,
        4_000,
        azami_client::Credential::Worker(worker.credential.clone()),
    )
    .unwrap();
    let target = CredentialTarget::new(&origin, CredentialScope::Worker).unwrap();
    CredentialStore::new(Some(home.join("data/azami/credentials")), OsKeyring)
        .save_enrollment(&target, Ok(worker.credential.clone()))
        .unwrap();
    azami_config::save_worker_origin(&home.join("config/azami/worker-origin"), &origin).unwrap();
    fixture_operator::FixtureOperator::register(&database_url, &origin, OPERATOR).await;
    let _operator = fixture_operator::FixtureOperator::save(&home, &origin, OPERATOR);
    let mut worker_command = fixture.command(&fixture.azami);
    worker_command.args(["worker", "start"]);
    #[cfg(feature = "bundled-herdr")]
    if let Some(herdr) = &herdr {
        // Keep the stale Herdr hints on agent launches, not the Worker.
        let output = herdr
            .command(&fixture, &["status", "server", "--json"])
            .await;
        assert!(output.status.success(), "{output:?}");
        let status: Value = serde_json::from_slice(&output.stdout).unwrap();
        let socket = Path::new(status["socket"].as_str().expect("isolated Herdr socket"));
        assert!(
            socket
                .canonicalize()
                .unwrap()
                .starts_with(root.path().canonicalize().unwrap())
        );
        // The acceptance sandbox cannot read the checkout or ambient registry.
        let bundle = fixture.root.join("share/azami/herdr");
        fs::create_dir_all(&bundle).unwrap();
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/herdr/popup");
        for file in ["herdr-plugin.toml", "open.sh", "open-claude.sh"] {
            fs::copy(source.join(file), bundle.join(file)).unwrap();
        }
        let mut install = fixture.command(&fixture.azami);
        install.env("HERDR_SOCKET_PATH", socket);
        check(
            fixture
                .cli_from(install, &["plugin", "install", "herdr", "--json"], None)
                .await,
        );
        worker_command.env(azami_config::WORKER_PROVIDER_SOCKET_ENV, socket);
    }
    let _worker = fixture.start("worker.log", &mut worker_command);
    let relay = fixture.root.join("h/runtime/azami-hooks/owned.sock");
    until("Worker relay ready", async || {
        let server_log = fs::read_to_string(root.path().join("server.log")).ok()?;
        if !server_log
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .any(|line| {
                line["fields"]["event"] == "worker_connected"
                    && line["fields"]["node_id"] == worker.node_id
            })
        {
            return None;
        }
        timeout(Duration::from_millis(300), async {
            let mut stream = UnixStream::connect(&relay).await.ok()?;
            let hello = br#"{"kind":"probe"}"#;
            stream
                .write_u16(u16::try_from(hello.len()).unwrap())
                .await
                .ok()?;
            stream.write_all(hello).await.ok()?;
            (stream.read_u8().await.ok()? == 1).then_some(())
        })
        .await
        .ok()
        .flatten()
    })
    .await;

    let mut lead = fixture.launch().await;
    let standalone_lead = if herdr_binary.is_none() {
        let listing = fixture
            .step(&mut lead, "LEAD-PANES", &["pane", "list"], None)
            .await;
        let [target] = listing["result"]["targets"].as_array().unwrap().as_slice() else {
            panic!("expected the first standalone window: {listing}");
        };
        assert_eq!(target["is_self"], true, "{listing}");
        Some(target["target_id"].as_str().unwrap().to_owned())
    } else {
        None
    };
    let mut reviewer = if herdr_binary.is_none() {
        Some(fixture.launch().await)
    } else {
        None
    };
    #[cfg(feature = "bundled-herdr")]
    let target_listing = if let Some(herdr) = &herdr {
        let reviewer = herdr.empty_pane(&fixture).await;
        let inventory = fixture
            .step(&mut lead, "NATIVE-LEAD-TARGET", &["pane", "list"], None)
            .await;
        let lead = inventory["result"]["targets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|pane| pane["is_self"] == true)
            .and_then(|pane| pane["target_id"].as_str())
            .expect("the verified native lead window")
            .to_owned();
        Some((lead, reviewer))
    } else {
        None
    };
    #[cfg(not(feature = "bundled-herdr"))]
    let target_listing = None;
    let (lead_target, reviewer_target) = match target_listing {
        Some(targets) => targets,
        None => {
            let lead_target = standalone_lead.unwrap();
            let listing = fixture
                .step(&mut lead, "BOTH-PANES", &["pane", "list"], None)
                .await;
            let targets = listing["result"]["targets"].as_array().unwrap();
            assert_eq!(targets.len(), 2, "{listing}");
            assert!(
                targets.iter().any(|target| {
                    target["target_id"] == lead_target && target["is_self"] == true
                }),
                "{listing}"
            );
            let [reviewer] = targets
                .iter()
                .filter(|target| target["is_self"] == false)
                .collect::<Vec<_>>()
                .try_into()
                .unwrap();
            (
                lead_target,
                reviewer["target_id"].as_str().unwrap().to_owned(),
            )
        }
    };
    assert_ne!(lead_target, reviewer_target);
    if let Some(reviewer) = &mut reviewer {
        let reviewer_inventory = fixture
            .step(reviewer, "REVIEWER-TARGET", &["pane", "list"], None)
            .await;
        let [own_target] = reviewer_inventory["result"]["targets"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| row["is_self"] == true)
            .collect::<Vec<_>>()
            .try_into()
            .unwrap();
        assert_eq!(own_target["target_id"], reviewer_target);
        assert!(reviewer_inventory["result"].get("panes").is_none());
    }
    let formation = fixture.work.join("formation.toml");
    fs::write(&formation, "version=1\nid='fixture'\ncoordinator='lead'\n[[roles]]\nid='lead'\n[[roles]]\nid='reviewer'\n").unwrap();
    let create = [
        "team",
        "create",
        TEAM,
        "--formation",
        formation.to_str().unwrap(),
        "--seat",
        &format!("lead=lead@{lead_target}"),
        "--seat",
        &format!(
            "reviewer=reviewer@{}",
            if herdr_binary.is_some() {
                "fixture-reviewer"
            } else {
                &reviewer_target
            }
        ),
    ];
    let storage = Arc::new(
        Storage::open_ledger(&database_url, MigrationMode::Explicit)
            .await
            .unwrap(),
    );
    let before = fixture_ledger_write_counts(&storage).await.unwrap();
    // Exercise local CLI discovery outside the owned launch.
    let outside = fixture.cli(&["pane", "list"], None).await;
    assert!(!outside.status.success(), "{outside:?}");
    assert!(outside.stdout.is_empty(), "{outside:?}");
    assert!(
        !fixture.cli(&create, None).await.status.success(),
        "the CLI shell outside the owned launch created a Team"
    );
    assert_eq!(fixture_ledger_write_counts(&storage).await.unwrap(), before);
    let (team, reviewer_member) = if herdr_binary.is_some() {
        (
            fixture.step(&mut lead, "TEAM", &create, None).await,
            "reviewer".to_owned(),
        )
    } else {
        let team = fixture
            .step(&mut lead, "TEAM", &["team", "create", TEAM], None)
            .await;
        assert!(
            team["next_commands"][0]
                .as_str()
                .unwrap()
                .contains("member add --new-role")
        );
        let added = fixture
            .step(
                &mut lead,
                "ADD-REVIEWER",
                &[
                    "member",
                    "add",
                    "--new-role",
                    &format!("reviewer@{reviewer_target}"),
                    "--team",
                    TEAM,
                ],
                None,
            )
            .await;
        let member = added["result"]["added"][0]["member_id"].as_str().unwrap();
        (team, member.to_owned())
    };
    let team_id = RunId(team["result"]["team_id"].as_str().unwrap().to_owned());
    check_seat(&fixture, &mut lead, "lead", "lead", &lead_target).await;

    #[cfg(feature = "bundled-herdr")]
    let closure_inventory = async || {
        let lifecycle = azami_application::RunLifecycle::new(Arc::clone(&storage));
        let team = lifecycle.load_run(&team_id).await.ok()??;
        let lead = team.seat_binding(&azami_formation::MemberId("lead".into()))?;
        let source =
            azami_cli::enrolled_create_source((&lead.pane_id, &lead.session_id), &()).ok()?;
        worker_inventory
            .read_picker_view(azami_client::ReadPickerViewRequest {
                worker_create: source.into(),
                enrolled_current_panes: true,
                ..Default::default()
            })
            .await
            .ok()
    };

    let target_inventory = fixture
        .step(&mut lead, "SEATED-TARGETS", &["pane", "list"], None)
        .await;
    assert!(target_inventory["result"]["targets"].is_array());
    assert!(target_inventory["result"].get("panes").is_none());

    let inbox = fixture.root.join("first-task-inbox.json");
    let inbox_error = fixture.root.join("first-task-inbox.err");
    let report_args = ["task", "write", TASK, "--team", TEAM, "--kind", "result"];
    let result_body = "The sum is 4.";
    let report_output = fixture.root.join("first-task-report.json");
    let read_inbox = format!(
        "{} > {} 2> {}",
        fixture.tool(&["task", "list", "--team", TEAM], None),
        shell(inbox.to_str().unwrap()),
        shell(inbox_error.to_str().unwrap())
    );
    let task_command = if herdr_binary.is_some() {
        // Run both CLI commands in the reviewer pane during the first Task turn.
        format!(
            "{read_inbox} && {} > {}",
            fixture.tool(&report_args, Some(result_body)),
            shell(report_output.to_str().unwrap())
        )
    } else {
        read_inbox
    };
    fixture
        .steps
        .lock()
        .unwrap()
        .insert(TASK_PROMPT.into(), task_command);
    let task = fixture
        .step(
            &mut lead,
            "TASK",
            &[
                "task",
                "create",
                "--team",
                TEAM,
                "reviewer",
                "--summary",
                SUMMARY,
                "--acceptance",
                "Give the sum",
                "--command-id",
                COMMAND_ID,
            ],
            None,
        )
        .await;
    assert_eq!(task["result"]["task_id"], TASK);
    if herdr_binary.is_none() {
        assert_ne!(task["result"]["delivery"]["status"], "deferred", "{task}");
    }
    #[cfg(feature = "bundled-herdr")]
    if let Some(herdr) = &herdr {
        assert_eq!(
            task["result"]["delivery"]["reason_code"], "awaiting_first_turn",
            "{task}"
        );
        herdr.run_codex(&fixture, &reviewer_target, &[]).await;
    }
    let inbox: Value = match timeout(TIMEOUT, async {
        loop {
            if let Ok(bytes) = fs::read(&inbox)
                && let Ok(result) = serde_json::from_slice(&bytes)
            {
                break result;
            }
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    {
        Ok(result) => result,
        Err(_) => {
            eprintln!("Task creation response: {task}");
            match storage.read_run_events(&team_id).await {
                Ok(events) => {
                    for event in events.iter().rev().take(20).rev() {
                        eprintln!("Ledger event: {:?}", event.entry.event.transition);
                    }
                }
                Err(error) => eprintln!("Could not read the fixture Ledger: {error}"),
            }
            for path in [
                fixture.root.join("worker.log"),
                fixture.root.join("server.log"),
                inbox,
                inbox_error,
            ] {
                match fs::read_to_string(&path) {
                    Ok(log) => {
                        let mut lines: Vec<_> = log.lines().rev().take(40).collect();
                        lines.reverse();
                        eprintln!("{}:\n{}", path.display(), lines.join("\n"));
                    }
                    Err(error) => eprintln!("{}: {error}", path.display()),
                }
            }
            panic!("Timed out waiting for Task body without recipient input");
        }
    };
    assert!(
        inbox.to_string().contains(TASK) && inbox.to_string().contains(SUMMARY),
        "{inbox}"
    );
    let first_receipts = until("first Task Receipt", async || {
        let rows = receipts(&storage, &team_id).await;
        (!rows.is_empty()).then_some(rows)
    })
    .await;
    let [row] = first_receipts.as_slice() else {
        panic!("Expected exactly one Receipt: {first_receipts:?}")
    };
    let RunTransition::RecordDeliveryReceipt {
        delivery, receipt, ..
    } = &row.entry.event.transition
    else {
        unreachable!()
    };
    assert_eq!(delivery.0, format!("delivery:{COMMAND_ID}"));
    assert_eq!(receipt.stage, DeliveryReceiptStage::TurnStarted);
    assert_eq!(
        receipt.source,
        if herdr_binary.is_none() {
            DeliveryReceiptSource::OwnedProvider
        } else {
            DeliveryReceiptSource::AgentHook
        }
    );
    eprintln!("FIRST-TASK-NATIVE");

    if let Some(reviewer) = &mut reviewer {
        check_seat(
            &fixture,
            reviewer,
            "reviewer",
            &reviewer_member,
            &reviewer_target,
        )
        .await;
        fixture
            .step(reviewer, "REPORT", &report_args, Some(result_body))
            .await;
    } else {
        let report: Value = until("Herdr reviewer's Result write", async || {
            serde_json::from_slice(&fs::read(&report_output).ok()?).ok()
        })
        .await;
        assert!(report["result"].is_object(), "{report}");
        eprintln!("REPORT");
    }
    let report = fixture
        .step(
            &mut lead,
            "REPORT-READ",
            &["task", "read", TASK, "--team", TEAM],
            None,
        )
        .await;
    assert!(report.to_string().contains(result_body));
    fixture
        .step(
            &mut lead,
            "CLOSE",
            &["task", "close", TASK, "--team", TEAM],
            None,
        )
        .await;

    if let Some(reviewer) = &mut reviewer {
        let message = "Native owned Codex checked the result.";
        fixture
            .step(
                reviewer,
                "MESSAGE",
                &["message", "write", "member", "lead", "--team", TEAM],
                Some(message),
            )
            .await;
        let messages = fixture
            .step(
                &mut lead,
                "MESSAGE-READ",
                &["message", "read", "--team", TEAM],
                None,
            )
            .await;
        assert!(messages.to_string().contains(message));
    }
    assert_eq!(receipts(&storage, &team_id).await, first_receipts);
    if check_busy || herdr_binary.is_some() {
        let idle = fixture
            .step(
                &mut lead,
                "IDLE-MESSAGE",
                &["message", "write", "member", "reviewer", "--team", TEAM],
                Some(IDLE_MESSAGE),
            )
            .await;
        timeout(TIMEOUT, busy.idle_received.notified())
            .await
            .expect("an idle owned window starts a turn with the Message");
        let idle_delivery = format!(
            "delivery:{}",
            idle["result"]["message_id"].as_str().unwrap()
        );
        until("one durable idle Message receipt", async || {
            let count = azami_storage::test_fixtures::fixture_direct_message_receipt_count(
                &storage,
                &idle_delivery,
            )
            .await
            .unwrap();
            (count == 1).then_some(())
        })
        .await;
        assert_eq!(
            user_input_turns(&fixture.profile.join("sessions"), IDLE_MESSAGE).len(),
            1
        );
    }
    #[cfg(feature = "bundled-herdr")]
    if let Some(herdr) = &herdr {
        let replacement = herdr.empty_pane(&fixture).await;
        herdr
            .run_codex(
                &fixture,
                &replacement,
                &["--team", &team_id.0, "--member", "reviewer"],
            )
            .await;
        until("owned successor is ready", async || {
            let output = herdr
                .command(&fixture, &["pane", "read", &replacement])
                .await;
            String::from_utf8_lossy(&output.stdout)
                .contains(READY)
                .then_some(())
        })
        .await;
        check(
            herdr
                .command(&fixture, &["pane", "close", &reviewer_target])
                .await,
        );
        until("Worker observed the closed original pane", async || {
            let view = closure_inventory().await?;
            (!view
                .panes
                .iter()
                .any(|pane| pane.pane.pane_id == reviewer_target)
                && view
                    .panes
                    .iter()
                    .any(|pane| pane.pane.pane_id == replacement && pane.pane.session.is_set()))
            .then_some(())
        })
        .await;

        let current = fixture
            .step(&mut lead, "CURRENT-TARGETS", &["pane", "list"], None)
            .await;
        let targets = current["result"]["targets"].as_array().unwrap();
        assert!(
            targets
                .iter()
                .all(|pane| pane["target_id"] != reviewer_target),
            "{current}"
        );

        fixture
            .step(
                &mut lead,
                "REBIND",
                &["member", "move", "reviewer", &replacement, "--team", TEAM],
                None,
            )
            .await;
        let sent = fixture
            .step(
                &mut lead,
                "REBOUND-MESSAGE",
                &["message", "write", "member", "reviewer", "--team", TEAM],
                Some(REBOUND_MESSAGE),
            )
            .await;
        timeout(TIMEOUT, busy.idle_received.notified())
            .await
            .expect("the rebound owned Herdr conversation receives the Message");
        let delivery = format!(
            "delivery:{}",
            sent["result"]["message_id"].as_str().unwrap()
        );
        until("one durable Receipt after rebind", async || {
            let count = azami_storage::test_fixtures::fixture_direct_message_receipt_count(
                &storage, &delivery,
            )
            .await
            .unwrap();
            (count == 1).then_some(())
        })
        .await;
        assert_eq!(
            user_input_turns(&fixture.profile.join("sessions"), REBOUND_MESSAGE).len(),
            1
        );

        let current_placement = async || {
            storage.direct_seats_for_team(&team_id).await.unwrap()["reviewer"]
                .3
                .clone()
        };
        let before_restart = current_placement().await;
        herdr.enter(&fixture, &replacement, BUSY_PROMPT).await;
        timeout(TIMEOUT, busy.entered.notified()).await.unwrap();
        let state = home.join("Library/Application Support/azami/org.azami.worker");
        let worker_pid = _worker.0.id();
        let next = fixture.root.join("bin/next-azami");
        let alternate = std::env::var_os("AZAMI_TEST_REPLACEMENT_BINARY");
        let new_worker = alternate
            .as_ref()
            .map_or_else(|| fixture.azami.clone(), PathBuf::from);
        fs::copy(new_worker, &next).unwrap();
        fs::rename(&next, &fixture.azami).unwrap();
        restart_request::stop(
            &state,
            nix::unistd::Uid::effective().as_raw(),
            Some(worker_pid),
            async move || {
                drop(_worker);
                Ok(())
            },
        )
        .await
        .unwrap();
        let handoff: Value = serde_json::from_slice(
            &fs::read(state.join("recovery/owned-restart-launches")).unwrap(),
        )
        .unwrap();
        assert_eq!(
            handoff.as_array().unwrap().len(),
            2,
            "both live owners should be eligible"
        );
        let _replacement_worker = fixture.start("replacement-worker.log", &mut worker_command);
        until(
            "replacement Worker observes both surviving owned Codex launchers",
            async || {
                let view = closure_inventory().await?;
                [lead_target.as_str(), replacement.as_str()]
                    .into_iter()
                    .all(|target| {
                        view.panes
                            .iter()
                            .any(|pane| pane.pane.pane_id == target && pane.pane.session.is_set())
                    })
                    .then_some(())
            },
        )
        .await;
        if alternate.is_some() {
            let identity = |log: &str| {
                fs::read_to_string(fixture.root.join(log))
                    .unwrap()
                    .lines()
                    .filter_map(|line| serde_json::from_str::<Value>(line).ok())
                    .find(|value| value["event"] == "build_identity")
                    .map(|value| [value["commit"].clone(), value["source_state"].clone()])
                    .expect("Worker build identity")
            };
            assert_ne!(identity("worker.log"), identity("replacement-worker.log"));
        }
        let busy_message = fixture
            .step(
                &mut lead,
                "RESTART-BUSY-MESSAGE",
                &["message", "write", "member", "reviewer", "--team", TEAM],
                Some(BUSY_MESSAGE),
            )
            .await;
        let busy_id = busy_message["result"]["message_id"].as_str().unwrap();
        wait_for_owned_submission(&fixture, "replacement-worker.log", busy_id).await;
        busy.resume();
        timeout(TIMEOUT, busy.received.notified()).await.unwrap();
        let busy_delivery = format!("delivery:{busy_id}");
        until(
            "original turn's Receipt after Worker replacement",
            async || {
                (azami_storage::test_fixtures::fixture_direct_message_receipt_count(
                    &storage,
                    &busy_delivery,
                )
                .await
                .unwrap()
                    == 1)
                    .then_some(())
            },
        )
        .await;
        let sessions = fixture.profile.join("sessions");
        let original = user_input_turns(&sessions, BUSY_PROMPT);
        assert_eq!(original.len(), 1);
        assert!(original[0].1.is_some());
        assert_eq!(user_input_turns(&sessions, BUSY_MESSAGE), original);
        assert_eq!(current_placement().await, before_restart);

        herdr.enter(&fixture, &replacement, "/exit").await;
        until("old owner leaves the same pane", async || {
            let output = herdr
                .command(&fixture, &["pane", "process-info", "--pane", &replacement])
                .await;
            let result: Value = serde_json::from_slice(&output.stdout).ok()?;
            let processes = result["result"]["process_info"]["foreground_processes"].as_array()?;
            (!processes.iter().any(|process| {
                process["argv"]
                    .as_array()
                    .is_some_and(|args| args.iter().any(|arg| arg == "codex"))
            }))
            .then_some(())
        })
        .await;
        let pending = fixture
            .step(
                &mut lead,
                "TASK-WHILE-CLOSED",
                &[
                    "task",
                    "create",
                    "--team",
                    TEAM,
                    "reviewer",
                    "--summary",
                    "Task created before the window reopens",
                    "--acceptance",
                    "Deliver on the next verified launch",
                    "--command-id",
                    "closed-window-fixture-task",
                ],
                None,
            )
            .await;
        assert_eq!(pending["result"]["task_id"], CLOSED_TASK);
        eprintln!(
            "TASK-WHILE-CLOSED status {}",
            pending["result"]["delivery"]["status"]
        );
        herdr
            .run_codex(
                &fixture,
                &replacement,
                &["--team", &team_id.0, "--member", "reviewer"],
            )
            .await;
        until(
            "automatic seat rebind after reopening in the original pane",
            async || (current_placement().await != before_restart).then_some(()),
        )
        .await;
        fixture.steps.lock().unwrap().insert(
            REOPEN_MESSAGE.into(),
            fixture.tool(
                &["message", "write", "member", "lead", "--team", TEAM],
                Some(REOPEN_REPLY),
            ),
        );
        let reopened = fixture
            .step(
                &mut lead,
                "REOPEN-MESSAGE",
                &["message", "write", "member", "reviewer", "--team", TEAM],
                Some(REOPEN_MESSAGE),
            )
            .await;
        let reopened_delivery = format!(
            "delivery:{}",
            reopened["result"]["message_id"].as_str().unwrap()
        );
        until(
            "one receipt for the reopened conversation and its Member reply",
            async || {
                let receipts = azami_storage::test_fixtures::fixture_direct_message_receipt_count(
                    &storage,
                    &reopened_delivery,
                )
                .await
                .unwrap();
                let replies = azami_storage::test_fixtures::fixture_message_body_count(
                    &storage,
                    REOPEN_REPLY,
                )
                .await
                .unwrap();
                (receipts == 1 && replies == 1).then_some(())
            },
        )
        .await;
        let reopened_thread = user_input_turns(&sessions, REOPEN_MESSAGE);
        assert_eq!(reopened_thread.len(), 1);

        let next = fixture
            .step(
                &mut lead,
                "REOPEN-TASK",
                &[
                    "task",
                    "create",
                    "--team",
                    TEAM,
                    "reviewer",
                    "--summary",
                    "Read the next Task after reopening",
                    "--acceptance",
                    "Find the Task in the reopened conversation",
                    "--command-id",
                    "reopened-owned-fixture-task",
                ],
                None,
            )
            .await;
        assert_eq!(next["result"]["task_id"], REOPEN_TASK);
        let next_inbox = until("MCP Task list in the reopened conversation", async || {
            busy.reopened_task_list.lock().unwrap().clone()
        })
        .await;
        let tasks = next_inbox
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|part| serde_json::from_str::<Value>(part["text"].as_str()?).ok())
            .find_map(|reply| reply["tasks"].as_array().cloned())
            .expect("MCP returns a Task list");
        assert_eq!(
            tasks
                .iter()
                .filter(|task| task["task_id"] == CLOSED_TASK)
                .count(),
            1
        );
        let task = tasks
            .iter()
            .find(|task| task["task_id"] == REOPEN_TASK)
            .unwrap();
        assert_eq!(task["task_id"], REOPEN_TASK);
        assert_eq!(task["summary"], "Read the next Task after reopening");
        let next_receipts = until("start Receipt for the reopened Task", async || {
            let matching = receipts(&storage, &team_id)
                .await
                .into_iter()
                .filter(|row| {
                    matches!(
                        &row.entry.event.transition,
                        RunTransition::RecordDeliveryReceipt { delivery, .. }
                            if delivery.0 == "delivery:reopened-owned-fixture-task"
                    )
                })
                .collect::<Vec<_>>();
            (!matching.is_empty()).then_some(matching)
        })
        .await;
        let [receipt] = next_receipts.as_slice() else {
            panic!("expected one Receipt for the reopened Task: {next_receipts:?}");
        };
        assert!(matches!(
            &receipt.entry.event.transition,
            RunTransition::RecordDeliveryReceipt { receipt, .. }
                if receipt.stage == DeliveryReceiptStage::TurnStarted
                    && receipt.source == DeliveryReceiptSource::OwnedProvider
        ));
        let next_turns = user_input_turns(&sessions, REOPEN_TASK);
        assert_eq!(next_turns.len(), 1);
        assert_eq!(next_turns[0].0, reopened_thread[0].0);
        assert!(next_turns[0].1.is_some());
        eprintln!("REOPEN-TASK: one input, one owned start Receipt, one Task in MCP");
        let original_delivery = "delivery:closed-window-fixture-task";
        let all = until(
            "start Receipt for the Task created while closed",
            async || {
                let rows = storage.read_run_events(&team_id).await.unwrap();
                let successor = rows
                    .iter()
                    .find_map(|row| match &row.entry.event.transition {
                        RunTransition::RegisterReboundDelivery {
                            delivery,
                            predecessor,
                            ..
                        } if predecessor.0 == original_delivery => Some(delivery),
                        _ => None,
                    })?;
                rows.iter().any(|row| matches!(
                &row.entry.event.transition,
                RunTransition::RecordDeliveryReceipt { delivery, receipt, .. }
                    if delivery == successor && receipt.stage == DeliveryReceiptStage::TurnStarted
            )).then_some(rows)
            },
        )
        .await;
        let successors: Vec<_> = all
            .iter()
            .filter_map(|row| match &row.entry.event.transition {
                RunTransition::RegisterReboundDelivery {
                    delivery,
                    predecessor,
                    ..
                } if predecessor.0 == original_delivery => Some(delivery),
                _ => None,
            })
            .collect();
        let [successor] = successors.as_slice() else {
            panic!("expected one successor for the waiting Task: {successors:?}");
        };
        let admissions = |id: &str| {
            all.iter()
                .filter(|row| {
                    matches!(
                        &row.entry.event.transition,
                        RunTransition::AdmitDeliveryInput { delivery, .. } if delivery.0 == id
                    )
                })
                .count()
        };
        let original_admits = admissions(original_delivery);
        let successor_admits = admissions(&successor.0);
        assert_eq!(original_admits, 0, "the old Delivery must stay unadmitted");
        assert_eq!(successor_admits, 1, "the successor must be admitted once");
        let starts = all
            .iter()
            .filter(|row| {
                matches!(
                    &row.entry.event.transition,
                    RunTransition::RecordDeliveryReceipt { delivery, receipt, .. }
                        if (delivery.0 == original_delivery || delivery == *successor)
                            && receipt.stage == DeliveryReceiptStage::TurnStarted
                )
            })
            .count();
        let inputs = until("Task input in the replacement conversation", async || {
            let turns = user_input_turns(&sessions, CLOSED_TASK);
            (!turns.is_empty()).then_some(turns)
        })
        .await;
        assert_eq!(inputs[0].0, reopened_thread[0].0);
        let inputs = inputs.len();
        eprintln!(
            "TASK-WHILE-CLOSED: one successor, original admissions {original_admits}, successor admissions {successor_admits}, inputs {inputs}, start Receipts {starts}"
        );
        assert_eq!(
            (inputs, starts),
            (1, 1),
            "a waiting Task follows the verified seat"
        );
        if let Some(cut) = cut {
            use azami_formation::{
                DeliveryDeferralReason, DeliveryId, MemberId, RoleId, Task, TaskId,
                message::MessageRoute,
            };
            use azami_storage::messages::MessageScope;
            use secrecy::ExposeSecret as _;
            use sha2::{Digest as _, Sha256};

            let log_path = root.path().join("replacement-worker.log");
            let pid = _replacement_worker.0.id();
            let placement = current_placement().await;
            let lifecycle = azami_application::RunLifecycle::new(Arc::clone(&storage));
            let run = lifecycle.load_run(&team_id).await.unwrap().unwrap();
            let sender = MemberId("lead".into());
            let recipient = MemberId("reviewer".into());
            let binding = run.seat_binding(&sender).unwrap();
            let principal = azami_application::RunPrincipal::Member {
                run: team_id.clone(),
                member: sender.clone(),
                role: RoleId("lead".into()),
                binding: binding.clone(),
                placement_event: None,
            };
            let credential = Sha256::digest(worker.credential.expose_secret().as_bytes()).into();
            let scope = MessageScope {
                team: &team_id,
                member: &sender,
                binding,
                credential: (&origin, &credential),
                confirm_live: &|_| Ok(()),
                commit_gate: None,
            };

            for (phase, restart) in [("link-cut", false), ("server-restart", true)] {
                let occurrences = |event| {
                    fs::read_to_string(&log_path)
                        .unwrap()
                        .matches(event)
                        .count()
                };
                let prior_lost = occurrences("worker_connection_lost");
                let prior_resumed = occurrences("worker_reconnected");
                let server_pid = server.0.id();
                cut.send_replace(true);
                until("Worker disconnected", async || {
                    (occurrences("worker_connection_lost") > prior_lost).then_some(())
                })
                .await;
                if restart {
                    drop(server);
                    server = fixture.start(
                        "restarted-server.log",
                        fixture
                            .command(&fixture.azami)
                            .args(["server", "start", "--config", settings]),
                    );
                    until("replacement Server ready", async || {
                        fixture
                            .cli(&["server", "show", "--config", settings], None)
                            .await
                            .status
                            .success()
                            .then_some(())
                    })
                    .await;
                }

                let summary = format!("Task queued during {phase}");
                let body = format!("Message queued during {phase}");
                let task = TaskId(format!("task:owned-{phase}"));
                let command = format!("owned-{phase}");
                let occurred_at = i64::try_from(
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap()
                        .as_millis(),
                )
                .unwrap();
                lifecycle
                    .create_task_with_fenced_delivery(
                        &azami_application::RunCommand {
                            run: &team_id,
                            command_id: &command,
                            occurred_at,
                        },
                        &principal,
                        Task {
                            id: task.clone(),
                            member: recipient.clone(),
                            summary,
                            touching: vec![],
                            acceptance: vec!["Receive exactly once".into()],
                        },
                        |_, _| Err(DeliveryDeferralReason::WorkerUnavailable),
                    )
                    .await
                    .unwrap();
                let prepared = storage
                    .prepare_message(
                        scope,
                        MessageRoute::OwnMember(recipient.clone()),
                        Sha256::digest(body.as_bytes()).into(),
                    )
                    .await
                    .unwrap();
                let message = storage
                    .submit_direct_message(
                        scope,
                        &prepared.command_id,
                        body.as_bytes(),
                        || Ok(()),
                        &|_| false,
                    )
                    .await
                    .unwrap();
                let message_delivery = format!("delivery:{}", message.receipt.id);
                assert!(user_input_turns(&sessions, &task.0).is_empty());
                assert!(user_input_turns(&sessions, &body).is_empty());

                cut.send_replace(false);
                until("same Worker reconnected", async || {
                    (occurrences("worker_reconnected") > prior_resumed).then_some(())
                })
                .await;
                assert_eq!(_replacement_worker.0.id(), pid);
                assert_eq!(server.0.id() == server_pid, !restart);
                until("original owned windows Ready", async || {
                    let view = closure_inventory().await?;
                    [lead_target.as_str(), replacement.as_str()]
                        .into_iter()
                        .all(|target| {
                            view.panes.iter().any(|pane| {
                                pane.pane.pane_id == target && pane.pane.session.is_set()
                            })
                        })
                        .then_some(())
                })
                .await;
                assert_eq!(current_placement().await, placement);
                eprintln!("RECONNECT {phase}: both windows are Ready");
                let mut previous = None;
                until("queued Message and Task receipts", async || {
                    let events = storage.read_run_events(&team_id).await.unwrap();
                    let mut task_deliveries = vec![DeliveryId(format!("delivery:{command}"))];
                    let mut starts = 0;
                    for row in &events {
                        match &row.entry.event.transition {
                            RunTransition::RegisterDeliverySuccessor { delivery, predecessor }
                            | RunTransition::RegisterReboundDelivery { delivery, predecessor, .. }
                                if task_deliveries.contains(predecessor) =>
                            {
                                task_deliveries.push(delivery.clone());
                            }
                            RunTransition::RecordDeliveryReceipt { delivery, receipt, .. }
                                if task_deliveries.contains(delivery)
                                    && receipt.stage == DeliveryReceiptStage::TurnStarted =>
                            {
                                starts += 1;
                            }
                            _ => {}
                        }
                    }
                    let messages = azami_storage::test_fixtures::fixture_direct_message_receipt_count(
                        &storage, &message_delivery).await.unwrap();
                    let counts = (starts, messages, user_input_turns(&sessions, &task.0).len(),
                        user_input_turns(&sessions, &body).len());
                    if previous != Some(counts) {
                        eprintln!("RECONNECT {phase}: Task/Message receipts and inputs {counts:?}; Task deliveries {task_deliveries:?}");
                        previous = Some(counts);
                    }
                    (counts == (1, 1, 1, 1)).then_some(())
                }).await;
                for needle in [&task.0, &body] {
                    let turns = user_input_turns(&sessions, needle);
                    assert_eq!(turns.len(), 1, "{phase}: {needle}");
                    assert_eq!(turns[0].0, reopened_thread[0].0, "{phase}: {needle}");
                }
                eprintln!(
                    "RECONNECT {phase}: same Worker, original windows Ready, Task and Message each delivered once"
                );
            }
        }
        if !reconnect {
            verify_herdr_coordinator(
                &fixture,
                herdr,
                &replacement,
                &mut lead,
                &storage,
                &team_id,
                &reopened_thread[0].0,
            )
            .await;
        }
    }
    if check_busy {
        let reviewer = reviewer.as_mut().expect("ordinary terminal");
        reviewer
            .terminal
            .send(format!("{BUSY_PROMPT}\r").as_bytes());
        timeout(TIMEOUT, busy.entered.notified())
            .await
            .expect("the model response is pending");
        let sent = fixture
            .step(
                &mut lead,
                "BUSY-MESSAGE",
                &["message", "write", "member", "reviewer", "--team", TEAM],
                Some(BUSY_MESSAGE),
            )
            .await;
        let message_id = sent["result"]["message_id"].as_str().expect("Message ID");
        wait_for_owned_submission(&fixture, "worker.log", message_id).await;
        busy.resume();
        timeout(TIMEOUT, busy.received.notified())
            .await
            .expect("the real Codex receives the Message body");
        let delivery_id = format!("delivery:{message_id}");
        until("one durable Message receipt", async || {
            let count = azami_storage::test_fixtures::fixture_direct_message_receipt_count(
                &storage,
                &delivery_id,
            )
            .await
            .unwrap();
            (count == 1).then_some(())
        })
        .await;
        let sessions = fixture.profile.join("sessions");
        let original = user_input_turns(&sessions, BUSY_PROMPT);
        assert_eq!(original.len(), 1);
        assert!(original[0].1.is_some(), "the original turn must have an ID");
        assert_eq!(user_input_turns(&sessions, BUSY_MESSAGE), original);
    }

    assert_eq!(
        user_input_turns(&fixture.profile.join("sessions"), TASK).len(),
        1
    );
}

fn user_input_turns(directory: &Path, needle: &str) -> Vec<(PathBuf, Option<String>)> {
    let mut turns = Vec::new();
    for entry in fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            turns.extend(user_input_turns(&path, needle));
            continue;
        }
        let mut turn = None;
        for line in fs::read_to_string(&path).unwrap().lines() {
            let entry: Value = serde_json::from_str(line).unwrap();
            let payload = &entry["payload"];
            if entry["type"] == "event_msg" && payload["type"] == "task_started" {
                turn = payload["turn_id"].as_str().map(str::to_owned);
            }
            if entry["type"] == "response_item"
                && payload["role"] == "user"
                && payload["content"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|part| {
                        part["text"]
                            .as_str()
                            .is_some_and(|text| text.contains(needle))
                    })
            {
                turns.push((path.clone(), turn.clone()));
            }
        }
    }
    turns
}

#[cfg(feature = "bundled-herdr")]
async fn verify_herdr_coordinator(
    fixture: &Fixture,
    herdr: &HerdrFixture,
    pane: &str,
    recipient: &mut Launch,
    storage: &Arc<Storage>,
    seated_team: &RunId,
    owned_history: &Path,
) {
    use azami_application::{InitialSeating, RunLifecycle, SeatingCommand};
    use azami_formation::{MemberId, RoleId, RunStart, SeatingActor, SeatingChange, TeamName};
    let lifecycle = RunLifecycle::new(Arc::clone(storage));
    let seated = lifecycle.load_run(seated_team).await.unwrap().unwrap();
    let owned = seated.seat_binding(&MemberId("reviewer".into())).unwrap();
    assert_eq!(owned.pane_id, pane);
    assert!(owned.session_id.starts_with("owned:codex:"));
    let team = RunId("run:herdr-coordinator-fixture".into());
    let role = |id: &str| RoleId(id.into());
    let member = |id: &str| MemberId(id.into());
    lifecycle
        .start_named_with_seating(
            &SeatingCommand {
                run: &team,
                command_id: "herdr-coordinator-fixture",
                occurred_at: 1,
                actor: &SeatingActor::Operator {
                    operator_id: OPERATOR.into(),
                },
            },
            InitialSeating {
                start: RunStart {
                    enrolled_create: None,
                    ..seated.start_facts().clone()
                },
                operator_id: OPERATOR.into(),
                communication_tag: None,
                source_run: None,
                seats: vec![
                    SeatingChange::Add {
                        role: role("lead"),
                        member: member("lead"),
                        binding: owned.clone(),
                    },
                    SeatingChange::Add {
                        role: role("reviewer"),
                        member: member("reviewer"),
                        binding: seated.seat_binding(&member("lead")).unwrap().clone(),
                    },
                ],
            },
            TeamName::parse("herdr-coordinator-fixture").unwrap(),
            None,
            |_| true,
        )
        .await
        .unwrap();
    let team_id = team.0.as_str();
    let create = |command| {
        [
            "task",
            "create",
            "reviewer",
            "--team",
            team_id,
            "--summary",
            "Verify the coordinator",
            "--acceptance",
            "Record one outcome",
            "--command-id",
            command,
        ]
    };
    let closed_task = "task:herdr-coordinator-close";
    let canceled_task = "task:herdr-coordinator-cancel";
    herdr
        .step(
            fixture,
            pane,
            "HERDR-COORDINATOR-CREATE",
            &create("herdr-coordinator-close"),
            None,
        )
        .await;
    fixture
        .step(
            recipient,
            "HERDR-COORDINATOR-RESULT",
            &[
                "task",
                "write",
                closed_task,
                "--team",
                team_id,
                "--kind",
                "result",
            ],
            Some("Coordinator fixture result"),
        )
        .await;
    herdr
        .step(
            fixture,
            pane,
            "HERDR-COORDINATOR-CLOSE",
            &["task", "close", closed_task, "--team", team_id],
            None,
        )
        .await;
    herdr
        .step(
            fixture,
            pane,
            "HERDR-COORDINATOR-CREATE-CANCEL",
            &create("herdr-coordinator-cancel"),
            None,
        )
        .await;
    herdr
        .step(
            fixture,
            pane,
            "HERDR-COORDINATOR-CANCEL",
            &[
                "task",
                "cancel",
                canceled_task,
                "--team",
                team_id,
                "--reason",
                "Fixture cancellation",
            ],
            None,
        )
        .await;
    herdr
        .step(
            fixture,
            pane,
            "HERDR-COORDINATOR-RENAME",
            &["team", "rename", team_id, "--name", "renamed-herdr-fixture"],
            None,
        )
        .await;
    let lead_body = "Message addressed to the owned coordinator seat";
    let other_member = fixture
        .step(
            recipient,
            "HERDR-SENT-OTHER-MEMBER",
            &["message", "write", "coordinator", "--team", team_id],
            Some(lead_body),
        )
        .await;
    let member_body = "Message addressed to the owned reviewer seat";
    let own_team = fixture
        .step(
            recipient,
            "HERDR-SENT-TO-REVIEWER",
            &[
                "message",
                "write",
                "member",
                "reviewer",
                "--team",
                &seated_team.0,
            ],
            Some(member_body),
        )
        .await;
    for (sent, body) in [(&other_member, lead_body), (&own_team, member_body)] {
        let id = sent["result"]["message_id"].as_str().unwrap();
        let delivery = format!("delivery:{id}");
        let sessions = fixture.profile.join("sessions");
        let inputs = until(body, async || {
            let count = azami_storage::test_fixtures::fixture_direct_message_receipt_count(
                storage, &delivery,
            )
            .await
            .unwrap();
            let inputs = user_input_turns(&sessions, body);
            (count == 1 && !inputs.is_empty()).then_some(inputs)
        })
        .await;
        assert_eq!(inputs.len(), 1, "{body}");
        assert_eq!(inputs[0].0, owned_history, "{body}");
    }
    let other_team = herdr
        .step(
            fixture,
            pane,
            "HERDR-SENT-OTHER-TEAM",
            &["message", "write", "coordinator", "--team", &seated_team.0],
            Some("Message sent from a different Team"),
        )
        .await;
    let own = herdr
        .step(
            fixture,
            pane,
            "HERDR-SENT-OWN",
            &["message", "write", "member", "reviewer", "--team", team_id],
            Some("Message sent by this coordinator"),
        )
        .await;
    let listed = herdr
        .step(
            fixture,
            pane,
            "HERDR-COORDINATOR-SENT",
            &["message", "list", "--team", team_id],
            None,
        )
        .await;
    let [sent] = listed["messages"].as_array().unwrap().as_slice() else {
        panic!("expected only the coordinator's Message in this Team: {listed}");
    };
    assert_eq!(sent["message_id"], own["result"]["message_id"]);
    assert_eq!(sent["preview"], "Message sent by this coordinator");
    for excluded in [other_member, other_team] {
        assert!(excluded["result"]["message_id"].is_string());
        assert_ne!(sent["message_id"], excluded["result"]["message_id"]);
    }
    herdr
        .step(
            fixture,
            pane,
            "HERDR-COORDINATOR-END",
            &["team", "close", team_id],
            None,
        )
        .await;
    let final_run = lifecycle.load_run(&team).await.unwrap().unwrap();
    assert!(final_run.is_ended());
    assert_eq!(final_run.name().unwrap().as_str(), "renamed-herdr-fixture");
    assert!(
        final_run
            .task(&azami_formation::TaskId(closed_task.into()))
            .unwrap()
            .is_closed()
    );
    assert_eq!(
        final_run
            .task(&azami_formation::TaskId(canceled_task.into()))
            .unwrap()
            .cancellation_reason(),
        Some("Fixture cancellation")
    );
}

async fn check_seat(
    fixture: &Fixture,
    launch: &mut Launch,
    role: &str,
    member_id: &str,
    target: &str,
) {
    let seat = fixture
        .step(
            launch,
            &format!("{}-SEAT", role.to_uppercase()),
            &["member", "show", "--team", TEAM],
            None,
        )
        .await;
    let [context] = seat["result"]["contexts"].as_array().unwrap().as_slice() else {
        panic!("Expected one current seat: {seat}")
    };
    assert_eq!(context["actor"]["member_id"], member_id);
    let member = context["result"]["member_overview"]["members"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["member_id"] == member_id)
        .unwrap();
    assert_eq!(member["role_id"], role);
    assert_eq!(member["seat"]["pane_id"], target);
    assert_eq!(
        member["observation"]["availability"], "available",
        "{member}"
    );
}
