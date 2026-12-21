//! Opt-in macOS acceptance using the real Codex CLI and a local Responses endpoint.
#![cfg(target_os = "macos")]

use std::{
    collections::HashMap,
    ffi::OsString,
    fs::{self, File},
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
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use tokio::{
    io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader},
    net::{TcpListener, TcpStream},
    process::Command as AsyncCommand,
    time::{sleep, timeout},
};

const TEAM: &str = "fixture";
const COMMAND_ID: &str = "native-owned-fixture-task";
const TASK: &str = "task:native-owned-fixture-task";
const SUMMARY: &str = "Fresh terminal fixture: return the sum of 2 and 2";
const TASK_PROMPT: &str = "Read your assigned Task task:native-owned-fixture-task ";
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
            commands.remove(if text.contains(TASK) {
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
        fs::hard_link(source, &azami).unwrap();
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
}

struct HerdrFixture {
    executable: PathBuf,
    _server: Process,
}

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

    async fn empty_pane(&self, fixture: &Fixture, label: &str) -> String {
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
            self.command(fixture, &["pane", "rename", pane, label])
                .await,
        );
        pane.to_owned()
    }

    async fn run_codex(&self, fixture: &Fixture, pane: &str) {
        check(
            self.command(
                fixture,
                &[
                    "pane",
                    "run",
                    pane,
                    fixture.azami.to_str().unwrap(),
                    "--lang",
                    "en",
                    "agent",
                    "run",
                    "codex",
                ],
            )
            .await,
        );
    }
}

async fn trust_fixture_hooks(fixture: &Fixture) {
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
#[ignore = "requires the macOS sandbox and native binaries in AZAMI_TEST_CODEX and AZAMI_TEST_HERDR"]
async fn dedicated_codex_terminal_receives_the_first_task() {
    let herdr_binary =
        PathBuf::from(std::env::var_os("AZAMI_TEST_HERDR").expect("native Herdr binary"));
    let codex =
        fs::canonicalize(std::env::var_os("AZAMI_TEST_CODEX").expect("native Codex binary"))
            .unwrap();
    let root = tempfile::Builder::new()
        .prefix("az-ow-")
        .tempdir_in("/tmp")
        .unwrap();
    let model = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut fixture = Fixture::new(root.path(), &codex, model.local_addr().unwrap().port());
    fixture
        .environment
        .push(("HERDR_SESSION", "fresh-codex-fixture".into()));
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
    trust_fixture_hooks(&fixture).await;
    let herdr = HerdrFixture::start(&fixture, &herdr_binary).await;
    let pairing = pair(port, &token).await;
    check(
        fixture
            .cli(&["worker", "join", &origin], Some(&format!("{pairing}\n")))
            .await,
    );
    let lead_target = herdr.empty_pane(&fixture, "fixture-lead").await;
    let reviewer_target = herdr.empty_pane(&fixture, "fixture-reviewer").await;
    herdr.run_codex(&fixture, &lead_target).await;
    let _worker = fixture.start("worker.log", &["worker", "start"]);

    let operator = || {
        let mut command = fixture.command(&fixture.azami);
        command
            .env("AZAMI_TOKEN", &token)
            .env("AZAMI_SERVER_URL", &origin);
        command
    };
    until("coordinator and empty recipient window", async || {
        let output = fixture
            .cli_from(operator(), &["pane", "list", "--operator"], None)
            .await;
        let listing: Value = serde_json::from_slice(&output.stdout).ok()?;
        let panes = listing["result"]["panes"].as_array()?;
        (panes
            .iter()
            .any(|pane| pane["pane_id"] == lead_target && pane["seating"]["status"] == "ready")
            && panes.iter().any(|pane| {
                pane["pane_id"] == reviewer_target
                    && pane["binding_revision"].is_string()
                    && pane["seating"]["status"] == "unknown"
            }))
        .then_some(())
    })
    .await;
    let formation = fixture.work.join("formation.toml");
    fs::write(&formation, "version=1\nid='fixture'\ncoordinator='lead'\n[[roles]]\nid='lead'\n[[roles]]\nid='reviewer'\n").unwrap();
    let create = [
        "team",
        "create",
        TEAM,
        "--formation",
        formation.to_str().unwrap(),
        "--seat",
        "lead=lead@fixture-lead",
        "--seat",
        "reviewer=reviewer@fixture-reviewer",
    ];
    let storage = Storage::open_ledger(&database_url, MigrationMode::Explicit)
        .await
        .unwrap();
    let before = fixture_ledger_write_counts(&storage).await.unwrap();
    assert!(
        !fixture.cli(&create, None).await.status.success(),
        "a caller outside Codex created a Team"
    );
    assert_eq!(fixture_ledger_write_counts(&storage).await.unwrap(), before);
    let team = fixture
        .cli_from(
            operator(),
            &[&create[..3], &["--operator"], &create[3..]].concat(),
            None,
        )
        .await;
    assert!(
        team.status.success(),
        "{}",
        String::from_utf8_lossy(&team.stderr)
    );
    let team: Value = serde_json::from_slice(&team.stdout).unwrap();
    let team_id = RunId(team["result"]["team_id"].as_str().unwrap().to_owned());
    let socket = fixture
        .root
        .join("h/config/herdr/sessions/fresh-codex-fixture/herdr.sock");
    let lead = || {
        let mut command = fixture.command(&fixture.azami);
        command
            .env("HERDR_PANE_ID", &lead_target)
            .env("HERDR_SOCKET_PATH", &socket)
            .env("AZAMI_WORKER_PROVIDER_SOCKET", &socket);
        command
    };
    until("coordinator guide turn finished", async || {
        has_completed_turn(&fixture.profile.join("sessions")).then_some(())
    })
    .await;
    let seat = fixture
        .cli_from(lead(), &["member", "show", "--team", TEAM], None)
        .await;
    assert!(
        seat.status.success(),
        "{}",
        String::from_utf8_lossy(&seat.stderr)
    );
    assert!(String::from_utf8_lossy(&seat.stdout).contains("\"member_id\":\"lead\""));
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
        .cli_from(
            lead(),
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
    assert!(
        task.status.success(),
        "{}",
        String::from_utf8_lossy(&task.stderr)
    );
    let task: Value = serde_json::from_slice(&task.stdout).unwrap();
    assert_eq!(task["result"]["task_id"], TASK);
    assert_eq!(
        task["result"]["delivery"]["reason_code"], "awaiting_first_turn",
        "{task}"
    );
    herdr.run_codex(&fixture, &reviewer_target).await;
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
    assert_eq!(receipt.source, DeliveryReceiptSource::AgentHook);
    eprintln!("FIRST-TASK-NATIVE");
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
                                        .is_some_and(|text| text.contains(TASK))
                                })
                    })
                    .count()
            })
            .sum()
    }

    assert_eq!(count_task_turns(&fixture.profile.join("sessions")), 1);
}

fn has_completed_turn(directory: &Path) -> bool {
    fs::read_dir(directory)
        .into_iter()
        .flatten()
        .flatten()
        .any(|entry| {
            let path = entry.path();
            if path.is_dir() {
                return has_completed_turn(&path);
            }
            fs::read_to_string(path)
                .is_ok_and(|contents| contents.contains("\"type\":\"task_complete\""))
        })
}
