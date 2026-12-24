//! The stock provider runs with disposable configuration and a local model.

use super::{
    CURRENT, Child, Duration, Path, PathBuf, Stdio, fixture_command, fixture_terminal, sleep,
    timeout,
};
use axum::{Json, Router, http::header, response::IntoResponse, routing::post};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, OpenOptions},
    io::{Read as _, Write as _},
    os::unix::process::CommandExt as _,
    sync::{Arc, Mutex},
};
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::time::Instant;

#[path = "stock_claude_reports.rs"]
mod reports;
#[path = "stock_claude_round_trip.rs"]
mod round_trip;

const ACTION: &str = "AZAMI_TEST_STOCK_ACTION";
const ROOT: &str = "AZAMI_TEST_STOCK_ROOT";
const ROLE: &str = "AZAMI_TEST_STOCK_ROLE";
const MODE: &str = "AZAMI_TEST_STOCK_MODE";
const STOCK_BINARY: &str = "AZAMI_TEST_STOCK_CLAUDE_BINARY";
const DATABASE: &str = "AZAMI_TEST_STOCK_DATABASE";
const HERDR: &str = "AZAMI_TEST_STOCK_HERDR";
const REAL_HOME: &str = "AZAMI_TEST_STOCK_REAL_HOME";
const DIALOG: &[u8] = b"Make auto mode your default permission mode?";

pub(super) fn spawn(root: &Path, mode: &str, database: &str, herdr: &Path) -> Child {
    fixture_command(root, &std::env::current_exe().unwrap())
        .env_remove(azami_config::CLIENT_TOKEN_ENV)
        .env(ACTION, "drive")
        .env(ROOT, root)
        .env(MODE, mode)
        .env(DATABASE, database)
        .env(HERDR, herdr)
        .env(REAL_HOME, std::env::var_os("HOME").unwrap())
        .env("USER", std::env::var_os("USER").unwrap())
        .env(STOCK_BINARY, std::env::var_os(STOCK_BINARY).unwrap())
        .args(["--exact", "stock_claude::entry", "--nocapture"])
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .kill_on_drop(true)
        .spawn()
        .unwrap()
}

#[test]
fn entry() {
    let Ok(action) = std::env::var(ACTION) else {
        return;
    };
    let root = PathBuf::from(std::env::var_os(ROOT).unwrap())
        .canonicalize()
        .unwrap();
    match action.as_str() {
        "launch" => launch(&root),
        "hook" => hook(&root),
        "send" => round_trip::send(&root),
        "drive" => {
            let mode = std::env::var(MODE).unwrap();
            let stock = PathBuf::from(std::env::var_os(STOCK_BINARY).unwrap())
                .canonicalize()
                .unwrap();
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(drive(root, stock, &mode));
        }
        _ => panic!("unexpected fixture action {action}"),
    }
}

fn shell_word(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn helper_command(root: &Path, action: &str) -> String {
    let helper = root.join("stock-claude-fixture");
    format!(
        "{ACTION}={action} {} --exact stock_claude::entry --nocapture",
        shell_word(helper.to_str().unwrap())
    )
}

async fn drive(root: PathBuf, stock: PathBuf, mode: &str) {
    let config = root.join("home/.claude");
    fs::create_dir(&config).unwrap();
    let project = root.join("project");
    fs::create_dir(&project).unwrap();
    fs::File::create(root.join("prompts.jsonl")).unwrap();
    let helper = root.join("stock-claude-fixture");
    let current = std::env::current_exe().unwrap();
    if fs::hard_link(&current, &helper).is_err() {
        fs::copy(current, &helper).unwrap();
    }
    let home = std::env::var(REAL_HOME).unwrap();
    fs::write(root.join("claude.sb"), format!(
        "(version 1)\n(allow default)\n(deny network*)\n(allow network* (local unix-socket))\n\
         (allow network-outbound (remote ip \"localhost:*\"))\n(deny file-read* (subpath {home:?}))\n\
         (allow file-read* (literal {CURRENT:?}) (literal {stock:?}))\n(deny file-write*)\n\
         (allow file-write* (subpath {root:?}) (literal \"/dev/null\") (regex #\"^/dev/ttys[0-9]+$\"))\n"
    )).unwrap();
    fs::write(
        config.join(".claude.json"),
        json!({
            "hasCompletedOnboarding": true,
            "projects": {project.to_str().unwrap(): {"hasTrustDialogAccepted": true}},
        })
        .to_string(),
    )
    .unwrap();
    let handler = json!([{"hooks": [{
        "type": "command",
        "command": format!("{} >/dev/null", helper_command(&root, "hook")),
    }]}]);
    let report_mode = mode == "reports";
    let hooks = if report_mode {
        vec!["UserPromptSubmit"]
    } else {
        vec!["SessionStart", "UserPromptSubmit", "SessionEnd", "Stop"]
    };
    let allow = if report_mode {
        Vec::new()
    } else {
        round_trip::markers()
            .into_iter()
            .map(|marker| format!("Bash({})", round_trip::send_command(&root, marker)))
            .collect()
    };
    fs::write(config.join("settings.json"), json!({
        "permissions": {"defaultMode": "default", "allow": allow},
        "hooks": hooks.into_iter().map(|name| (name.to_owned(), handler.clone())).collect::<serde_json::Map<_, _>>(),
    }).to_string()).unwrap();
    if mode == "restart" {
        let alternate = root.join("alternate-claude");
        fs::create_dir(&alternate).unwrap();
        for file in [".claude.json", "settings.json"] {
            fs::copy(config.join(file), alternate.join(file)).unwrap();
        }
    }

    let database = azami_storage::Storage::connect(&std::env::var(DATABASE).unwrap())
        .await
        .unwrap();
    let model = Arc::new(Model {
        root: root.clone(),
        mode: mode.to_owned(),
        database,
        issued: Mutex::default(),
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let router = Router::new().route(
        "/{*path}",
        post({
            let model = Arc::clone(&model);
            move |path, request| model_response(Arc::clone(&model), path, request)
        }),
    );
    let _server = Background(tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    }));
    let roles = if report_mode {
        [reports::LEAD, reports::REVIEWER]
    } else {
        ["leader", "reviewer"]
    };
    let mut windows = Windows {
        root: root.clone(),
        children: roles
            .into_iter()
            .filter(|role| mode != "restart" || *role == "leader")
            .map(|role| {
                (
                    role,
                    Window::spawn(&helper, &root, &stock, mode, role, address),
                )
            })
            .collect(),
        model,
    };
    if let Some(leader) = windows.children.get("leader") {
        fs::write(root.join("leader-pid"), leader.pid.to_string()).unwrap();
    }
    if mode == "restart" {
        windows
            .wait(
                "Worker has observed the leader",
                Duration::from_secs(15),
                |_| root.join("open-alternate-config").is_file(),
            )
            .await;
        windows.children.insert(
            "reviewer",
            Window::spawn(&helper, &root, &stock, mode, "reviewer", address),
        );
    }
    windows
        .wait(
            "native socket registration",
            Duration::from_secs(10),
            |windows| {
                roles
                    .iter()
                    .all(|role| windows.registration(role)["messagingSocketPath"].is_string())
            },
        )
        .await;
    for role in roles {
        windows
            .wait("permission prompt", Duration::from_secs(10), |windows| {
                contains(&windows.children[role].screen, DIALOG)
            })
            .await;
        windows
            .children
            .get_mut(role)
            .unwrap()
            .terminal
            .send(b"\x1b");
        if report_mode {
            reports::native_prompt(&mut windows, role, "fixture bootstrap").await;
        }
    }
    if mode == "herdr" {
        for role in roles {
            windows.connect_registered(role).await;
        }
    }
    if report_mode {
        reports::run(&mut windows).await;
    } else {
        round_trip::run(&mut windows, mode).await;
    }
}

fn launch(root: &Path) -> ! {
    rustix::process::setsid().unwrap();
    rustix::process::ioctl_tiocsctty(std::io::stdin()).unwrap();
    let mode = std::env::var(MODE).unwrap();
    let role = std::env::var(ROLE).unwrap();
    let stock = std::env::var_os(STOCK_BINARY).unwrap();
    let mut profile = root.join("claude.sb");
    let mut native = None;
    if uses_pid_socket(&mode) {
        let socket = pid_socket(std::process::id());
        assert!(socket.symlink_metadata().is_err());
        let rules = fs::read_to_string(&profile).unwrap();
        profile = root.join(format!("{role}.sb"));
        fs::write(
            &profile,
            format!("{rules}(allow file-write* (literal {socket:?}))\n"),
        )
        .unwrap();
        native = Some(socket);
    }
    let mut command = std::process::Command::new("/usr/bin/sandbox-exec");
    command.args(["-f"]).arg(profile).arg(stock);
    if let Some(socket) = native {
        command.arg("--messaging-socket-path").arg(socket);
    }
    panic!(
        "{}",
        command
            .env_remove(ACTION)
            .current_dir(root.join("project"))
            .args([
                "--setting-sources",
                "user",
                "--strict-mcp-config",
                "--mcp-config",
                r#"{"mcpServers":{}}"#
            ])
            .exec()
    );
}

fn hook(root: &Path) {
    let mut data = Vec::new();
    std::io::stdin().read_to_end(&mut data).unwrap();
    let event: Value = serde_json::from_slice(&data).unwrap();
    let kind = event["hook_event_name"].as_str().unwrap();
    let role = std::env::var(ROLE).unwrap();
    let row = json!([
        role,
        kind,
        event["source"],
        event["session_id"],
        event["prompt"].as_str().unwrap_or_default()
    ]);
    append(root.join("prompts.jsonl"), format!("{row}\n").as_bytes());
    if kind != "Stop" {
        let mut child = std::process::Command::new(CURRENT)
            .arg("hook-receipt")
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(&data).unwrap();
        assert!(child.wait().unwrap().success());
    }
    if kind == "SessionStart" && event["source"] == "clear" {
        fs::write(
            root.join("reviewer-cleared"),
            event["session_id"].as_str().unwrap(),
        )
        .unwrap();
    }
}

fn append(path: PathBuf, data: &[u8]) {
    OpenOptions::new()
        .append(true)
        .create(true)
        .open(path)
        .unwrap()
        .write_all(data)
        .unwrap();
}

fn contains(bytes: &[u8], needle: &[u8]) -> bool {
    bytes.windows(needle.len()).any(|window| window == needle)
}

struct Model {
    root: PathBuf,
    mode: String,
    database: azami_storage::Storage,
    issued: Mutex<HashSet<&'static str>>,
}

async fn model_response(
    model: Arc<Model>,
    axum::extract::Path(path): axum::extract::Path<String>,
    Json(request): Json<Value>,
) -> axum::response::Response {
    if path.ends_with("/count_tokens") {
        return Json(json!({"input_tokens": 1})).into_response();
    }
    let messages = request["messages"].as_array().unwrap();
    let reply = if model.mode == "reports" {
        reports::hold_progress(&model, messages).await;
        None
    } else {
        round_trip::model_command(&model, messages)
    };
    let message = json!({"id":"msg_fixture","type":"message","role":"assistant",
        "content":[],"model":request["model"],"stop_reason":null,"stop_sequence":null,
        "usage":{"input_tokens":1,"output_tokens":0}});
    let mut events = vec![("message_start", json!({"message":message}))];
    if let Some((marker, command)) = &reply {
        events.push((
            "content_block_start",
            json!({"index":0,"content_block":{
                "type":"tool_use","id":format!("toolu_{}", marker.replace('-', "_")),
                "name":"Bash","input":{}
            }}),
        ));
        events.push((
            "content_block_delta",
            json!({"index":0,"delta":{
                "type":"input_json_delta","partial_json":json!({"command":command,
                "description":"Send synthetic fixture Message"}).to_string()
            }}),
        ));
    } else {
        events.push((
            "content_block_start",
            json!({"index":0,"content_block":{"type":"text","text":""}}),
        ));
        events.push((
            "content_block_delta",
            json!({"index":0,"delta":{"type":"text_delta","text":"Fixture complete."}}),
        ));
    }
    events.extend([
        ("content_block_stop", json!({"index":0})),
        ("message_delta", json!({"delta":{"stop_reason":if reply.is_some() {"tool_use"} else {"end_turn"},"stop_sequence":null},"usage":{"output_tokens":10}})),
        ("message_stop", json!({})),
    ]);
    let mut response = String::new();
    for (name, mut data) in events {
        use std::fmt::Write as _;
        data["type"] = json!(name);
        write!(response, "event: {name}\ndata: {data}\n\n").unwrap();
    }
    ([(header::CONTENT_TYPE, "text/event-stream")], response).into_response()
}

struct Window {
    terminal: fixture_terminal::Terminal,
    child: Child,
    pid: u32,
    screen: Vec<u8>,
    pid_socket: bool,
}

impl Window {
    fn spawn(
        helper: &Path,
        root: &Path,
        stock: &Path,
        mode: &str,
        role: &str,
        model: std::net::SocketAddr,
    ) -> Self {
        let terminal = fixture_terminal::Terminal::new();
        let mut command = fixture_command(root, helper);
        command
            .env_remove(azami_config::CLIENT_TOKEN_ENV)
            .env(ACTION, "launch")
            .env(ROOT, root)
            .env(ROLE, role)
            .env(MODE, mode)
            .env(STOCK_BINARY, stock)
            .env("TERM", "xterm-256color")
            .env("USER", std::env::var_os("USER").unwrap())
            .env("PATH", "/usr/bin:/bin")
            .env("SHELL", "/bin/sh")
            .env("TMPDIR", format!("{}/runtime/", root.display()))
            .env("CLAUDE_CODE_TMPDIR", root.join("runtime"))
            .env("CLAUDE_CONFIG_DIR", config(root, mode, role))
            .env("ANTHROPIC_AUTH_TOKEN", "synthetic-fixture")
            .env("ANTHROPIC_BASE_URL", format!("http://{model}"))
            .env("DISABLE_TELEMETRY", "1")
            .env("DISABLE_AUTOUPDATER", "1")
            .args(["--exact", "stock_claude::entry", "--nocapture"])
            .stdin(terminal.slave.try_clone().unwrap())
            .stdout(terminal.slave.try_clone().unwrap())
            .stderr(terminal.slave.try_clone().unwrap())
            .kill_on_drop(true);
        if visible(root, mode, role) {
            command.env("HERDR_PANE_ID", role);
        }
        let child = command.spawn().unwrap();
        let pid = child.id().unwrap();
        Self {
            terminal,
            child,
            pid,
            screen: Vec::new(),
            pid_socket: uses_pid_socket(mode),
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        if let Some(pid) = rustix::process::Pid::from_raw(self.pid.try_into().unwrap()) {
            let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
        }
        let _ = self.child.start_kill();
        if self.pid_socket {
            let _ = fs::remove_file(pid_socket(self.pid));
        }
    }
}

fn uses_pid_socket(mode: &str) -> bool {
    // The Herdr observation path looks up Claude's socket by PID.
    matches!(mode, "reports" | "mixed" | "alias-restart")
}

fn pid_socket(pid: u32) -> PathBuf {
    PathBuf::from("/private/tmp/cc-socks").join(format!("{pid}.sock"))
}

fn config(root: &Path, mode: &str, role: &str) -> PathBuf {
    if mode == "restart" && role == "reviewer" {
        root.join("alternate-claude")
    } else {
        root.join("home/.claude")
    }
}

fn read_registration(root: &Path, mode: &str, role: &str, pid: u32) -> Value {
    fs::read(config(root, mode, role).join(format!("sessions/{pid}.json")))
        .ok()
        .and_then(|data| serde_json::from_slice(&data).ok())
        .unwrap_or(Value::Null)
}

pub(super) fn leader_binding(
    root: &Path,
    mode: &str,
) -> Option<(azami_plugin::TargetId, azami_plugin::SessionId)> {
    let pid = fs::read_to_string(root.join("leader-pid"))
        .ok()?
        .parse()
        .ok()?;
    let registration = read_registration(root, mode, "leader", pid);
    let session = registration["sessionId"].as_str()?;
    if mode == "herdr" {
        return Some((
            azami_plugin::TargetId("leader".into()),
            azami_worker::claude::member_binding(session),
        ));
    }
    let (target, foreground) = azami_worker::claude::native_foreground(pid)?;
    let binding = format!("claude:tty:{pid}:{}:{session}", foreground.instance.1);
    Some((target, azami_plugin::SessionId(binding)))
}

struct Windows {
    root: PathBuf,
    children: HashMap<&'static str, Window>,
    model: Arc<Model>,
}

impl Windows {
    fn registration(&self, role: &str) -> Value {
        read_registration(&self.root, &self.model.mode, role, self.children[role].pid)
    }

    fn session(&self, role: &str) -> String {
        self.registration(role)["sessionId"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    fn records(&self) -> Vec<Value> {
        fs::read_to_string(self.root.join("prompts.jsonl"))
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    async fn wait(
        &mut self,
        description: &str,
        budget: Duration,
        mut condition: impl FnMut(&Self) -> bool,
    ) {
        let end = Instant::now() + budget;
        loop {
            for (role, window) in &mut self.children {
                assert!(
                    window.child.try_wait().unwrap().is_none(),
                    "{role} fixture exited"
                );
                window
                    .terminal
                    .read_output(&mut window.screen, end.into_std());
            }
            if condition(self) {
                return;
            }
            if Instant::now() >= end {
                for (role, window) in &self.children {
                    eprintln!(
                        "{role}: {}",
                        String::from_utf8_lossy(
                            &window.screen[window.screen.len().saturating_sub(2000)..]
                        )
                    );
                }
                eprintln!(
                    "Prompt events: {:?}",
                    self.records()
                        .iter()
                        .map(|row| &row.as_array().unwrap()[..4])
                        .collect::<Vec<_>>()
                );
                panic!("isolated Claude did not reach {description}");
            }
            tokio::time::sleep_until(end.min(Instant::now() + Duration::from_millis(20))).await;
        }
    }

    async fn connect_registered(&self, role: &str) -> (tokio::net::UnixStream, Value) {
        let registration = self.registration(role);
        let path = PathBuf::from(registration["messagingSocketPath"].as_str().unwrap())
            .canonicalize()
            .unwrap();
        let pid = self.children[role].pid;
        if uses_pid_socket(&self.model.mode) {
            assert_eq!(path, pid_socket(pid));
        } else {
            assert!(path.starts_with(&self.root), "{path:?}");
        }
        let stream = timeout(
            Duration::from_secs(3),
            tokio::net::UnixStream::connect(path),
        )
        .await
        .unwrap()
        .unwrap();
        use azami_plugin::claude_process::{verify_claude_peer, worker_effective_uid};
        verify_claude_peer(&stream, pid, worker_effective_uid().unwrap()).unwrap();
        (stream, registration)
    }

    async fn submit(&self, role: &str, prompt: &str) {
        let (mut stream, registration) = self.connect_registered(role).await;
        let frame = json!({"type":"user","session_id":registration["sessionId"],
            "message":{"role":"user","content":prompt}});
        timeout(
            Duration::from_secs(3),
            stream.write_all(format!("{frame}\n").as_bytes()),
        )
        .await
        .unwrap()
        .unwrap();
    }

    fn plugin(&self, socket: PathBuf) -> Plugin {
        let windows = self
            .children
            .iter()
            .map(|(&role, window)| (role, window.pid))
            .collect();
        Plugin::start(self.root.clone(), self.model.mode.clone(), windows, socket)
    }
}

fn visible(root: &Path, mode: &str, role: &str) -> bool {
    match mode {
        "reports" => role != reports::LEAD || !root.join("hide-coordinator").exists(),
        "herdr" => true,
        "mixed" => role == "reviewer",
        "alias-restart" => {
            root.join("alias-provider-restored").exists()
                || role
                    == if root.join("restart-worker").exists() {
                        "leader"
                    } else {
                        "reviewer"
                    }
        }
        _ => false,
    }
}

struct Background(tokio::task::JoinHandle<()>);
impl Drop for Background {
    fn drop(&mut self) {
        self.0.abort();
    }
}

struct Plugin {
    _server: Background,
    updates: tokio::sync::broadcast::Sender<()>,
    snapshot: Arc<tokio::sync::Notify>,
    path: PathBuf,
}

impl Plugin {
    fn start(
        root: PathBuf,
        mode: String,
        windows: HashMap<&'static str, u32>,
        path: PathBuf,
    ) -> Self {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let listener = tokio::net::UnixListener::bind(&path).unwrap();
        let (updates, _) = tokio::sync::broadcast::channel(8);
        let events = updates.clone();
        let snapshot = Arc::new(tokio::sync::Notify::new());
        let posted = Arc::clone(&snapshot);
        let windows = Arc::new(windows);
        let server = tokio::spawn(async move {
            let mut peers = tokio::task::JoinSet::new();
            loop {
                tokio::select! {
                    accepted = listener.accept() => {
                        let (stream, _) = accepted.unwrap();
                        let root = root.clone();
                        let mode = mode.clone();
                        let windows = Arc::clone(&windows);
                        let snapshot = Arc::clone(&posted);
                        let events = events.subscribe();
                        peers.spawn(serve_plugin_peer(stream, root, mode, windows, snapshot, events));
                    }
                    done = peers.join_next(), if !peers.is_empty() => {
                        done.unwrap().unwrap();
                    }
                }
            }
        });
        Self {
            _server: Background(server),
            updates,
            snapshot,
            path,
        }
    }
}

impl Drop for Plugin {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

async fn serve_plugin_peer(
    stream: tokio::net::UnixStream,
    root: PathBuf,
    mode: String,
    windows: Arc<HashMap<&'static str, u32>>,
    snapshot: Arc<tokio::sync::Notify>,
    mut events: tokio::sync::broadcast::Receiver<()>,
) {
    let (reader, mut writer) = stream.into_split();
    let mut lines = BufReader::new(reader).lines();
    let mut subscribed = false;
    loop {
        tokio::select! {
            update = events.recv(), if subscribed => {
                if update.is_err() || writer.write_all(b"{\"event\":\"pane_updated\",\"data\":{}}\n").await.is_err() { return; }
            }
            line = lines.next_line() => {
                let Ok(Some(line)) = line else { return; };
                let request: Value = serde_json::from_str(&line).unwrap();
                let method = request["method"].as_str().unwrap();
                let result = match method {
                    "events.subscribe" => {
                        subscribed = true;
                        json!({"type":"subscription_started"})
                    }
                    "session.snapshot" => {
                        let panes: Vec<_> = windows.iter().filter_map(|(&role, &pid)| {
                            if !visible(&root, &mode, role) { return None; }
                            let registration = read_registration(&root, &mode, role, pid);
                            let session = registration["sessionId"].as_str()?;
                            Some(json!({"pane_id":role,"label":format!("Claude Code ({pid})"),"terminal_id":role,
                                "agent_session":{"source":"herdr:claude","agent":"claude","kind":"id","value":session}}))
                        }).collect();
                        json!({"type":"session_snapshot","snapshot":{"panes":panes}})
                    }
                    "pane.process_info" => {
                        let role = request["params"]["pane_id"].as_str().unwrap();
                        let mut processes = Vec::new();
                        if let Some(&pid) = windows.get(role).filter(|_| visible(&root, &mode, role)) {
                            let process = std::process::Command::new("/bin/ps")
                                .args(["-p", &pid.to_string(), "-o", "ucomm="]).output().unwrap();
                            let name = String::from_utf8_lossy(&process.stdout);
                            if !name.trim().is_empty() { processes.push(json!({"pid":pid,"name":name.trim()})); }
                        } else { fs::write(root.join("unexpected-foreground"), b"").unwrap(); }
                        json!({"type":"pane_process_info","process_info":{"pane_id":role,"foreground_processes":processes}})
                    }
                    _ => panic!("unexpected plugin command {method}"),
                };
                let response = json!({"id":request["id"],"result":result});
                if writer.write_all(format!("{response}\n").as_bytes()).await.is_err() { return; }
                if method == "session.snapshot" { snapshot.notify_one(); }
            }
        }
    }
}
