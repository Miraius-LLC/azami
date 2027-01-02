//! Private fixture transport. Antigravity exposes the CLI, not this protocol.

use std::{
    collections::{HashMap, VecDeque},
    fs::{self, OpenOptions},
    io::{self, Write as _},
    net::{Ipv4Addr, SocketAddrV4},
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader},
    net::{TcpListener, TcpStream, UnixListener, UnixStream},
    process::{Child, Command},
    task::JoinHandle,
};

use crate::peer::invalid;

pub(super) const SOCKET: &str = "agy.sock";
const TURN: std::time::Duration = std::time::Duration::from_millis(50);
const RECORDED_BYTES: usize = 3991;

pub(crate) struct Server {
    _transport: Transport,
    root: PathBuf,
    daemon: Option<Child>,
}

impl Server {
    pub(crate) async fn start(root: &Path) -> io::Result<Self> {
        let transport = Transport::start(root)?;
        let mut server = Self {
            _transport: transport,
            root: root.to_owned(),
            daemon: None,
        };
        server.start_daemon().await?;
        Ok(server)
    }

    pub(crate) async fn start_daemon(&mut self) -> io::Result<()> {
        if self.daemon.is_some() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "Antigravity fixture daemon is already started",
            ));
        }
        let daemon = Command::new(self.root.join("bin/agy"))
            .args(["server", "run"])
            .env_clear()
            .env(super::SERVER_ENV, self.root.join(SOCKET))
            .env("AZAMI_E2E_AGY_AUTO_HOOK", "1")
            .env("AZAMI_E2E_BINARY", self.root.join("bin/azami"))
            .env("XDG_RUNTIME_DIR", self.root.join("runtime"))
            .current_dir(&self.root)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;
        self.daemon = Some(ready_daemon(daemon).await?);
        Ok(())
    }

    pub(crate) async fn stop_daemon(&mut self) -> io::Result<()> {
        if let Some(mut daemon) = self.daemon.take() {
            daemon.kill().await?;
            fs::remove_file(self.root.join(SOCKET).with_extension("tcp"))?;
            fs::remove_file(self.root.join(SOCKET).with_extension("auto"))?;
        }
        Ok(())
    }
}

// Keep the control broker alive independently of the attachment process.
struct Transport(JoinHandle<()>);

impl Drop for Transport {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl Transport {
    fn start(root: &Path) -> io::Result<Self> {
        let listener = UnixListener::bind(root.join(SOCKET))?;
        let root = root.to_owned();
        Ok(Self(tokio::spawn(async move {
            if let Err(error) = serve(listener, &root).await {
                eprintln!("Antigravity fixture server: {error}");
            }
        })))
    }
}

pub(super) async fn run_daemon(socket: &Path) -> io::Result<()> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let hook_channel = if std::env::var_os("AZAMI_E2E_AGY_AUTO_HOOK").is_some() {
        Some("auto")
    } else {
        std::env::var_os("AZAMI_E2E_AGY_DAEMON_OWNER").map(|_| "hk")
    };
    let hooks = hook_channel
        .map(|extension| UnixListener::bind(socket.with_extension(extension)))
        .transpose()?;
    fs::write(
        socket.with_extension("tcp"),
        format!("{} {}", std::process::id(), listener.local_addr()?),
    )?;
    {
        let mut output = io::stdout().lock();
        writeln!(output, "Listening")?;
        output.flush()?;
    }
    let Some(hooks) = hooks else {
        return hold_attachments(&listener).await;
    };
    // A window may attach while a hook runs, and the hook must still reply.
    tokio::try_join!(hold_attachments(&listener), emit_hooks(&hooks, socket)).map(|_| ())
}

async fn hold_attachments(listener: &TcpListener) -> io::Result<()> {
    loop {
        let (mut stream, _) = listener.accept().await?;
        tokio::spawn(async move { stream.read(&mut [0]).await });
    }
}

async fn emit_hooks(listener: &UnixListener, daemon_socket: &Path) -> io::Result<()> {
    loop {
        emit_hook(listener, daemon_socket).await?;
    }
}

pub(super) async fn start_owned_daemon(socket: &Path) -> io::Result<Child> {
    let root = socket.parent().ok_or_else(invalid)?;
    let child = Command::new(root.join("bin/agy"))
        .args(["server", "run"])
        .env(super::SERVER_ENV, socket)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    ready_daemon(child).await
}

pub(super) async fn ready_daemon(mut child: Child) -> io::Result<Child> {
    let mut output = BufReader::new(child.stdout.take().ok_or_else(invalid)?);
    let mut ready = String::new();
    tokio::time::timeout(Duration::from_secs(5), output.read_line(&mut ready)).await??;
    if ready.trim_end() != "Listening" {
        return Err(invalid());
    }
    Ok(child)
}

async fn emit_hook(listener: &UnixListener, daemon_socket: &Path) -> io::Result<()> {
    let (socket, _) = listener.accept().await?;
    let mut socket = BufReader::new(socket);
    let mut line = String::new();
    socket.read_line(&mut line).await?;
    let request: Value = serde_json::from_str(&line)?;
    if let Some(probe) = request["cliProbe"].as_object() {
        let args = probe.get("args").ok_or_else(invalid)?;
        let configure = |cli: &mut Command| {
            for (key, field) in [
                (super::CONVERSATION_ENV, "conversationId"),
                ("ANTIGRAVITY_ROOT_CONVERSATION_ID", "rootConversationId"),
            ] {
                if let Some(id) = request[field].as_str() {
                    cli.env(key, id);
                } else {
                    cli.env_remove(key);
                }
            }
        };
        let mut invocation = json!({"args": args});
        if let Some(stdin) = probe.get("stdin").filter(|value| !value.is_null()) {
            invocation["stdin"] = stdin.clone();
        }
        let output = crate::peer::invoke_cli(&invocation, None, &configure).await?;
        socket
            .get_mut()
            .write_all(format!("{output}\n").as_bytes())
            .await?;
        return Ok(());
    }
    if let Some(probe) = request["taskProbe"].as_object() {
        let team = probe.get("team").and_then(Value::as_str).ok_or_else(invalid)?;
        let task = probe.get("task").and_then(Value::as_str).ok_or_else(invalid)?;
        let body = probe.get("body").and_then(Value::as_str).ok_or_else(invalid)?;
        let kind = probe.get("kind").and_then(Value::as_str).ok_or_else(invalid)?;
        let configure = |cli: &mut Command| {
            for (key, field) in [
                (super::CONVERSATION_ENV, "conversationId"),
                ("ANTIGRAVITY_ROOT_CONVERSATION_ID", "rootConversationId"),
            ] {
                if let Some(id) = request[field].as_str() {
                    cli.env(key, id);
                } else {
                    cli.env_remove(key);
                }
            }
        };
        let listed = crate::peer::invoke_cli(
            &json!({"args":["task","list","--team",team],"through":probe.get("through")}), None, &configure,
        ).await?;
        let written = crate::peer::invoke_cli(
            &json!({"args":["task","write",task,"--team",team,"-k",kind],"stdin":body,"through":probe.get("through")}),
            None, &configure,
        ).await?;
        let output = json!({"list": listed, "write": written});
        socket.get_mut().write_all(format!("{output}\n").as_bytes()).await?;
        return Ok(());
    }
    let id = request["conversationId"].as_str().ok_or_else(invalid)?;
    let notice = request["lastUserInput"].as_str();
    let invocation = request["invocationNum"].as_u64().unwrap_or(0);
    let payload = json!({"hookEventName":"PreInvocation", "conversationId":id,
        "rootConversationId":id,"invocationNum":invocation,"lastUserInput":notice.unwrap_or("Fixture hook input")});
    let response = if notice.is_some() {
        let output = super::run_callback(payload, Some("AZAMI_AGY_PRE_INVOCATION")).await?;
        // A real turn lasts seconds. Linux stamps process starts in 10 ms ticks, so
        // keep the callback that ends this turn from sharing the hook's tick.
        tokio::time::sleep(TURN).await;
        if output.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&output)?
        }
    } else {
        super::publish_hook(payload, false).await?;
        // A daemon-issued callback is not receiver evidence.
        super::publish_status(Some(id)).await?;
        Value::Null
    };
    if request["record"] == true
        && let Some(notice) = notice
    {
        let home = crate::peer::variable("HOME")?;
        let directory = Path::new(&home)
            .join(".gemini/antigravity-cli/brain")
            .join(id)
            .join(".system_generated/logs");
        fs::create_dir_all(&directory)?;
        let history = directory.join("transcript.jsonl");
        append(&history, &json!({"type":"USER_INPUT","content":notice}))?;
        for body in record_steps(&history, &response)? {
            self::request(
                &daemon_socket.with_file_name(SOCKET),
                json!({"action":"hook-input","conversation":id,"body":body}),
            )
            .await?;
        }
    }
    let reply = json!({"owner_pid":rustix::process::getppid().map(rustix::process::Pid::as_raw_nonzero),
        "daemon_pid":std::process::id(),"conversation_id":id,"response":response});
    socket
        .get_mut()
        .write_all(format!("{reply}\n").as_bytes())
        .await
}

fn record_steps<'a>(history: &Path, response: &'a Value) -> io::Result<Vec<&'a str>> {
    let mut inputs = Vec::new();
    for step in response["injectSteps"].as_array().into_iter().flatten() {
        if let Some(body) = step["userMessage"].as_str() {
            append(history, &json!({"type":"USER_INPUT","content":body}))?;
            inputs.push(body);
        } else if let Some(marker) = step["systemMessage"]["systemMessage"].as_str() {
            append(history, &json!({"type":"SYSTEM_MESSAGE","content":marker}))?;
        }
    }
    Ok(inputs)
}

async fn automatic_turn(root: &Path, id: &str, notice: &str) -> io::Result<Option<Vec<String>>> {
    let endpoint = root.join(SOCKET).with_extension("auto");
    if !endpoint.exists() {
        return Ok(None);
    }
    let history = root
        .join("home/.gemini/antigravity-cli/brain")
        .join(id)
        .join(".system_generated/logs/transcript.jsonl");
    fs::create_dir_all(history.parent().ok_or_else(invalid)?)?;
    append(&history, &json!({"type":"USER_INPUT","content":notice}))?;
    let reply = request(
        &endpoint,
        json!({"conversationId":id,"lastUserInput":notice}),
    )
    .await?;
    let bodies = record_steps(&history, &reply["response"])?
        .into_iter()
        .map(str::to_owned)
        .collect();
    append(
        &history,
        &json!({"type":"PLANNER_RESPONSE","content":"Fixture turn completed."}),
    )?;
    Ok(Some(bodies))
}

pub(super) async fn attach(socket: &Path) -> io::Result<TcpStream> {
    let (_, address) = discovered_daemon(socket)?;
    if *address.ip() != Ipv4Addr::LOCALHOST {
        return Err(io::Error::other(
            "Antigravity fixture daemon did not publish its listener",
        ));
    }
    TcpStream::connect(address).await
}

pub(super) fn discovered_daemon(socket: &Path) -> io::Result<(u32, SocketAddrV4)> {
    let discovery = fs::read_to_string(socket.with_extension("tcp"))?;
    let (pid, address) = discovery.split_once(' ').ok_or_else(invalid)?;
    Ok((
        pid.parse().map_err(io::Error::other)?,
        address.parse().map_err(io::Error::other)?,
    ))
}

pub(super) async fn request(socket: &Path, value: Value) -> io::Result<Value> {
    let stream = UnixStream::connect(socket).await?;
    let mut stream = BufReader::new(stream);
    stream
        .get_mut()
        .write_all(format!("{value}\n").as_bytes())
        .await?;
    let mut line = String::new();
    stream.read_line(&mut line).await?;
    let response: Value = serde_json::from_str(&line)?;
    if let Some(error) = response["error"].as_str() {
        return Err(io::Error::other(error.to_owned()));
    }
    Ok(response)
}

struct Window {
    current: Option<String>,
    attached: bool,
    draft: Option<String>,
}

struct Input {
    body: String,
    local_window: Option<PathBuf>,
    hold_turn: bool,
}

impl Input {
    fn remote(body: String) -> Self {
        Self {
            body,
            local_window: None,
            hold_turn: false,
        }
    }
}

#[derive(Default)]
struct Conversation {
    turns: usize,
    input_gate: Option<InputGate>,
    approval: Option<Approval>,
    pending: VecDeque<Input>,
    waiting_for_modal: bool,
}

struct Approval {
    answered: bool,
    signal: PathBuf,
    queue: Vec<Input>,
}

impl Conversation {
    fn status(&self, id: &str) -> Value {
        json!({
            "conversation_id": id,
            "confirmation_pending": self.approval.as_ref().is_some_and(|approval| !approval.answered),
            "queued_inputs": self.approval.as_ref().map_or(self.pending.len(), |approval| approval.queue.len()),
            "approval_allowed": self.approval.as_ref().is_some_and(|approval| approval.answered)
        })
    }
}

struct InputGate {
    prefix: String,
    signal: PathBuf,
    bodies: Vec<String>,
}

#[derive(Default)]
struct Sessions {
    shared_server_running: bool,
    windows: HashMap<PathBuf, Window>,
    conversations: HashMap<String, Conversation>,
}

fn text<'a>(request: &'a Value, key: &str) -> io::Result<&'a str> {
    request[key].as_str().ok_or_else(invalid)
}

fn append(path: &Path, row: &Value) -> io::Result<()> {
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    file.write_all(format!("{row}\n").as_bytes())
}

impl Sessions {
    fn observe(&mut self, window: &Path, conversation: Option<&str>, attached: bool) {
        self.windows
            .entry(window.to_owned())
            .and_modify(|window| window.current = conversation.map(str::to_owned))
            .or_insert_with(|| Window {
                current: conversation.map(str::to_owned),
                attached,
                draft: None,
            });
        if let Some(conversation) = conversation {
            self.conversations
                .entry(conversation.to_owned())
                .or_default();
        }
    }

    async fn act(&mut self, request: &Value) -> io::Result<Value> {
        let window_path = || text(request, "window").map(PathBuf::from);
        let conversation = || text(request, "conversation");
        match text(request, "action")? {
            "open" => {
                let session = match &request["conversation"] {
                    Value::Null => None,
                    Value::String(session) => {
                        uuid::Uuid::parse_str(session).map_err(io::Error::other)?;
                        Some(session.as_str())
                    }
                    _ => return Err(invalid()),
                };
                let attached = request["attached"] == true;
                let shared_server_started = attached && !self.shared_server_running;
                self.shared_server_running |= attached;
                self.observe(&window_path()?, session, attached);
                if let (Some(session), Some(prefix), Some(signal)) = (
                    session,
                    request["hold_prefix"].as_str(),
                    request["queued_signal"].as_str(),
                ) {
                    self.conversations
                        .get_mut(session)
                        .ok_or_else(invalid)?
                        .input_gate = Some(InputGate {
                        prefix: prefix.to_owned(),
                        signal: signal.into(),
                        bodies: Vec::new(),
                    });
                }
                Ok(json!({
                    "conversation_id":session,
                    "attached":attached,
                    "shared_server_started":shared_server_started
                }))
            }
            "window-status" => {
                let window = self.windows.get(&window_path()?).ok_or_else(invalid)?;
                Ok(json!({"conversation_id":window.current,"attached":window.attached}))
            }
            "close" => {
                self.windows.remove(&window_path()?);
                Ok(Value::Null)
            }
            "draft" => {
                let draft = text(request, "body")?;
                self.windows
                    .get_mut(&window_path()?)
                    .ok_or_else(invalid)?
                    .draft = Some(draft.to_owned());
                Ok(Value::Null)
            }
            "local-input" | "submit-draft" => {
                let path = window_path()?;
                let window = self.windows.get_mut(&path).ok_or_else(invalid)?;
                let session = window.current.as_deref().ok_or_else(invalid)?;
                let body = if request["action"] == "submit-draft" {
                    window.draft.take().ok_or_else(invalid)?
                } else {
                    text(request, "body")?.to_owned()
                };
                self.conversations
                    .get_mut(session)
                    .ok_or_else(invalid)?
                    .pending
                    .push_back(Input {
                        body,
                        local_window: Some(path),
                        hold_turn: request["hold_turn"] == true,
                    });
                Ok(json!({"conversation_id":session}))
            }
            "hook-input" => {
                let id = conversation()?;
                let body = json!(text(request, "body")?);
                for (path, window) in &self.windows {
                    if window.attached && window.current.as_deref() == Some(id) {
                        append(&path.join("conversation.jsonl"), &body)?;
                        let _ = UnixStream::connect(path.join("input.sock")).await;
                    }
                }
                Ok(Value::Null)
            }
            "hold-before-approval" => {
                // The lab observed a queued notice before the modal appeared.
                // Script that ordering without inventing a timing window.
                let state = self
                    .conversations
                    .get_mut(conversation()?)
                    .ok_or_else(invalid)?;
                state.waiting_for_modal = true;
                Ok(state.status(conversation()?))
            }
            "approval-pending" => {
                let window = window_path()?;
                let state = self
                    .conversations
                    .get_mut(conversation()?)
                    .ok_or_else(invalid)?;
                let signal = window.join("approval-answer.sock");
                state.waiting_for_modal = false;
                state.approval = Some(Approval {
                    answered: false,
                    signal: signal.clone(),
                    queue: state.pending.drain(..).collect(),
                });
                let mut status = state.status(conversation()?);
                status["approval_signal"] = json!(signal);
                Ok(status)
            }
            "receiver-allow" | "receiver-deny" => {
                let state = self
                    .conversations
                    .get_mut(conversation()?)
                    .ok_or_else(invalid)?;
                let approval = state
                    .approval
                    .as_mut()
                    .filter(|approval| !approval.answered)
                    .ok_or_else(invalid)?;
                state.pending.extend(approval.queue.drain(..));
                state.approval = None;
                let mut status = state.status(conversation()?);
                status["approval_allowed"] = json!(request["action"] == "receiver-allow");
                status["queued_inputs"] = json!(0);
                Ok(status)
            }
            "status" => Ok(self
                .conversations
                .get(conversation()?)
                .ok_or_else(invalid)?
                .status(conversation()?)),
            "input" | "paste" | "enter" => {
                // An explicit shared-server sender can run a saved embedded conversation.
                self.shared_server_running = true;
                let session = self
                    .conversations
                    .get_mut(conversation()?)
                    .ok_or_else(invalid)?;
                if let Some(approval) = session
                    .approval
                    .as_mut()
                    .filter(|approval| !approval.answered)
                {
                    if request["action"] == "input" {
                        approval
                            .queue
                            .push(Input::remote(text(request, "body")?.to_owned()));
                    } else {
                        // An attached terminal mirrors the modal. Enter chooses Allow.
                        // Keep queued input parked: this fault does not model its pickup.
                        approval.answered = true;
                        let _ = UnixStream::connect(&approval.signal).await;
                    }
                    let mut receipt = session.status(conversation()?);
                    receipt["accepted"] = json!(request["action"] == "input");
                    return Ok(receipt);
                }
                let body = text(request, "body")?;
                if let Some(gate) = session.input_gate.as_mut()
                    && (body.lines().any(|line| line.starts_with(&gate.prefix))
                        || super::notice::is_assignment_notice(body))
                {
                    gate.bodies.push(body.to_owned());
                    let signal = UnixStream::connect(&gate.signal).await?;
                    crate::providers::write_turn_signal(signal, "queued", &[body]).await?;
                } else {
                    session.pending.push_back(Input::remote(body.to_owned()));
                }
                if session.waiting_for_modal {
                    let mut status = session.status(conversation()?);
                    status["accepted"] = json!(true);
                    return Ok(status);
                }
                Ok(json!({"accepted":true}))
            }
            "release" => {
                let session = self
                    .conversations
                    .get_mut(conversation()?)
                    .ok_or_else(invalid)?;
                let released = session
                    .input_gate
                    .take()
                    .map_or_else(Vec::new, |gate| gate.bodies);
                session
                    .pending
                    .extend(released.iter().cloned().map(Input::remote));
                Ok(json!({"released":released}))
            }
            _ => Err(invalid()),
        }
    }

    async fn start_pending(&mut self, root: &Path) -> io::Result<()> {
        for (id, session) in &mut self.conversations {
            if session.waiting_for_modal
                || session
                    .approval
                    .as_ref()
                    .is_some_and(|approval| !approval.answered)
            {
                continue;
            }
            while let Some(Input { body, local_window, hold_turn }) = session.pending.pop_front() {
                session.turns += 1;
                let end = body.floor_char_boundary(RECORDED_BYTES.min(body.len()));
                let excerpt = &body[..end];
                let directory = root.join("brain").join(id).join(".system_generated/logs");
                fs::create_dir_all(&directory)?;
                append(
                    &directory.join("transcript.jsonl"),
                    &json!({
                        "type": "USER_INPUT",
                        "step": session.turns,
                        "content": format!("<USER_REQUEST>\n{excerpt}\n</USER_REQUEST>")
                    }),
                )?;
                let injected = if uuid::Uuid::parse_str(id).is_ok()
                    && self.windows.iter().any(|(path, window)| {
                        window.attached
                            && window.current.as_ref() == Some(id)
                            && local_window.as_ref().is_none_or(|local| local == path)
                    }) {
                    automatic_turn(root, id, &body).await?
                } else {
                    None
                };
                // The model sees the complete input after PreInvocation.
                append(&directory.join("fixture-model-input.jsonl"), &json!(body))?;
                // Saved USER_INPUT is independent of delivery to the live window.
                for (path, window) in &self.windows {
                    if window.current.as_ref() == Some(id)
                        && (window.attached || local_window.as_ref() == Some(path))
                    {
                        append(&path.join("conversation.jsonl"), &json!(excerpt))?;
                        for body in injected.iter().flatten() {
                            append(&path.join("conversation.jsonl"), &json!(body))?;
                        }
                        let _ = UnixStream::connect(path.join("input.sock")).await;
                        if let Ok(mut ui) = UnixStream::connect(path.join("agy-ui.sock")).await {
                            let _ = ui
                                .write_all(format!("{}\n", json!(excerpt)).as_bytes())
                                .await;
                            for body in injected.iter().flatten() {
                                let _ = ui
                                    .write_all(format!("{}\n", json!({"injected":body})).as_bytes())
                                    .await;
                            }
                            if injected.is_some() && !hold_turn {
                                let _ = ui
                                    .write_all(format!("{}\n", json!({"finished":id})).as_bytes())
                                    .await;
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

pub(super) async fn serve(listener: UnixListener, root: &Path) -> io::Result<()> {
    let mut sessions = Sessions::default();
    loop {
        let (stream, _) = listener.accept().await?;
        let mut stream = BufReader::new(stream);
        let mut line = String::new();
        if stream.read_line(&mut line).await? == 0 {
            continue;
        }
        let request: Value = serde_json::from_str(&line)?;
        let reply = sessions
            .act(&request)
            .await
            .unwrap_or_else(|error| json!({"error":error.to_string()}));
        let _ = stream
            .get_mut()
            .write_all(format!("{reply}\n").as_bytes())
            .await;
        // A submit can be accepted while the previous turn is still held.
        sessions.start_pending(root).await?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn ordinary_windows_start_or_join_the_shared_server() -> crate::Result<()> {
        let home = tempfile::tempdir()?;
        let settings = home.path().join(super::super::SETTINGS);
        fs::create_dir_all(settings.parent().ok_or_else(invalid)?)?;
        let mut sessions = Sessions::default();
        let open = |window: &str| -> io::Result<Value> {
            let attached = super::super::auto_start(home.path())?;
            Ok(json!({
                "action":"open", "conversation":uuid::Uuid::new_v4().to_string(),
                "window":window, "attached":attached
            }))
        };
        let initial = sessions.act(&open("default")?).await?;
        assert_eq!(initial["attached"], false);
        assert_eq!(initial["shared_server_started"], false);

        fs::write(&settings, br#"{"sharedServer":"auto-start"}"#)?;
        let first = sessions.act(&open("first")?).await?;
        let second = sessions.act(&open("second")?).await?;
        assert_eq!(first["attached"], true);
        assert_eq!(first["shared_server_started"], true);
        assert_eq!(second["attached"], true);
        assert_eq!(second["shared_server_started"], false);
        sessions
            .act(&json!({"action":"close","window":"first"}))
            .await?;
        let after_close = sessions.act(&open("third")?).await?;
        assert_eq!(after_close["shared_server_started"], false);

        fs::write(&settings, br#"{"sharedServer":"off"}"#)?;
        let explicit_off = sessions.act(&open("off")?).await?;
        assert_eq!(explicit_off["attached"], false);
        assert!(sessions.shared_server_running);
        Ok(())
    }

    #[tokio::test]
    async fn fresh_windows_wait_for_an_id_but_a_shared_resume_displays_input_immediately()
    -> crate::Result<()> {
        let root = tempfile::tempdir_in("/tmp")?;
        let mut sessions = Sessions::default();
        for name in ["first", "second"] {
            let window = root.path().join(name);
            fs::create_dir(&window)?;
            let status = sessions
                .act(&json!({
                    "action":"open", "window":window, "conversation":null, "attached":true,
                }))
                .await?;
            assert_eq!(status["attached"], true);
            assert_eq!(status["conversation_id"], Value::Null);
            assert!(!window.join("conversation.jsonl").exists());
        }
        assert!(sessions.conversations.is_empty());

        for (index, attached) in [true, true, false].into_iter().enumerate() {
            let conversation = uuid::Uuid::new_v4().to_string();
            let original = root.path().join(format!("original-{index}"));
            let resumed = root.path().join(format!("resumed-{index}"));
            fs::create_dir(&original)?;
            fs::create_dir(&resumed)?;
            // The real receiver publishes its ID after its first local turn.
            sessions.act(&json!({
                "action":"open", "window":original, "conversation":conversation, "attached":attached,
            })).await?;
            sessions
                .act(&json!({
                    "action":"local-input", "window":original, "body":"original local turn",
                }))
                .await?;
            sessions.start_pending(root.path()).await?;
            sessions
                .act(&json!({"action":"close","window":original}))
                .await?;
            let display = UnixListener::bind(resumed.join("agy-ui.sock"))?;

            let status = sessions
                .act(&json!({
                    "action":"open", "window":resumed, "conversation":conversation, "attached":true,
                }))
                .await?;
            assert_eq!(status["conversation_id"], conversation);
            assert_eq!(status["attached"], true);
            assert!(!resumed.join("conversation.jsonl").exists());
            assert_eq!(
                sessions
                    .act(&json!({
                        "action":"input", "conversation":conversation, "body":"first remote notice",
                    }))
                    .await?,
                json!({"accepted":true})
            );
            sessions.start_pending(root.path()).await?;
            let (stream, _) =
                tokio::time::timeout(Duration::from_secs(4), display.accept()).await??;
            let mut line = String::new();
            BufReader::new(stream).read_line(&mut line).await?;
            assert_eq!(
                serde_json::from_str::<String>(&line)?,
                "first remote notice"
            );
            assert!(futures_util::FutureExt::now_or_never(display.accept()).is_none());
            let saved = root
                .path()
                .join("brain")
                .join(&conversation)
                .join(".system_generated/logs/transcript.jsonl");
            let history = fs::read_to_string(saved)?;
            assert_eq!(history.matches("original local turn").count(), 1);
            assert_eq!(history.matches("first remote notice").count(), 1);
            assert_eq!(
                fs::read_to_string(resumed.join("conversation.jsonl"))?,
                "\"first remote notice\"\n"
            );
        }
        Ok(())
    }

    #[tokio::test]
    async fn acceptance_history_and_display_are_distinct() -> crate::Result<()> {
        let root = tempfile::tempdir()?;
        let first = uuid::Uuid::new_v4().to_string();
        let second = uuid::Uuid::new_v4().to_string();
        let ordinary = uuid::Uuid::new_v4().to_string();
        let attached = root.path().join("attached");
        let standalone = root.path().join("standalone");
        fs::create_dir(&attached)?;
        fs::create_dir(&standalone)?;
        let ui = UnixListener::bind(attached.join("agy-ui.sock"))?;
        // A listening test socket detects even an attempted update to an ordinary window.
        let offline_ui = UnixListener::bind(standalone.join("agy-ui.sock"))?;
        let queued_path = root.path().join("queued.sock");
        let queued = UnixListener::bind(&queued_path)?;
        let _server = Transport::start(root.path())?;
        let socket = root.path().join(SOCKET);
        let command = async |value| request(&socket, value).await;
        let open = async |id: &str, path: &Path, attached: bool| {
            command(json!({"action":"open","conversation":id,"window":path,"attached":attached}))
                .await
        };
        let signal = async |action: &str, id: &str| {
            command(json!({"action":action,"conversation":id})).await
        };
        let send = async |id: &str, body: &str| {
            let answer = command(json!({"action":"input","conversation":id,"body":body})).await?;
            assert_eq!(answer, json!({"accepted":true}));
            Ok::<_, io::Error>(())
        };
        let rows = |id: &str| {
            let path = root
                .path()
                .join("brain")
                .join(id)
                .join(".system_generated/logs/transcript.jsonl");
            fs::read_to_string(path).unwrap_or_default()
        };
        let barrier = async || {
            // A later reply follows processing of all prior input in this single server.
            signal("release", &second).await.map(drop)
        };
        tokio::time::timeout(Duration::from_secs(4), async {
            command(json!({
                "action":"open","conversation":first,"window":attached,"attached":true,
                "hold_prefix":"brief ","queued_signal":queued_path
            }))
            .await?;
            open(&ordinary, &standalone, false).await?;
            command(json!({"action":"draft","window":attached,"body":"unsent draft"})).await?;
            send(&first, "brief remote input").await?;
            let (notice, _) = queued.accept().await?;
            assert_eq!(
                crate::providers::read_turn_signal(notice, "queued").await?,
                ["brief remote input"]
            );
            assert!(rows(&first).is_empty());
            assert_eq!(
                signal("release", &first).await?,
                json!({"released":["brief remote input"]})
            );
            let (input, _) = ui.accept().await?;
            let mut body = String::new();
            BufReader::new(input).read_line(&mut body).await?;
            assert_eq!(serde_json::from_str::<String>(&body)?, "brief remote input");
            let recorded = rows(&first);
            let mut events = recorded.lines();
            let event: Value = serde_json::from_str(events.next().ok_or_else(invalid)?)?;
            assert!(events.next().is_none(), "{recorded}");
            assert_eq!(event["type"], "USER_INPUT");
            assert_eq!(
                event["content"],
                "<USER_REQUEST>\nbrief remote input\n</USER_REQUEST>"
            );
            assert!(!rows(&first).contains("unsent draft"));
            command(json!({"action":"submit-draft","window":attached})).await?;
            let (input, _) = ui.accept().await?;
            body.clear();
            BufReader::new(input).read_line(&mut body).await?;
            assert_eq!(serde_json::from_str::<String>(&body)?, "unsent draft");

            open(&second, &attached, true).await?;
            send(&first, "old conversation only").await?;
            send(&ordinary, "recorded without live display").await?;
            for size in [1024, 16_384, 65_536] {
                let body = format!("{}END", "x".repeat(size - 3));
                command(json!({"action":"paste","conversation":ordinary,"body":body})).await?;
            }
            barrier().await?;
            assert_eq!(rows(&first).matches("old conversation only").count(), 1);
            assert!(rows(&second).is_empty());
            let live = fs::read_to_string(attached.join("conversation.jsonl"))?;
            assert_eq!(live.lines().count(), 2);
            assert!(!live.contains("old conversation only"));
            assert!(!standalone.join("conversation.jsonl").exists());
            assert!(futures_util::FutureExt::now_or_never(ui.accept()).is_none());
            assert!(futures_util::FutureExt::now_or_never(offline_ui.accept()).is_none());
            let disconnected = rows(&ordinary);
            let events: Vec<Value> = disconnected
                .lines()
                .map(serde_json::from_str)
                .collect::<std::result::Result<_, _>>()?;
            assert_eq!(events.len(), 4);
            let delivered = fs::read_to_string(
                root.path()
                    .join("brain")
                    .join(&ordinary)
                    .join(".system_generated/logs/fixture-model-input.jsonl"),
            )?;
            let observed: Vec<String> = delivered
                .lines()
                .map(serde_json::from_str)
                .collect::<Result<_, _>>()?;
            assert_eq!(observed.len(), 4);
            assert_eq!(observed[0], "recorded without live display");
            assert!(observed[2].ends_with("END"));
            assert!(observed[3].ends_with("END"));
            assert_eq!(
                events[0]["content"],
                "<USER_REQUEST>\nrecorded without live display\n</USER_REQUEST>"
            );
            assert_eq!(
                events[1]["content"],
                format!("<USER_REQUEST>\n{}END\n</USER_REQUEST>", "x".repeat(1021))
            );
            for row in &events[2..] {
                assert_eq!(row["type"], "USER_INPUT");
                assert_eq!(
                    row["content"],
                    format!("<USER_REQUEST>\n{}\n</USER_REQUEST>", "x".repeat(3991))
                );
            }
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>(())
        })
        .await??;
        Ok(())
    }
    #[tokio::test]
    async fn startup_input_leaves_approval_pending_and_enter_fails_the_delivery_guard()
    -> crate::Result<()> {
        let root = tempfile::tempdir()?;
        let session = uuid::Uuid::new_v4().to_string();
        let _server = Transport::start(root.path())?;
        let socket = root.path().join(SOCKET);
        let command = async |action, body| {
            request(
                &socket,
                json!({
                    "action":action,"conversation":session,"window":root.path(),"body":body
                }),
            )
            .await
        };
        tokio::time::timeout(Duration::from_secs(4), async {
            command("open", "").await?;
            let answer = UnixListener::bind(root.path().join("approval-answer.sock"))?;
            for (action, body) in [("enter", ""), ("paste", "draft in the attached sender")] {
                let status = command("approval-pending", "").await?;
                assert_eq!(status["confirmation_pending"], true);
                assert_eq!(status["queued_inputs"], 0);
                let accepted = command("input", "one input waiting for approval").await?;
                assert_eq!(accepted["accepted"], true);
                assert_eq!(accepted["confirmation_pending"], true);
                assert_eq!(accepted["queued_inputs"], 1);
                assert!(!root.path().join("brain").exists());

                let (status, guard) = tokio::join!(
                    command(action, body),
                    crate::scenarios::message::write::assert_approval_unanswered(
                        &answer,
                        tokio::time::Instant::now() + Duration::from_secs(2),
                    )
                );
                let status = status?;
                assert_eq!(status["approval_allowed"], true);
                assert_eq!(status["confirmation_pending"], false);
                assert_eq!(status["queued_inputs"], 1);
                assert_eq!(status["accepted"], false);
                assert!(
                    guard
                        .unwrap_err()
                        .to_string()
                        .contains("answered a pending tool approval")
                );
                assert!(!root.path().join("brain").exists());
            }
            Ok::<_, io::Error>(())
        })
        .await??;
        Ok(())
    }

    #[tokio::test]
    async fn startup_notice_waits_for_the_receivers_answer_in_both_orderings() -> crate::Result<()>
    {
        let root = tempfile::tempdir_in("/tmp")?;
        let _server = Transport::start(root.path())?;
        let socket = root.path().join(SOCKET);
        let notice = format!("Azami Message message:message-write-{}.", "0".repeat(64));
        let notice = notice.as_str();
        tokio::time::timeout(Duration::from_secs(4), async {
            for (notice_first, answer) in [
                (false, "receiver-allow"),
                (false, "receiver-deny"),
                (true, "receiver-allow"),
                (true, "receiver-deny"),
            ] {
                let id = uuid::Uuid::new_v4().to_string();
                let window = root.path().join(&id);
                fs::create_dir(&window)?;
                let record = window.join("conversation.jsonl");
                let ui = UnixListener::bind(window.join("agy-ui.sock"))?;
                let ask = async |action| {
                    request(&socket, json!({
                        "action":action,"conversation":id,"window":window,"body":notice,"attached":true
                    })).await
                };
                ask("open").await?;
                let checkpoint = if notice_first { "hold-before-approval" } else { "approval-pending" };
                let initial = ask(checkpoint).await?;
                assert_eq!(initial["queued_inputs"], 0);
                let accepted = ask("input").await?;
                assert_eq!(accepted["queued_inputs"], 1);
                assert_eq!(accepted["confirmation_pending"], !notice_first);
                if notice_first {
                    assert_eq!(ask("approval-pending").await?["queued_inputs"], 1);
                }
                let pending = ask("status").await?;
                assert_eq!(pending["confirmation_pending"], true);
                assert_eq!(pending["approval_allowed"], false);
                assert!(!record.exists());
                assert!(futures_util::FutureExt::now_or_never(ui.accept()).is_none());

                let resolved = ask(answer).await?;
                assert_eq!(resolved["approval_allowed"], answer == "receiver-allow");
                let after = ask("status").await?;
                assert_eq!(after["confirmation_pending"], false);
                assert_eq!(after["queued_inputs"], 0);
                let transcript = fs::read_to_string(record)?;
                assert_eq!(transcript, format!("{}\n", json!(notice)));
                let (stream, _) = ui.accept().await?;
                let mut shown = String::new();
                BufReader::new(stream).read_line(&mut shown).await?;
                assert_eq!(serde_json::from_str::<String>(&shown)?, notice);
                assert!(futures_util::FutureExt::now_or_never(ui.accept()).is_none());
                let transcript = fs::read_to_string(root.path().join("brain").join(&id)
                    .join(".system_generated/logs/transcript.jsonl"))?;
                let started: Value = serde_json::from_str(&transcript)?;
                assert_eq!(started["type"], "USER_INPUT");
                assert_eq!(started["content"], format!("<USER_REQUEST>\n{notice}\n</USER_REQUEST>"));
                let reads = crate::providers::agy::notice::observed(&window)?;
                assert!(!crate::providers::agy::notice::has_body(
                    &[notice.into()], &reads, Some(crate::team::NoticeKind::Message), None, "Private body marker"
                )?);
            }
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>(())
        }).await??;
        Ok(())
    }
}
