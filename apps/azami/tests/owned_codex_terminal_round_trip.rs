//! Opt-in macOS acceptance using the real Codex CLI and a local Responses endpoint.
#![cfg(target_os = "macos")]

#[allow(dead_code)]
#[path = "support/pairing_terminal.rs"]
mod pairing_terminal;

use std::{
    collections::HashMap,
    ffi::OsString,
    fs::{self, File},
    io,
    os::unix::{fs::symlink, process::CommandExt as _},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

use axum::{Json, Router, body::Body, extract::State, http::Response, routing::get};
use azami_cli::quote_shell_word as shell;
use azami_formation::{DeliveryReceiptSource, DeliveryReceiptStage, RunId, RunTransition};
use azami_storage::{MigrationMode, Storage, test_fixtures::fixture_ledger_write_counts};
use pairing_terminal::Terminal;
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _},
    net::{TcpListener, TcpStream, UnixStream},
    process::Command as AsyncCommand,
    time::{sleep, timeout},
};

const TEAM: &str = "fixture";
const COMMAND_ID: &str = "native-owned-fixture-task";
const TASK: &str = "task:native-owned-fixture-task";
const SUMMARY: &str = "Fresh terminal fixture: return the sum of 2 and 2";
const TASK_PROMPT: &str = "Read your assigned Task task:native-owned-fixture-task ";
const READY: &str = "Codex conversation ready.";
const IDLE: &str = "Ctrl+D";
const TIMEOUT: Duration = Duration::from_secs(20);

type Steps = Arc<Mutex<HashMap<String, String>>>;

async fn response(State(steps): State<Steps>, Json(body): Json<Value>) -> Response<Body> {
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
            commands.remove(if text.contains(TASK_PROMPT) {
                TASK_PROMPT
            } else {
                text
            })
        });
    drop(commands);

    let id = uuid::Uuid::new_v4().simple().to_string();
    let mut response = json!({"id": id, "object": "response", "model": "gpt-6-sol", "output": []});
    let item = match command {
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
        until(expected, async || {
            output.extend(self.terminal.read_output());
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
    environment: [(&'static str, OsString); 15],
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
        fs::hard_link(source, &azami).unwrap();
        fs::hard_link(std::env::current_exe().unwrap(), bin.join("terminal-entry")).unwrap();
        symlink(codex, bin.join("codex")).unwrap();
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
        let work_key = json!(work.to_str().unwrap());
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
        let environment = [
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
        let mut child = AsyncCommand::from(self.command(&self.azami))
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

    fn start(&self, name: &str, args: &[&str]) -> Process {
        let log = File::create(self.root.join(name)).unwrap();
        Process(
            self.command(&self.azami)
                .args(args)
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
        launch.terminal.read_output();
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

#[test]
fn fixture_terminal_entry() {
    if let Some(binary) = std::env::var_os("AZAMI_TEST_PTY_BINARY") {
        rustix::process::setsid().unwrap();
        rustix::process::ioctl_tiocsctty(io::stdin()).unwrap();
        let error = Command::new(binary)
            .env_remove("AZAMI_TEST_PTY_BINARY")
            .args(["--lang", "en", "agent", "run", "codex"])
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

async fn pair(port: u16, token: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let request = format!(
        "POST /worker/pairing HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {token}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut response = String::new();
    timeout(TIMEOUT, stream.read_to_string(&mut response))
        .await
        .unwrap()
        .unwrap();
    assert!(response.starts_with("HTTP/1.1 201 "));
    response
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find_map(|(key, value)| {
            key.eq_ignore_ascii_case("azami-enrollment-credential")
                .then(|| value.trim().to_owned())
        })
        .expect("Worker pairing credential")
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
    let codex =
        fs::canonicalize(std::env::var_os("AZAMI_TEST_CODEX").expect("native Codex binary"))
            .unwrap();
    let root = tempfile::Builder::new()
        .prefix("az-ow-")
        .tempdir_in("/tmp")
        .unwrap();
    let model = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let fixture = Fixture::new(root.path(), &codex, model.local_addr().unwrap().port());
    let app = Router::new()
        .route("/v1/responses", axum::routing::post(response))
        .route(
            "/v1/models",
            get(async || Json(json!({"data":[],"models":[]}))),
        )
        .with_state(fixture.steps.clone());
    let _model = tokio::spawn(async move { axum::serve(model, app).await.unwrap() });

    let api = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let health = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = api.local_addr().unwrap().port();
    let health_port = health.local_addr().unwrap().port();
    let origin = format!("http://127.0.0.1:{port}");
    let database_url = format!("sqlite://{}/ledger.db?mode=rwc", root.path().display());
    let mut secret = [0_u8; 32];
    getrandom::fill(&mut secret).unwrap();
    let token = hex::encode(secret);
    let digest = hex::encode(Sha256::digest(token.as_bytes()));
    let settings = root.path().join("server.toml");
    fs::write(&settings, format!("listen = '127.0.0.1:{port}'\nhealth_port = {health_port}\ndatabase_url = '{database_url}'\nclient_token_sha256 = '{digest}'\n")).unwrap();
    let settings = settings.to_str().unwrap();
    drop((api, health));
    let _server = fixture.start("server.log", &["server", "start", "--config", settings]);
    until("Server ready", async || {
        fixture
            .cli(&["server", "check-ready", "--config", settings], None)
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
    let pairing = pair(port, &token).await;
    drop(token);
    check(
        fixture
            .cli(&["worker", "join", &origin], Some(&format!("{pairing}\n")))
            .await,
    );
    let _worker = fixture.start("worker.log", &["worker", "start"]);
    let relay = fixture.root.join("h/runtime/azami-hooks/owned.sock");
    until("Worker relay ready", async || {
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
    let mut reviewer = fixture.launch().await;
    let first = fixture
        .step(&mut lead, "LEAD-TARGET", &["target", "list"], None)
        .await;
    let targets = first["result"]["targets"].as_array().unwrap();
    let [lead_target] = targets
        .iter()
        .filter(|row| row["is_self"] == true)
        .map(|row| row["target_id"].as_str().unwrap())
        .collect::<Vec<_>>()
        .try_into()
        .unwrap();
    let [reviewer_target] = targets
        .iter()
        .filter(|row| row["is_self"] == false)
        .map(|row| row["target_id"].as_str().unwrap())
        .collect::<Vec<_>>()
        .try_into()
        .unwrap();
    assert_ne!(lead_target, reviewer_target);
    let reviewer_inventory = fixture
        .step(&mut reviewer, "REVIEWER-TARGET", &["target", "list"], None)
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
        &format!("reviewer=reviewer@{reviewer_target}"),
    ];
    let storage = Storage::open_ledger(&database_url, MigrationMode::Explicit)
        .await
        .unwrap();
    let before = fixture_ledger_write_counts(&storage).await.unwrap();
    // Exercise local CLI discovery outside the owned launch.
    assert!(
        !fixture.cli(&create, None).await.status.success(),
        "the CLI shell outside the owned launch created a Team"
    );
    assert_eq!(fixture_ledger_write_counts(&storage).await.unwrap(), before);
    let team = fixture.step(&mut lead, "TEAM", &create, None).await;
    let team_id = RunId(team["result"]["team_id"].as_str().unwrap().to_owned());
    check_seat(&fixture, &mut lead, "lead", lead_target).await;
    let pane_inventory = fixture
        .step(&mut lead, "LEGACY-PANES", &["pane", "list"], None)
        .await;
    let [context] = pane_inventory["result"]["contexts"]
        .as_array()
        .unwrap()
        .as_slice()
    else {
        panic!("Expected one current pane inventory: {pane_inventory}");
    };
    assert!(context["result"]["panes"].is_array());
    assert!(context["result"].get("targets").is_none());

    let inbox = fixture.root.join("first-task-inbox.json");
    fixture.steps.lock().unwrap().insert(
        TASK_PROMPT.into(),
        format!(
            "{} > {}",
            fixture.tool(&["task", "list", "--team", TEAM], None),
            shell(inbox.to_str().unwrap())
        ),
    );
    let task = fixture
        .step(
            &mut lead,
            "TASK",
            &[
                "task",
                "create",
                "--team",
                TEAM,
                "--member",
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
    assert_ne!(task["result"]["delivery"]["status"], "deferred", "{task}");
    let inbox: Value = until("Task body without recipient input", async || {
        serde_json::from_slice(&fs::read(&inbox).ok()?).ok()
    })
    .await;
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
    assert_eq!(receipt.source, DeliveryReceiptSource::OwnedProvider);
    eprintln!("FIRST-TASK-NATIVE");

    check_seat(&fixture, &mut reviewer, "reviewer", reviewer_target).await;
    fixture
        .step(
            &mut reviewer,
            "REPORT",
            &[
                "task", "write", "--team", TEAM, "--task", TASK, "--kind", "result",
            ],
            Some("The sum is 4."),
        )
        .await;
    let report = fixture
        .step(
            &mut lead,
            "REPORT-READ",
            &["task", "read", TASK, "--team", TEAM],
            None,
        )
        .await;
    assert!(report.to_string().contains("The sum is 4."));
    fixture
        .step(
            &mut lead,
            "CLOSE",
            &["task", "close", TASK, "--team", TEAM],
            None,
        )
        .await;
    let message = "Native owned Codex checked the result.";
    fixture
        .step(
            &mut reviewer,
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
    assert_eq!(receipts(&storage, &team_id).await, first_receipts);

    fn count_task_turns(directory: &Path) -> usize {
        fs::read_dir(directory)
            .unwrap()
            .map(|entry| {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    return count_task_turns(&path);
                }
                fs::read_to_string(path)
                    .unwrap()
                    .lines()
                    .map(|line| serde_json::from_str::<Value>(line).unwrap())
                    .filter(|entry| {
                        entry["type"] == "response_item"
                            && entry["payload"]["role"] == "user"
                            && entry["payload"]["content"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .any(|part| {
                                    part["text"]
                                        .as_str()
                                        .is_some_and(|text| text.contains(TASK_PROMPT))
                                })
                    })
                    .count()
            })
            .sum()
    }

    assert_eq!(count_task_turns(&fixture.profile.join("sessions")), 1);
}

async fn check_seat(fixture: &Fixture, launch: &mut Launch, role: &str, target: &str) {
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
    assert_eq!(context["actor"]["member_id"], role);
    let member = context["result"]["member_overview"]["members"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["member_id"] == role)
        .unwrap();
    assert_eq!(member["seat"]["pane_id"], target);
    assert_eq!(
        member["observation"]["availability"], "available",
        "{member}"
    );
}
