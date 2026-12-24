//! Foreground client for one Codex App Server thread.
use std::{
    collections::{BTreeMap, VecDeque},
    io::{self, Write},
    pin::Pin,
    process::Stdio,
    time::Duration,
};

use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt, BufReader},
    process::Command,
    sync::{mpsc, oneshot},
    time::{Instant, timeout, timeout_at},
};

use tokio::io::AsyncReadExt as _;

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod typing;

const STARTUP: Duration = Duration::from_secs(30);
const SHUTDOWN: Duration = Duration::from_secs(2);
const TURN_START_CORRELATION: Duration = Duration::from_secs(5);
const MAX_FRAME: usize = 1024 * 1024;

#[cfg(unix)]
const SUPERVISE: &str = "--azami-owned-codex-supervisor";

#[derive(Debug, thiserror::Error)]
pub(super) enum Error {
    #[error("The Codex foreground client requires a terminal.")]
    Terminal,
    #[error("Could not start Codex App Server. Check that codex is installed and on PATH.")]
    Launch(#[source] io::Error),
    #[error("Could not open a new Codex thread before the startup deadline.")]
    Startup,
    #[error("The Codex App Server connection ended or returned an unsupported response.")]
    Connection,
    #[error("Could not verify the Codex conversation and its tools with the Worker.")]
    OwnedWorker,
    #[error("Could not read or write the terminal.")]
    Console(#[source] io::Error),
}

struct Connection<I, O> {
    input: I,
    output: O,
    frame: Vec<u8>,
    next_id: u64,
}

impl<I: AsyncWrite + Unpin, O: AsyncBufRead + Unpin> Connection<I, O> {
    async fn send(&mut self, value: Value) -> Result<(), Error> {
        let bytes = encode_frame(&value)?;
        timeout(SHUTDOWN, self.input.write_all(&bytes))
            .await
            .map_err(|_| Error::Connection)?
            .map_err(|_| Error::Connection)
    }

    async fn request(&mut self, method: &str, params: Value) -> Result<u64, Error> {
        self.next_id += 1;
        let id = self.next_id;
        self.send(json!({ "id": id, "method": method, "params": params }))
            .await?;
        Ok(id)
    }

    fn turn_frame(&mut self, thread: &str, prompt: &str) -> Result<(u64, Vec<u8>), Error> {
        self.next_id += 1;
        let request = self.next_id;
        let frame = encode_frame(&json!({
            "id": request, "method": "turn/start",
            "params": turn_start_params(thread, prompt)
        }))?;
        Ok((request, frame))
    }

    fn steer_frame(
        &mut self,
        thread: &str,
        turn: &str,
        text: &str,
    ) -> Result<(u64, Vec<u8>), Error> {
        self.next_id += 1;
        let request = self.next_id;
        let frame = encode_frame(&json!({
            "id": request, "method": "turn/steer",
            "params": {
                "threadId": thread,
                "expectedTurnId": turn,
                "input": [{"type": "text", "text": text}]
            }
        }))?;
        Ok((request, frame))
    }

    async fn receive(&mut self) -> Result<Value, Error> {
        receive_frame(&mut self.output, &mut self.frame).await
    }

    async fn response(&mut self, id: u64) -> Result<Value, Error> {
        loop {
            let message = self.receive().await?;
            if message["method"].is_string() && !message["id"].is_null() {
                self.reject_request(&message["id"]).await?;
            } else if message["id"].as_u64() == Some(id) {
                return message.get("result").cloned().ok_or(Error::Connection);
            }
        }
    }

    async fn reject_request(&mut self, id: &Value) -> Result<(), Error> {
        self.send(json!({
            "id": id,
            "error": {"code": -32601, "message": "Unsupported foreground client request"}
        }))
        .await
    }

    async fn verify_member_tools(&mut self, thread: &str) -> Result<(), Error> {
        let id = self
            .request(
                "mcpServerStatus/list",
                json!({
                    "threadId": thread,
                    "serverName": azami_mcp::MEMBER_SERVER_NAME,
                    "detail": "toolsAndAuthOnly"
                }),
            )
            .await?;
        let status = self.response(id).await?;
        let tools = status["data"]
            .as_array()
            .and_then(|servers| {
                servers
                    .iter()
                    .find(|server| server["name"] == azami_mcp::MEMBER_SERVER_NAME)
            })
            .and_then(|server| server["tools"].as_object())
            .ok_or(Error::OwnedWorker)?;
        if tools.len() != 2
            || !tools.contains_key(azami_mcp::TASK_LIST)
            || !tools.contains_key(azami_mcp::TASK_RESULT)
        {
            return Err(Error::OwnedWorker);
        }
        Ok(())
    }

    async fn start(&mut self) -> Result<String, Error> {
        let init = self
            .request(
                "initialize",
                json!({ "clientInfo": { "name": "azami", "version": env!("CARGO_PKG_VERSION") } }),
            )
            .await?;
        self.response(init).await?;
        self.send(json!({ "method": "initialized" })).await?;
        let id = self.request("thread/start", json!({})).await?;
        self.response(id).await?["thread"]["id"]
            .as_str()
            .filter(|id| !id.is_empty() && id.len() <= 128 && !id.chars().any(char::is_control))
            .map(str::to_owned)
            .ok_or(Error::Startup)
    }
}

fn encode_frame(value: &Value) -> Result<Vec<u8>, Error> {
    let mut bytes = serde_json::to_vec(value).map_err(|_| Error::Connection)?;
    if bytes.len() >= MAX_FRAME {
        return Err(Error::Connection);
    }
    bytes.push(b'\n');
    Ok(bytes)
}

async fn receive_frame(
    output: &mut (impl AsyncBufRead + Unpin),
    frame: &mut Vec<u8>,
) -> Result<Value, Error> {
    loop {
        let bytes = output.fill_buf().await.map_err(|_| Error::Connection)?;
        if bytes.is_empty() {
            return Err(Error::Connection);
        }
        let end = bytes.iter().position(|byte| *byte == b'\n');
        let consumed = end.map_or(bytes.len(), |index| index + 1);
        if frame.len() + consumed > MAX_FRAME {
            return Err(Error::Connection);
        }
        frame.extend_from_slice(&bytes[..consumed]);
        output.consume(consumed);
        if end.is_some() {
            let message = serde_json::from_slice(frame).map_err(|_| Error::Connection);
            frame.clear();
            return message;
        }
    }
}

struct Approval {
    id: Value,
    accepts: bool,
}

#[derive(Clone, Copy)]
enum PendingStart {
    Manual(u64),
    Automatic(u64),
}

impl PendingStart {
    fn request(self) -> u64 {
        match self {
            Self::Manual(request) | Self::Automatic(request) => request,
        }
    }
}

#[derive(Clone, Copy)]
enum TurnControl<'a> {
    Started(&'a str),
    Completed(&'a str),
    StartFailed,
    StartClosed,
    None,
}

impl<'a> TurnControl<'a> {
    fn resolve(
        signal: TurnSignal<'a>,
        pending: Option<PendingStart>,
        automatic: Option<&AutomaticStart>,
    ) -> Self {
        match (signal, pending) {
            (TurnSignal::Started(Some(turn)), Some(PendingStart::Manual(_))) => Self::Started(turn),
            (TurnSignal::Completed(turn), _) => Self::Completed(turn),
            (
                TurnSignal::Response {
                    request,
                    current_thread,
                    turn,
                },
                Some(start),
            ) if start.request() == request => {
                if matches!(start, PendingStart::Automatic(_))
                    && (!current_thread
                        || automatic.is_some_and(|start| start.completed_before_response(turn)))
                {
                    // An early completion may still substantiate a Receipt.
                    // It cannot open a target for approvals or interrupts.
                    Self::StartClosed
                } else if let Some(turn) = turn.filter(|_| current_thread) {
                    Self::Started(turn)
                } else {
                    Self::StartFailed
                }
            }
            _ => Self::None,
        }
    }
}

#[derive(Default)]
struct Interaction {
    starting: Option<PendingStart>,
    turn: Option<String>,
    approval: Option<Approval>,
    file_changes: BTreeMap<String, String>,
    interrupt_on_start: bool,
}

#[derive(Debug, PartialEq, Eq)]
enum InputAction<'a> {
    Continue,
    Exit,
    Prompt(&'a str),
}

impl Interaction {
    async fn frame<I: AsyncWrite + Unpin, O: AsyncBufRead + Unpin>(
        &mut self,
        connection: &mut Connection<I, O>,
        thread: &str,
        message: &Value,
        control: TurnControl<'_>,
        display: &mut impl Write,
    ) -> Result<(), Error> {
        let params = &message["params"];
        let current = params["threadId"].as_str() == Some(thread);
        let method = message["method"].as_str();
        if !matches!(control, TurnControl::None) {
            self.apply_turn_control(connection, thread, control, display)
                .await?;
        } else if method.is_some() && !message["id"].is_null() {
            if current
                && self.turn.as_deref() == params["turnId"].as_str()
                && self.turn.is_some()
                && self.approval.is_none()
                && let Some(subject) = self.approval_subject(message)
            {
                let accepts = match params["availableDecisions"].as_array() {
                    Some(decisions) => decisions.iter().any(|value| value == "accept"),
                    None => true,
                };
                writeln!(
                    display,
                    "\n{subject}\n/approve once, /deny, /interrupt, or /exit"
                )
                .map_err(Error::Console)?;
                self.approval = Some(Approval {
                    id: message["id"].clone(),
                    accepts,
                });
            } else {
                connection.reject_request(&message["id"]).await?;
            }
        } else if let Some(method) = method
            && current
        {
            match method {
                "item/started" if self.turn.as_deref() == params["turnId"].as_str() => {
                    let item = &params["item"];
                    if item["type"] == "fileChange"
                        && let Some(id) = item["id"].as_str()
                        && let Some(changes) = item["changes"].as_array()
                        && !changes.is_empty()
                        && self.file_changes.len() < 32
                    {
                        self.file_changes.insert(
                            id.to_owned(),
                            serde_json::to_string_pretty(changes).map_err(|_| Error::Connection)?,
                        );
                    }
                }
                "item/completed" if self.turn.as_deref() == params["turnId"].as_str() => {
                    if let Some(id) = params["item"]["id"].as_str() {
                        self.file_changes.remove(id);
                    }
                }
                "item/agentMessage/delta" if self.turn.as_deref() == params["turnId"].as_str() => {
                    if let Some(delta) = params["delta"].as_str() {
                        write!(display, "{}", terminal_text(delta)).map_err(Error::Console)?;
                    }
                }
                "serverRequest/resolved"
                    if self
                        .approval
                        .as_ref()
                        .is_some_and(|a| a.id == params["requestId"]) =>
                {
                    self.approval = None;
                }
                _ => {}
            }
        }
        display.flush().map_err(Error::Console)
    }

    async fn apply_turn_control<I: AsyncWrite + Unpin, O: AsyncBufRead + Unpin>(
        &mut self,
        connection: &mut Connection<I, O>,
        thread: &str,
        control: TurnControl<'_>,
        display: &mut impl Write,
    ) -> Result<(), Error> {
        match control {
            TurnControl::Started(turn) => {
                self.starting = None;
                self.turn = Some(turn.to_owned());
                if std::mem::take(&mut self.interrupt_on_start) {
                    self.interrupt(connection, thread).await?;
                }
            }
            TurnControl::Completed(turn) if self.turn.as_deref() == Some(turn) => {
                self.turn = None;
                self.approval = None;
                self.file_changes.clear();
                writeln!(display).map_err(Error::Console)?;
            }
            TurnControl::StartFailed => {
                self.starting = None;
                self.interrupt_on_start = false;
                writeln!(display, "Codex did not start the turn.").map_err(Error::Console)?;
            }
            TurnControl::StartClosed => {
                self.starting = None;
                self.interrupt_on_start = false;
            }
            TurnControl::Completed(_) | TurnControl::None => {}
        }
        Ok(())
    }

    async fn input<'a, I: AsyncWrite + Unpin, O: AsyncBufRead + Unpin>(
        &mut self,
        connection: &mut Connection<I, O>,
        thread: &str,
        line: &'a str,
        display: &mut impl Write,
    ) -> Result<InputAction<'a>, Error> {
        match line.trim() {
            "/exit" => return Ok(InputAction::Exit),
            "/interrupt" => self.interrupt(connection, thread).await?,
            decision @ ("/approve" | "/deny") => {
                if let Some(approval) = self.approval.take() {
                    let decision = if decision == "/approve" && approval.accepts {
                        "accept"
                    } else {
                        "decline"
                    };
                    connection
                        .send(json!({"id": approval.id, "result": {"decision": decision}}))
                        .await?;
                }
            }
            "" => {}
            command if command.starts_with('/') => {
                writeln!(display, "Use /approve, /deny, /interrupt, or /exit.")
                    .map_err(Error::Console)?;
            }
            _ if self.starting.is_some() || self.turn.is_some() => {
                writeln!(display, "A turn is active. Wait or use /interrupt.")
                    .map_err(Error::Console)?;
            }
            prompt => return Ok(InputAction::Prompt(prompt)),
        }
        display.flush().map_err(Error::Console)?;
        Ok(InputAction::Continue)
    }

    async fn interrupt<I: AsyncWrite + Unpin, O: AsyncBufRead + Unpin>(
        &mut self,
        connection: &mut Connection<I, O>,
        thread: &str,
    ) -> Result<(), Error> {
        if let Some(approval) = self.approval.take() {
            connection
                .send(json!({"id": approval.id, "result": {"decision": "cancel"}}))
                .await?;
        }
        if let Some(turn) = &self.turn {
            connection
                .request(
                    "turn/interrupt",
                    json!({"threadId": thread, "turnId": turn}),
                )
                .await?;
        } else if self.starting.is_some() {
            self.interrupt_on_start = true;
        }
        Ok(())
    }

    fn approval_subject(&self, message: &Value) -> Option<String> {
        let params = &message["params"];
        if !params["additionalPermissions"].is_null() {
            return None;
        }
        let reason = params["reason"]
            .as_str()
            .map(terminal_text)
            .unwrap_or_default();
        let subject = match message["method"].as_str()? {
            "item/commandExecution/requestApproval"
                if params["networkApprovalContext"].is_null() =>
            {
                let command = terminal_text(params["command"].as_str()?);
                let cwd = terminal_text(params["cwd"].as_str()?);
                format!("Allow command in {cwd}?\n{command}")
            }
            "item/commandExecution/requestApproval" => {
                let host = terminal_text(params["networkApprovalContext"]["host"].as_str()?);
                format!("Allow a connection to {host}?")
            }
            "item/fileChange/requestApproval" => {
                let changes = self.file_changes.get(params["itemId"].as_str()?)?;
                format!("Allow these file changes?\n{}", terminal_text(changes))
            }
            _ => return None,
        };
        Some(format!("{subject}\n{reason}"))
    }
}

fn terminal_text(text: &str) -> String {
    text.chars()
        .filter(|character| !character.is_control() || *character == '\n')
        .collect()
}

#[cfg(unix)]
pub(super) fn supervisor_invocation() -> Option<std::process::ExitCode> {
    use nix::{
        sys::signal::{Signal, killpg},
        unistd::{getpgrp, getpid},
    };
    use std::process::ExitCode;

    let mut args = std::env::args_os().skip(1);
    if args.next()?.as_os_str() != SUPERVISE || args.next().is_some() {
        return None;
    }
    let group = getpgrp();
    if group != getpid() {
        return Some(ExitCode::FAILURE);
    }
    // The parent gives the supervisor a socket as fd 2. It is separate
    // from provider stdin, which may be blocked on a large frame.
    let Ok(lifetime) = rustix::io::fcntl_dupfd_cloexec(io::stderr(), 3) else {
        return Some(ExitCode::FAILURE);
    };
    let lifetime = std::os::unix::net::UnixStream::from(lifetime);
    if lifetime.set_nonblocking(true).is_err() {
        return Some(ExitCode::FAILURE);
    }

    let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return Some(ExitCode::FAILURE);
    };
    runtime.block_on(async {
        let Ok(mut lifetime) = tokio::net::UnixStream::from_std(lifetime) else {
            return;
        };
        let selected = std::env::var_os(crate::owned_mcp::CODEX_IMAGE);
        let with_member_tools = selected.is_some();
        let mut command = Command::new(selected.unwrap_or_else(|| "codex".into()));
        command.env_remove(crate::owned_mcp::CODEX_IMAGE);
        command.args(["app-server", "--listen", "stdio://"]);
        if with_member_tools && crate::owned_mcp::configure_codex(&mut command).is_err() {
            return;
        }
        let Ok(mut provider) = command
            .stdin(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
        else {
            return;
        };
        if with_member_tools {
            let Some(pid) = provider.id() else {
                return;
            };
            if lifetime.write_u32(pid).await.is_err() {
                return;
            }
        }
        let Some(mut input) = provider.stdin.take() else {
            return;
        };
        let mut owner = tokio::io::stdin();
        let mut closed = [0];
        tokio::select! {
            _ = provider.wait() => {}
            _ = lifetime.read(&mut closed) => {
                // Give Codex a chance to clean up its own process groups.
                drop(input);
                let _ = timeout(SHUTDOWN / 2, provider.wait()).await;
            }
            _ = tokio::io::copy(&mut owner, &mut input) => {
                drop(input);
                let _ = timeout(SHUTDOWN / 2, provider.wait()).await;
            }
        }
    });
    // The group leader stays alive until this signal. Its process group
    // cannot be reassigned between provider exit and descendant cleanup.
    let _ = killpg(group, Signal::SIGKILL);
    Some(ExitCode::FAILURE)
}

pub(super) async fn run(
    json_output: bool,
    language: azami_i18n::Language,
    selection: azami_client::formation_entry::FormationEntryActor,
    target: Option<azami_plugin::TargetId>,
) -> Result<(), Error> {
    use std::io::IsTerminal as _;

    // JSON mode is the pre-prompt qualification entry. It exits before reading
    // the terminal and does not run a turn.
    if !json_output && !io::stdin().is_terminal() {
        return Err(Error::Terminal);
    }
    let mut random = [0_u8; 16];
    getrandom::fill(&mut random).map_err(|_| Error::Startup)?;
    let generation = hex::encode(random);

    let member_launch = if json_output {
        None
    } else {
        crate::owned_mcp::Launch::from_environment(selection, target)
            .await
            .map_err(|_| Error::OwnedWorker)?
    };
    #[cfg(target_os = "macos")]
    let _executable_pin = member_launch
        .as_ref()
        .and_then(|_| std::env::current_exe().ok())
        .and_then(|path| std::fs::File::open(path).ok());
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let automatic = io::stdout().is_terminal()
        && azami_client::suspend_aware_now().is_some()
        && member_launch
            .as_ref()
            .is_some_and(crate::owned_mcp::Launch::task_delivery_supported);
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    let automatic = false;
    #[cfg(unix)]
    let (mut command, lifetime) = {
        use std::os::{fd::OwnedFd, unix::net::UnixStream};

        let application = std::env::current_exe().map_err(Error::Launch)?;
        let (lifetime, peer) = UnixStream::pair().map_err(Error::Launch)?;
        lifetime.set_nonblocking(true).map_err(Error::Launch)?;
        let lifetime = tokio::net::UnixStream::from_std(lifetime).map_err(Error::Launch)?;
        let mut supervisor = Command::new(application);
        supervisor
            .arg(SUPERVISE)
            .process_group(0)
            .stderr(Stdio::from(OwnedFd::from(peer)));
        (supervisor, lifetime)
    };
    #[cfg(windows)]
    let mut command = {
        let executable = member_launch.as_ref().map_or(
            std::path::Path::new("codex"),
            crate::owned_mcp::Launch::executable,
        );
        let mut provider = Command::new(executable);
        provider
            .args(["app-server", "--listen", "stdio://"])
            .stderr(Stdio::null());
        provider
    };
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true);
    // This launch is local until the Worker can verify ownership. In
    // particular, do not let installed provider hooks report its thread as a
    // stock session in the caller's Herdr pane.
    for (key, _) in std::env::vars_os() {
        let uppercase = key.to_string_lossy().to_ascii_uppercase();
        if uppercase.starts_with("AZAMI_")
            || uppercase.starts_with("HERDR_")
            || uppercase == "CODEX_THREAD_ID"
            || uppercase == "CODEX_SESSION_ID"
        {
            command.env_remove(key);
        }
    }
    if let Some(launch) = &member_launch {
        launch.configure(&mut command);
        #[cfg(windows)]
        crate::owned_mcp::configure_codex(&mut command).map_err(Error::Launch)?;
    }
    let deadline = Instant::now() + STARTUP;
    #[cfg(unix)]
    let (mut child, input, output) = {
        let mut child = command.spawn().map_err(Error::Launch)?;
        let input = child.stdin.take().ok_or(Error::Connection)?;
        let output = child.stdout.take().ok_or(Error::Connection)?;
        (child, input, output)
    };
    #[cfg(windows)]
    let (child, input, output) = {
        use process_wrap::tokio::{CommandWrap, JobObject, KillOnDrop};
        let mut child = CommandWrap::from(command)
            .wrap(KillOnDrop)
            .wrap(JobObject)
            .spawn()
            .map_err(Error::Launch)?;
        let input = child.stdin().take().ok_or(Error::Connection)?;
        let output = child.stdout().take().ok_or(Error::Connection)?;
        (child, input, output)
    };
    let mut connection = Connection {
        input,
        output: BufReader::new(output),
        frame: Vec::new(),
        next_id: 0,
    };
    let result = async {
        #[cfg(unix)]
        let mut lifetime = lifetime;
        let mut worker = if let Some(launch) = &member_launch {
            let connection = timeout_at(deadline, async {
                #[cfg(unix)]
                let pid = lifetime.read_u32().await?;
                #[cfg(windows)]
                let pid = child.id().ok_or(io::ErrorKind::NotConnected)?;
                let stream = launch.register(&random, pid, automatic).await?;
                Ok::<_, io::Error>((stream, pid))
            })
            .await
            .map_err(|_| Error::OwnedWorker)?
            .map_err(|_| Error::OwnedWorker)?;
            Some(connection)
        } else {
            None
        };
        let thread = timeout_at(deadline, connection.start())
            .await
            .map_err(|_| Error::Startup)??;
        if let Some((worker, _)) = &mut worker {
            timeout_at(deadline, connection.verify_member_tools(&thread))
                .await
                .map_err(|_| Error::OwnedWorker)??;
            timeout_at(deadline, async {
                worker.write_u8(1).await?;
                crate::owned_mcp::acknowledged(worker).await
            })
            .await
            .map_err(|_| Error::OwnedWorker)?
            .map_err(|_| Error::OwnedWorker)?;
        }
        if !json_output {
            let mut output = io::stdout();
            let mode = if worker.is_some() {
                ""
            } else {
                " (local only)"
            };
            writeln!(
                output,
                "Codex conversation ready{mode}. Type a prompt or /exit."
            )
            .map_err(Error::Console)?;
            output.flush().map_err(Error::Console)?;
            if (cfg!(unix)
                || automatic
                || member_launch
                    .as_ref()
                    .is_some_and(crate::owned_mcp::Launch::message_delivery_supported))
                && let Some((stream, provider_pid)) = worker.take()
            {
                #[cfg(windows)]
                let _ = provider_pid;
                interact_with_worker(
                    &mut connection,
                    &thread,
                    &mut output,
                    stream,
                    language,
                    #[cfg(unix)]
                    (
                        member_launch.as_ref().expect("attached owner has a launch"),
                        &random,
                        provider_pid,
                        automatic,
                    ),
                )
                .await?;
                return Ok(thread);
            }
            interact(
                &mut connection,
                &thread,
                &mut output,
                worker_disconnected(worker.map(|(stream, _)| stream)),
                language,
            )
            .await?;
        }
        Ok::<_, Error>(thread)
    }
    .await;

    drop(connection);
    #[cfg(windows)]
    finish_windows_provider(child).await?;
    #[cfg(unix)]
    match timeout(SHUTDOWN, child.wait()).await {
        Ok(status) => {
            status.map_err(Error::Launch)?;
        }
        Err(_) => {
            if let Some(pid) = child.id().and_then(|id| i32::try_from(id).ok()) {
                let _ = nix::sys::signal::killpg(
                    nix::unistd::Pid::from_raw(pid),
                    nix::sys::signal::Signal::SIGKILL,
                );
            }
            child.kill().await.map_err(Error::Launch)?;
        }
    }
    let thread = result?;
    if json_output {
        writeln!(
            io::stdout().lock(),
            "{}",
            json!({"result": {"thread_id": thread, "launch_generation": generation}})
        )
        .map_err(Error::Console)?;
    }
    Ok(())
}

#[cfg(windows)]
async fn finish_windows_provider(
    mut child: Box<dyn process_wrap::tokio::ChildWrapper>,
) -> Result<(), Error> {
    match timeout(SHUTDOWN, child.wait()).await {
        Ok(status) => {
            status.map_err(Error::Launch)?;
        }
        Err(_) => Box::into_pin(child.kill()).await.map_err(Error::Launch)?,
    }
    Ok(())
}

async fn worker_disconnected(mut worker: Option<crate::owned_mcp::Stream>) {
    if let Some(worker) = &mut worker {
        let _ = worker.read(&mut [0]).await;
    } else {
        std::future::pending().await
    }
}

enum ConsoleEvent {
    Line(io::Result<String>),
    Closed,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    Key(crossterm::event::Event),
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    Echo(Vec<u8>),
}

enum ConsoleAction {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    Continue,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    Interrupt,
    Line(String),
    Closed,
}

enum ConsoleInput {
    Lines(mpsc::Receiver<io::Result<String>>),
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    Typing(typing::Console),
}

impl ConsoleInput {
    async fn receive(&mut self) -> ConsoleEvent {
        match self {
            Self::Lines(lines) => lines
                .recv()
                .await
                .map_or(ConsoleEvent::Closed, ConsoleEvent::Line),
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            Self::Typing(console) => console.receive().await,
        }
    }

    fn close(&mut self) {
        match self {
            Self::Lines(lines) => lines.close(),
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            Self::Typing(console) => console.close(),
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn terminal(&mut self) -> Option<&mut typing::Console> {
        match self {
            Self::Typing(console) => Some(console),
            Self::Lines(_) => None,
        }
    }

    fn busy(&self) -> bool {
        match self {
            Self::Lines(_) => false,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            Self::Typing(console) => console.busy(),
        }
    }

    fn has_pending_prompt(&self) -> bool {
        match self {
            Self::Lines(_) => false,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            Self::Typing(console) => console.has_pending_prompt(),
        }
    }
}

async fn interact<I: AsyncWrite + Unpin, O: AsyncBufRead + Unpin>(
    connection: &mut Connection<I, O>,
    thread: &str,
    display: &mut impl Write,
    disconnected: impl Future<Output = ()>,
    language: azami_i18n::Language,
) -> Result<(), Error> {
    let input = open_console_input(
        #[cfg(unix)]
        display,
        language,
    )?;
    interact_with_console(
        connection,
        thread,
        display,
        input,
        disconnected,
        None,
        azami_client::suspend_aware_now,
    )
    .await
}

fn open_console_input(
    #[cfg(unix)] display: &mut impl Write,
    language: azami_i18n::Language,
) -> Result<ConsoleInput, Error> {
    use std::io::BufRead as _;
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    use std::io::IsTerminal as _;

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let interactive_display = io::stdout().is_terminal();
    #[cfg(windows)]
    let interactive_display = false;

    let input = if interactive_display {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        {
            let console = typing::Console::open(language).map_err(Error::Console)?;
            console.status(display).map_err(Error::Console)?;
            ConsoleInput::Typing(console)
        }
        #[cfg(windows)]
        unreachable!("the Windows console still uses line input")
    } else {
        #[cfg(windows)]
        let _ = language;
        let (sender, input) = mpsc::channel(1);
        std::thread::Builder::new()
            .name("codex-terminal-input".into())
            .spawn(move || {
                for line in io::stdin().lock().lines() {
                    if sender.blocking_send(line).is_err() {
                        break;
                    }
                }
            })
            .map_err(Error::Console)?;
        ConsoleInput::Lines(input)
    };
    Ok(input)
}

#[cfg(all(test, windows))]
async fn interact_with_input<I: AsyncWrite + Unpin, O: AsyncBufRead + Unpin>(
    connection: &mut Connection<I, O>,
    thread: &str,
    display: &mut impl Write,
    input: mpsc::Receiver<io::Result<String>>,
    disconnected: impl Future<Output = ()>,
) -> Result<(), Error> {
    interact_with_deliveries(
        connection,
        thread,
        display,
        input,
        disconnected,
        None,
        azami_client::suspend_aware_now,
    )
    .await
}

#[derive(Debug, PartialEq, Eq)]
enum DeliveryOutcome {
    NotSubmitted,
    // A dropped or repeated permit is not evidence of non-submission.
    Ignored,
    Unknown,
    TurnStarted(String),
    MessageReceived,
}

struct AdmittedDelivery {
    id: String,
    task_id: String,
    message: Option<String>,
    // The original deadline on the host suspend-aware clock.
    expires: Duration,
    outcome: oneshot::Sender<DeliveryOutcome>,
}

enum DeliveryOffer {
    Ready(oneshot::Sender<bool>),
    Submit(AdmittedDelivery),
    CheckMessage(String, oneshot::Sender<bool>),
}

enum DeliveryOffers {
    Owner(mpsc::Receiver<DeliveryOffer>),
    #[cfg(test)]
    Fixture(mpsc::Receiver<AdmittedDelivery>),
}

async fn interact_with_worker<I: AsyncWrite + Unpin, O: AsyncBufRead + Unpin>(
    connection: &mut Connection<I, O>,
    thread: &str,
    display: &mut impl Write,
    stream: crate::owned_mcp::Stream,
    language: azami_i18n::Language,
    #[cfg(unix)] (launch, id, pid, tasks): (&crate::owned_mcp::Launch, &[u8; 16], u32, bool),
) -> Result<(), Error> {
    let (offers, deliveries) = mpsc::channel(1);
    let input = open_console_input(
        #[cfg(unix)]
        display,
        language,
    )?;
    interact_with_delivery_bridge(
        connection,
        thread,
        display,
        input,
        #[cfg(windows)]
        async {
            let _ = relay_worker_delivery(stream, offers).await;
        },
        #[cfg(unix)]
        async {
            let mut stream = stream;
            loop {
                let _ = relay_worker_delivery(stream, offers.clone()).await;
                stream = launch.reattach(id, pid, tasks).await;
            }
        },
        deliveries,
        azami_client::suspend_aware_now,
    )
    .await
}

async fn interact_with_delivery_bridge<I: AsyncWrite + Unpin, O: AsyncBufRead + Unpin>(
    connection: &mut Connection<I, O>,
    thread: &str,
    display: &mut impl Write,
    input: ConsoleInput,
    bridge: impl Future<Output = ()>,
    deliveries: mpsc::Receiver<DeliveryOffer>,
    suspend_now: impl Fn() -> Option<Duration>,
) -> Result<(), Error> {
    // The foreground select polls the bridge before each input attempt,
    // including an immediate write in the same poll that accepted Submit.
    interact_with_console(
        connection,
        thread,
        display,
        input,
        bridge,
        Some(DeliveryOffers::Owner(deliveries)),
        suspend_now,
    )
    .await
}

async fn relay_worker_delivery(
    mut stream: crate::owned_mcp::Stream,
    offers: mpsc::Sender<DeliveryOffer>,
) -> io::Result<()> {
    use crate::owned_worker::{
        OwnedDeliveryOutcome as WireOutcome, OwnedDeliveryReply as Reply,
        OwnedDeliveryRequest as Request, read_delivery_frame, write_delivery_frame,
    };

    loop {
        let response = match read_delivery_frame::<Request>(&mut stream).await? {
            Request::CheckMessage { reference } => {
                let (reply, received) = oneshot::channel();
                offers
                    .send(DeliveryOffer::CheckMessage(reference, reply))
                    .await
                    .map_err(io::Error::other)?;
                Reply::Outcome {
                    outcome: if owner_reply(&mut stream, received).await? {
                        WireOutcome::MessageReceived
                    } else {
                        WireOutcome::Unknown
                    },
                }
            }
            Request::Ready { task_id: _ } => {
                let (send, response) = oneshot::channel();
                offers
                    .send(DeliveryOffer::Ready(send))
                    .await
                    .map_err(io::Error::other)?;
                Reply::Ready {
                    idle: owner_reply(&mut stream, response).await?,
                }
            }
            Request::Submit {
                admission_event_id,
                task_id,
                expires,
            } => {
                let (outcome, response) = oneshot::channel();
                offers
                    .send(DeliveryOffer::Submit(AdmittedDelivery {
                        id: admission_event_id,
                        task_id,
                        message: None,
                        expires,
                        outcome,
                    }))
                    .await
                    .map_err(io::Error::other)?;
                let outcome = match owner_reply(&mut stream, response).await? {
                    DeliveryOutcome::NotSubmitted => WireOutcome::NotSubmitted,
                    DeliveryOutcome::Ignored => WireOutcome::Ignored,
                    DeliveryOutcome::Unknown => WireOutcome::Unknown,
                    DeliveryOutcome::TurnStarted(turn_id) => WireOutcome::TurnStarted { turn_id },
                    DeliveryOutcome::MessageReceived => WireOutcome::MessageReceived,
                };
                Reply::Outcome { outcome }
            }
            Request::SubmitMessage {
                reference,
                body_bytes,
                expires,
            } => {
                let length = usize::from(body_bytes);
                if reference.is_empty()
                    || length == 0
                    || length > crate::owned_worker::MESSAGE_INPUT_LIMIT
                {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                let mut body = vec![0; length];
                timeout(SHUTDOWN, stream.read_exact(&mut body))
                    .await
                    .map_err(io::Error::other)??;
                let body = String::from_utf8(body).map_err(io::Error::other)?;
                if azami_message::DeliveryFrame::reference(&body) != Some(reference.as_str()) {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                let (outcome, response) = oneshot::channel();
                offers
                    .send(DeliveryOffer::Submit(AdmittedDelivery {
                        id: reference,
                        task_id: String::new(),
                        message: Some(body),
                        expires,
                        outcome,
                    }))
                    .await
                    .map_err(io::Error::other)?;
                let outcome = match owner_reply(&mut stream, response).await? {
                    DeliveryOutcome::TurnStarted(_) | DeliveryOutcome::MessageReceived => {
                        WireOutcome::MessageReceived
                    }
                    DeliveryOutcome::NotSubmitted => WireOutcome::NotSubmitted,
                    DeliveryOutcome::Ignored | DeliveryOutcome::Unknown => WireOutcome::Unknown,
                };
                Reply::Outcome { outcome }
            }
        };
        let started = matches!(
            &response,
            Reply::Outcome {
                outcome: WireOutcome::TurnStarted { .. }
            }
        );
        write_delivery_frame(&mut stream, &response).await?;
        if started && stream.read_u8().await? > 1 {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
}

async fn owner_reply<T>(
    stream: &mut crate::owned_mcp::Stream,
    outcome: oneshot::Receiver<T>,
) -> io::Result<T> {
    let mut unexpected = [0];
    tokio::select! {
        biased;
        _ = stream.read(&mut unexpected) => Err(io::ErrorKind::BrokenPipe.into()),
        outcome = outcome => outcome.map_err(io::Error::other),
    }
}

struct TurnWrite {
    admitted: Option<AdmittedDelivery>,
    request: u64,
    frame: Vec<u8>,
    expected_turn: Option<String>,
    offset: usize,
    deadline: Instant,
}

impl TurnWrite {
    fn manual<I: AsyncWrite + Unpin, O: AsyncBufRead + Unpin>(
        connection: &mut Connection<I, O>,
        thread: &str,
        prompt: &str,
    ) -> Result<Self, Error> {
        let (request, frame) = connection.turn_frame(thread, prompt)?;
        Ok(Self {
            admitted: None,
            request,
            frame,
            expected_turn: None,
            offset: 0,
            deadline: Instant::now() + SHUTDOWN,
        })
    }

    fn is_automatic(&self) -> bool {
        self.admitted.is_some()
    }

    fn expired(&self, suspend_now: &impl Fn() -> Option<Duration>) -> bool {
        Instant::now() >= self.deadline
            || self
                .admitted
                .as_ref()
                .is_some_and(|admitted| suspend_now().is_none_or(|now| now >= admitted.expires))
    }

    fn finish(self, outcome: DeliveryOutcome) {
        if let Some(admitted) = self.admitted {
            let _ = admitted.outcome.send(outcome);
        }
    }

    fn abandoned(self) {
        let outcome = if self.offset == 0 {
            DeliveryOutcome::NotSubmitted
        } else {
            DeliveryOutcome::Unknown
        };
        self.finish(outcome);
    }
}

#[derive(Clone, Copy)]
enum TurnSignal<'a> {
    Response {
        request: u64,
        current_thread: bool,
        turn: Option<&'a str>,
    },
    Started(Option<&'a str>),
    Completed(&'a str),
    Other,
}

impl<'a> TurnSignal<'a> {
    fn parse(thread: &str, message: &'a Value) -> Self {
        let turn_id = |value: &'a Value| value["turn"]["id"].as_str().filter(|id| !id.is_empty());
        let params = &message["params"];
        match message["method"].as_str() {
            None if message["method"].is_null() => {
                let Some(request) = message["id"].as_u64() else {
                    return Self::Other;
                };
                let response = &message["result"];
                let response_thread = &response["threadId"];
                Self::Response {
                    request,
                    current_thread: response_thread.is_null()
                        || response_thread.as_str() == Some(thread),
                    turn: turn_id(response),
                }
            }
            Some(method) if message["id"].is_null() && params["threadId"] == thread => match method
            {
                "turn/started" => Self::Started(turn_id(params)),
                "turn/completed" => turn_id(params).map_or(Self::Other, Self::Completed),
                _ => Self::Other,
            },
            _ => Self::Other,
        }
    }
}

struct AutomaticStart {
    request: u64,
    notice: Option<String>,
    completed: bool,
    approval: Option<Value>,
}

impl AutomaticStart {
    fn observe(&mut self, signal: TurnSignal<'_>) {
        match signal {
            TurnSignal::Started(Some(turn)) if self.notice.is_none() => {
                self.notice = Some(turn.to_owned());
            }
            TurnSignal::Completed(turn) if self.notice.as_deref() == Some(turn) => {
                self.completed = true;
            }
            _ => {}
        }
    }

    fn completed_before_response(&self, turn: Option<&str>) -> bool {
        self.completed && self.notice.as_deref() == turn
    }
}

struct SteerEvidence {
    outcome: oneshot::Sender<DeliveryOutcome>,
    request: u64,
    turn: String,
    reference: String,
    deadline: Instant,
    acknowledged: bool,
    consumed: bool,
}

impl SteerEvidence {
    fn observe(&mut self, thread: &str, message: &Value) -> Option<DeliveryOutcome> {
        if Instant::now() >= self.deadline {
            return Some(DeliveryOutcome::Unknown);
        }
        if message["id"].as_u64() == Some(self.request) && message["method"].is_null() {
            if azami_worker::codex_steer_refusal(Some(message), &self.turn).is_some() {
                return Some(DeliveryOutcome::NotSubmitted);
            }
            if message["result"]["turnId"].as_str() != Some(&self.turn) {
                return Some(DeliveryOutcome::Unknown);
            }
            self.acknowledged = true;
        }
        if consumed_message(thread, &self.reference, message) == Some(self.turn.as_str()) {
            self.consumed = true;
        }
        (self.acknowledged && self.consumed).then_some(DeliveryOutcome::MessageReceived)
    }
}

fn consumed_message<'a>(thread: &str, reference: &str, message: &'a Value) -> Option<&'a str> {
    let params = &message["params"];
    (matches!(
        message["method"].as_str(),
        Some("item/started" | "item/completed")
    ) && params["threadId"].as_str() == Some(thread)
        && params["item"]["type"] == "userMessage"
        && params["item"]["content"].as_array().is_some_and(|parts| {
            parts.iter().any(|part| {
                part["type"] == "text"
                    && part["text"].as_str().is_some_and(|text| {
                        azami_message::DeliveryFrame::reference(text) == Some(reference)
                    })
            })
        }))
    .then(|| params["turnId"].as_str())
    .flatten()
}

struct StartEvidence {
    outcome: oneshot::Sender<DeliveryOutcome>,
    request: u64,
    deadline: Instant,
    response: Option<String>,
    notification: Option<String>,
    message_reference: Option<String>,
    consumed_turn: Option<String>,
}

fn remember_owned_message(confirmed: &mut VecDeque<String>, reference: String) {
    if confirmed.len() >= 64 {
        confirmed.pop_front();
    }
    confirmed.push_back(reference);
}

fn turn_start_params(thread: &str, prompt: &str) -> Value {
    json!({
        "threadId": thread,
        "input": [{"type": "text", "text": prompt}]
    })
}

impl StartEvidence {
    fn observe(
        &mut self,
        signal: TurnSignal<'_>,
        thread: &str,
        message: &Value,
    ) -> Option<DeliveryOutcome> {
        if Instant::now() >= self.deadline {
            return Some(DeliveryOutcome::Unknown);
        }
        if let Some(reference) = &self.message_reference
            && let Some(turn) = consumed_message(thread, reference, message)
        {
            self.consumed_turn = Some(turn.to_owned());
        }
        let (slot, turn) = match signal {
            TurnSignal::Response {
                request,
                current_thread,
                turn,
            } if request == self.request => {
                if !current_thread {
                    return Some(DeliveryOutcome::Unknown);
                }
                (&mut self.response, turn)
            }
            TurnSignal::Started(turn) => (&mut self.notification, turn),
            _ => return self.confirm(),
        };
        let Some(id) = turn else {
            return Some(DeliveryOutcome::Unknown);
        };
        if slot.as_deref().is_some_and(|previous| previous != id) {
            return Some(DeliveryOutcome::Unknown);
        }
        *slot = Some(id.to_owned());
        self.confirm()
    }

    fn confirm(&self) -> Option<DeliveryOutcome> {
        let (response, notification) = (self.response.as_ref()?, self.notification.as_ref()?);
        if self.message_reference.is_some() && self.consumed_turn.as_ref() != Some(response) {
            return None;
        }
        Some(if response == notification {
            DeliveryOutcome::TurnStarted(response.clone())
        } else {
            DeliveryOutcome::Unknown
        })
    }
}

async fn delivery_offer(deliveries: &mut Option<DeliveryOffers>) -> DeliveryOffer {
    let offer = match deliveries.as_mut() {
        Some(DeliveryOffers::Owner(receiver)) => receiver.recv().await,
        #[cfg(test)]
        Some(DeliveryOffers::Fixture(receiver)) => receiver.recv().await.map(DeliveryOffer::Submit),
        _ => None,
    };
    if let Some(offer) = offer {
        return offer;
    }
    *deliveries = None;
    std::future::pending().await
}

async fn write_turn(
    input: &mut (impl AsyncWrite + Unpin),
    write: Option<&TurnWrite>,
    suspend_now: &impl Fn() -> Option<Duration>,
) -> Option<io::Result<usize>> {
    let Some(write) = write else {
        return std::future::pending().await;
    };
    timeout_at(
        write.deadline,
        std::future::poll_fn(|context| {
            if write.expired(suspend_now)
                || (write.offset == 0
                    && write
                        .admitted
                        .as_ref()
                        .is_some_and(|admitted| admitted.outcome.is_closed()))
            {
                return std::task::Poll::Ready(None);
            }
            Pin::new(&mut *input)
                .poll_write(context, &write.frame[write.offset..])
                .map(Some)
        }),
    )
    .await
    .unwrap_or(None)
}

async fn evidence_deadline(evidence: Option<&StartEvidence>) {
    match evidence {
        Some(evidence) => tokio::time::sleep_until(evidence.deadline).await,
        None => std::future::pending().await,
    }
}

#[cfg(test)]
async fn interact_with_deliveries<I: AsyncWrite + Unpin, O: AsyncBufRead + Unpin>(
    connection: &mut Connection<I, O>,
    thread: &str,
    display: &mut impl Write,
    input: mpsc::Receiver<io::Result<String>>,
    disconnected: impl Future<Output = ()>,
    deliveries: Option<DeliveryOffers>,
    suspend_now: impl Fn() -> Option<Duration>,
) -> Result<(), Error> {
    interact_with_console(
        connection,
        thread,
        display,
        ConsoleInput::Lines(input),
        disconnected,
        deliveries,
        suspend_now,
    )
    .await
}

async fn interact_with_console<I: AsyncWrite + Unpin, O: AsyncBufRead + Unpin>(
    connection: &mut Connection<I, O>,
    thread: &str,
    display: &mut impl Write,
    mut input: ConsoleInput,
    disconnected: impl Future<Output = ()>,
    mut deliveries: Option<DeliveryOffers>,
    suspend_now: impl Fn() -> Option<Duration>,
) -> Result<(), Error> {
    tokio::pin!(disconnected);
    let mut state = Interaction::default();
    let mut admissions = BTreeMap::<String, Duration>::new();
    let mut write: Option<TurnWrite> = None;
    let mut evidence: Option<StartEvidence> = None;
    let mut automatic: Option<AutomaticStart> = None;
    let mut steering: Option<SteerEvidence> = None;
    let mut confirmed_messages = VecDeque::new();
    // Provider IDs can arrive late for as long as this connection is open.
    let mut started_turns = BTreeMap::<String, u64>::new();
    let mut deferred_lines = VecDeque::new();
    let result = loop {
        if write.as_ref().is_some_and(|pending| {
            pending.offset == 0
                && pending.expected_turn.as_ref().is_some_and(|turn| {
                    state.turn.as_ref() != Some(turn) || state.approval.is_some()
                })
        }) && let Some(pending) = write.take()
        {
            pending.abandoned();
        }
        // A partial JSON line owns stdin until it is finished or the
        // connection closes. Interactive writes must never enter that line.
        let partial = write.as_ref().is_some_and(|write| write.offset != 0);
        // A line read from a pipe precedes the pipe's following line or EOF.
        let writing_piped_prompt = matches!(input, ConsoleInput::Lines(_))
            && write.as_ref().is_some_and(|write| !write.is_automatic());
        let can_send_prompt = write.is_none()
            && state.starting.is_none()
            && state.turn.is_none()
            && state.approval.is_none()
            && input.has_pending_prompt();
        tokio::select! {
            biased;
            () = &mut disconnected => break Err(Error::OwnedWorker),
            event = async {
                if !partial && let Some(line) = deferred_lines.pop_front() {
                    return ConsoleEvent::Line(Ok(line));
                }
                input.receive().await
            }, if !writing_piped_prompt => {
                #[cfg(any(target_os = "linux", target_os = "macos"))]
                if let ConsoleEvent::Echo(ref bytes) = event {
                    if let Err(error) = display.write_all(bytes).and_then(|()| display.flush()) {
                        break Err(Error::Console(error));
                    }
                    continue;
                }
                if !partial && write.as_ref().is_some_and(TurnWrite::is_automatic)
                    && let Some(write) = write.take()
                {
                    write.abandoned();
                    #[cfg(any(target_os = "linux", target_os = "macos"))]
                    if let Some(console) = input.terminal() {
                        console.task_waiting(display).await.map_err(Error::Console)?;
                    }
                }
                let action = match event {
                    ConsoleEvent::Closed => ConsoleAction::Closed,
                    ConsoleEvent::Line(Ok(line)) => ConsoleAction::Line(line),
                    ConsoleEvent::Line(Err(error)) => break Err(Error::Console(error)),
                    #[cfg(any(target_os = "linux", target_os = "macos"))]
                    ConsoleEvent::Key(event) => match &mut input {
                        ConsoleInput::Typing(console) => match console.key(event, display).await {
                            Ok(action) => action,
                            Err(error) => break Err(Error::Console(error)),
                        },
                        ConsoleInput::Lines(_) => unreachable!("key events come from the terminal"),
                    },
                    #[cfg(any(target_os = "linux", target_os = "macos"))]
                    ConsoleEvent::Echo(_) => unreachable!("terminal echo was handled above"),
                };
                if partial {
                    match action {
                        ConsoleAction::Closed => break Ok(()),
                        #[cfg(any(target_os = "linux", target_os = "macos"))]
                        ConsoleAction::Interrupt => break Ok(()),
                        #[cfg(any(target_os = "linux", target_os = "macos"))]
                        ConsoleAction::Continue => {}
                        ConsoleAction::Line(line) if matches!(line.trim(), "/exit" | "/interrupt") => break Ok(()),
                        ConsoleAction::Line(line) => deferred_lines.push_back(line),
                    }
                    continue;
                }
                match action {
                    ConsoleAction::Closed => break Ok(()),
                    #[cfg(any(target_os = "linux", target_os = "macos"))]
                    ConsoleAction::Continue => {}
                    #[cfg(any(target_os = "linux", target_os = "macos"))]
                    ConsoleAction::Interrupt => {
                        write = None;
                        state.interrupt(connection, thread).await?;
                    }
                    ConsoleAction::Line(line) => {
                        #[cfg(any(target_os = "linux", target_os = "macos"))]
                        if let Some(console) = input.terminal()
                            && (write.is_some() || state.starting.is_some() || state.turn.is_some()
                                || state.approval.is_some())
                            && !line.trim().is_empty() && !line.trim_start().starts_with('/')
                        {
                            console.keep_prompt(line);
                            console.status(display).map_err(Error::Console)?;
                            continue;
                        }
                        if line.trim() == "/interrupt" {
                            write = None;
                        }
                        match state.input(connection, thread, &line, display).await? {
                            InputAction::Exit => break Ok(()),
                            InputAction::Prompt(prompt) => {
                                write = Some(TurnWrite::manual(connection, thread, prompt)?);
                            }
                            InputAction::Continue => {}
                        }
                        #[cfg(any(target_os = "linux", target_os = "macos"))]
                        if let Some(console) = input.terminal() {
                            console.status(display).map_err(Error::Console)?;
                        }
                    }
                }
            }
            signal = tokio::signal::ctrl_c() => {
                if partial {
                    break signal.map_err(Error::Console);
                }
                if let Some(write) = write.take() {
                    write.abandoned();
                }
                signal.map_err(Error::Console)?;
                if state.starting.is_none() && state.turn.is_none() {
                    if let Some(evidence) = evidence.take() {
                        let _ = evidence.outcome.send(DeliveryOutcome::Unknown);
                    }
                    return Ok(());
                }
                state.interrupt(connection, thread).await?;
            }
            () = std::future::ready(()), if can_send_prompt => {
                #[cfg(any(target_os = "linux", target_os = "macos"))]
                if let Some(console) = input.terminal()
                    && let Some(prompt) = console.take_prompt()
                {
                    write = Some(TurnWrite::manual(connection, thread, prompt.trim())?);
                    console.status(display).map_err(Error::Console)?;
                }
            }
            () = async {
                match &steering {
                    Some(steer) => tokio::time::sleep_until(steer.deadline).await,
                    None => std::future::pending().await,
                }
            } => {
                if let Some(steer) = steering.take() {
                    let _ = steer.outcome.send(DeliveryOutcome::Unknown);
                }
            }
            () = evidence_deadline(evidence.as_ref()) => {
                let expired = evidence.take().expect("only a live correlation has a deadline");
                let _ = expired.outcome.send(DeliveryOutcome::Unknown);
            }
            message = async {
                if partial {
                    // Check for an EOF while waiting to finish stdin. Leave
                    // any incoming frame buffered until the write is over.
                    return match connection.output.fill_buf().await {
                        Ok(bytes) if !bytes.is_empty() => std::future::pending().await,
                        _ => Err(Error::Connection),
                    };
                }
                receive_frame(&mut connection.output, &mut connection.frame).await
            } => {
                let message = match message {
                    Ok(message) => message,
                    Err(error) => {
                        if let Some(write) = write.take() {
                            write.abandoned();
                        }
                        if let Some(evidence) = evidence.take() {
                            let _ = evidence.outcome.send(DeliveryOutcome::Unknown);
                        }
                        return Err(error);
                    }
                };
                let provider_request = message["method"].is_string() && !message["id"].is_null();
                if provider_request && write.as_ref().is_some_and(TurnWrite::is_automatic)
                    && let Some(write) = write.take()
                {
                    write.abandoned();
                }
                if let Some(outcome) = steering.as_mut().and_then(|steer| steer.observe(thread, &message))
                    && let Some(steer) = steering.take()
                {
                    if matches!(outcome, DeliveryOutcome::MessageReceived) {
                        remember_owned_message(&mut confirmed_messages, steer.reference);
                    }
                    let _ = steer.outcome.send(outcome);
                }
                let signal = TurnSignal::parse(thread, &message);
                let auto_request = automatic.as_ref().map(|start| start.request);
                let auto_start_pending = matches!(state.starting, Some(PendingStart::Automatic(request)) if auto_request == Some(request));
                if let TurnSignal::Response { request, current_thread: true, turn: Some(turn) } = signal
                    && auto_request == Some(request)
                {
                    started_turns.entry(turn.to_owned()).or_insert(request);
                }
                let started = match signal {
                    TurnSignal::Started(turn) => turn,
                    _ => None,
                };
                let start_owner = started.and_then(|turn| started_turns.get(turn).copied());
                let prior_start = start_owner.is_some_and(|request| {
                    state.starting.is_some_and(|starting| starting.request() != request)
                });
                if auto_start_pending && !prior_start
                    && let Some(automatic) = &mut automatic
                {
                    automatic.observe(signal);
                }
                let outcome = evidence.as_mut().and_then(|evidence| {
                    if start_owner.is_some_and(|owner| owner != evidence.request)
                        || (state.starting.is_some_and(|starting| starting.request() != evidence.request)
                            && started.zip(evidence.response.as_deref()).is_some_and(|(start, expected)| start != expected))
                    {
                        return None;
                    }
                    evidence.observe(signal, thread, &message)
                });
                if let Some(outcome) = outcome
                    && let Some(confirmed) = evidence.take()
                {
                    if matches!(outcome, DeliveryOutcome::TurnStarted(_))
                        && let Some(reference) = confirmed.message_reference
                    {
                        remember_owned_message(&mut confirmed_messages, reference);
                    }
                    let _ = confirmed.outcome.send(outcome);
                }
                if auto_start_pending && provider_request && message["params"]["threadId"] == thread
                    && let Some(automatic) = &mut automatic && automatic.approval.is_none()
                {
                    automatic.approval = Some(message);
                    continue;
                }

                let mut rendered = Vec::new();
                #[cfg(any(target_os = "linux", target_os = "macos"))]
                let typing = input.terminal().is_some_and(|console| console.typing());
                #[cfg(windows)]
                let typing = false;
                let mut output: &mut dyn Write = if typing { &mut rendered } else { display };
                if !(prior_start || (auto_start_pending && matches!(signal, TurnSignal::Started(_)))) {
                    let control = TurnControl::resolve(signal, state.starting, automatic.as_ref());
                    if let TurnControl::Started(turn) = control && let Some(start) = state.starting {
                        started_turns.entry(turn.to_owned()).or_insert(start.request());
                    }
                    state.frame(connection, thread, &message, control, &mut output).await?;
                    if auto_start_pending
                        && matches!(control, TurnControl::Started(_) | TurnControl::StartFailed | TurnControl::StartClosed)
                        && let Some(approval) = automatic.as_mut().and_then(|start| start.approval.take())
                    {
                        state.frame(connection, thread, &approval, TurnControl::None, &mut output).await?;
                    }
                }
                #[cfg(any(target_os = "linux", target_os = "macos"))]
                if !rendered.is_empty() && let Some(console) = input.terminal() {
                    console.notice(display, &rendered).await.map_err(Error::Console)?;
                }
            }
            offer = delivery_offer(&mut deliveries), if !partial => {
                let idle = write.is_none() && evidence.is_none() && steering.is_none() && state.starting.is_none()
                    && state.turn.is_none() && state.approval.is_none() && !input.busy();
                let admitted = match offer {
                    DeliveryOffer::CheckMessage(reference, reply) => {
                        let _ = reply.send(confirmed_messages.contains(&reference));
                        continue;
                    }
                    DeliveryOffer::Ready(reply) => {
                        let _ = reply.send(idle);
                        #[cfg(any(target_os = "linux", target_os = "macos"))]
                        if !idle && let Some(console) = input.terminal() {
                            console.task_waiting(display).await.map_err(Error::Console)?;
                        }
                        continue;
                    }
                    DeliveryOffer::Submit(admitted) => admitted,
                };
                // Sample the local timer first so a pause between clock
                // readings can only shorten the writing budget.
                let now = Instant::now();
                let Some(clock) = suspend_now() else {
                    let _ = admitted.outcome.send(DeliveryOutcome::Ignored);
                    continue;
                };
                admissions.retain(|_, expires| *expires > clock);
                let Some(deadline) = now.checked_add(admitted.expires.saturating_sub(clock)) else {
                    let _ = admitted.outcome.send(DeliveryOutcome::Ignored);
                    continue;
                };
                if admitted.expires <= clock || admissions.contains_key(&admitted.id) {
                    // Ignoring an expired/repeated offer makes no statement
                    // about an earlier submission under this admission.
                    let _ = admitted.outcome.send(DeliveryOutcome::Ignored);
                    continue;
                }
                admissions.insert(admitted.id.clone(), admitted.expires);
                if let Some(body) = &admitted.message {
                    if write.is_some() || evidence.is_some() || steering.is_some() || state.starting.is_some()
                        || state.approval.is_some() || (!idle && state.turn.is_none())
                    {
                        let _ = admitted.outcome.send(DeliveryOutcome::NotSubmitted);
                        continue;
                    }
                    let expected_turn = state.turn.clone();
                    let frame = match &expected_turn {
                        Some(turn) => connection.steer_frame(thread, turn, body),
                        None => connection.turn_frame(thread, body),
                    };
                    let Ok((request, frame)) = frame else {
                        let _ = admitted.outcome.send(DeliveryOutcome::NotSubmitted);
                        continue;
                    };
                    write = Some(TurnWrite { admitted: Some(admitted), request, frame, expected_turn, offset: 0, deadline });
                    continue;
                }
                if !idle {
                    let _ = admitted.outcome.send(DeliveryOutcome::NotSubmitted);
                    #[cfg(any(target_os = "linux", target_os = "macos"))]
                    if let Some(console) = input.terminal() {
                        console.task_waiting(display).await.map_err(Error::Console)?;
                    }
                    continue;
                }
                let prompt = format!(
                    "Read your assigned Task {} with {} and submit its Result with {}.",
                    admitted.task_id, azami_mcp::TASK_LIST, azami_mcp::TASK_RESULT
                );
                let Ok((request, frame)) = connection.turn_frame(thread, &prompt) else {
                    let _ = admitted.outcome.send(DeliveryOutcome::NotSubmitted);
                    continue;
                };
                write = Some(TurnWrite { admitted: Some(admitted), request, frame, expected_turn: None, offset: 0, deadline });
            }
            progress = write_turn(&mut connection.input, write.as_ref(), &suspend_now) => {
                let mut writing = write.take().expect("only a pending turn can write");
                match progress {
                    Some(Ok(count)) if count != 0 => {
                        writing.offset += count;
                        if writing.offset == writing.frame.len() {
                            let Some(admitted) = writing.admitted else {
                                state.starting = Some(PendingStart::Manual(writing.request));
                                continue;
                            };
                            if let Some(turn) = writing.expected_turn {
                                steering = Some(SteerEvidence {
                                    outcome: admitted.outcome,
                                    request: writing.request,
                                    turn,
                                    reference: admitted.id,
                                    deadline: Instant::now() + TURN_START_CORRELATION,
                                    acknowledged: false,
                                    consumed: false,
                                });
                                continue;
                            }
                            #[cfg(any(target_os = "linux", target_os = "macos"))]
                            if let Some(console) = input.terminal() && admitted.message.is_none() {
                                console.task_started(display).map_err(Error::Console)?;
                            }
                            state.starting = Some(PendingStart::Automatic(writing.request));
                            automatic = Some(AutomaticStart {
                                request: writing.request,
                                notice: None,
                                completed: false,
                                approval: None,
                            });
                            evidence = Some(StartEvidence {
                                message_reference: admitted.message.map(|_| admitted.id),
                                consumed_turn: None,
                                outcome: admitted.outcome,
                                request: writing.request,
                                deadline: Instant::now() + TURN_START_CORRELATION,
                                response: None,
                                notification: None,
                            });
                        } else if writing.expired(&suspend_now) {
                            writing.finish(DeliveryOutcome::Unknown);
                            return Err(Error::Connection);
                        } else {
                            write = Some(writing);
                        }
                    }
                    None if writing.offset == 0 && writing.is_automatic() => writing.abandoned(),
                    _ => {
                        writing.finish(DeliveryOutcome::Unknown);
                        return Err(Error::Connection);
                    }
                }
            }
        }
    };
    input.close();
    if let Some(write) = write {
        let partial = write.offset != 0;
        write.abandoned();
        if partial {
            return result;
        }
    }
    if let Some(evidence) = evidence {
        let _ = evidence.outcome.send(DeliveryOutcome::Unknown);
    }
    let _ = timeout(SHUTDOWN, state.interrupt(connection, thread)).await;
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{BufReader, duplex, split};

    #[test]
    fn owned_steer_requires_a_reply_and_consumption_on_the_original_turn() {
        let notification = |thread: &str, turn: &str, reference: &str| {
            json!({
                "method": "item/started",
                "params": {
                    "threadId": thread,
                    "turnId": turn,
                    "item": {
                        "type": "userMessage",
                        "content": [{"type":"text", "text":
                            azami_message::DeliveryFrame::append_reference("body", reference)}]
                    }
                }
            })
        };
        let reply = json!({"id": 4, "result": {"turnId": "turn"}});
        let consumed = notification("thread", "turn", "12345678");
        for (first, second) in [(&reply, &consumed), (&consumed, &reply)] {
            let mut evidence = SteerEvidence {
                outcome: oneshot::channel().0,
                request: 4,
                turn: "turn".into(),
                reference: "12345678".into(),
                deadline: Instant::now() + Duration::from_secs(1),
                acknowledged: false,
                consumed: false,
            };
            assert!(evidence.observe("thread", first).is_none());
            assert!(
                evidence
                    .observe("thread", &notification("other", "turn", "12345678"))
                    .is_none()
            );
            assert!(
                evidence
                    .observe("thread", &notification("thread", "other", "12345678"))
                    .is_none()
            );
            assert!(
                evidence
                    .observe("thread", &notification("thread", "turn", "different"))
                    .is_none()
            );
            assert!(matches!(
                evidence.observe("thread", second),
                Some(DeliveryOutcome::MessageReceived)
            ));
        }
    }

    struct ApprovalDisplay {
        bytes: Vec<u8>,
        ready: Option<oneshot::Sender<()>>,
    }

    impl Write for ApprovalDisplay {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.bytes.extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            if String::from_utf8_lossy(&self.bytes).contains("/approve once")
                && let Some(ready) = self.ready.take()
            {
                let _ = ready.send(());
            }
            Ok(())
        }
    }

    const THREAD: &str = "fixture-thread";

    async fn provider_frame(
        frames: &mut tokio::io::Lines<BufReader<tokio::io::ReadHalf<tokio::io::DuplexStream>>>,
    ) -> Value {
        let line = timeout(Duration::from_secs(1), frames.next_line())
            .await
            .expect("owner should write a frame before the fixture deadline")
            .unwrap()
            .unwrap();
        serde_json::from_str(&line).unwrap()
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn manual_prompt_reaches_codex_while_the_owner_reconnects_to_the_relay() {
        let (client, provider) = duplex(4096);
        let (output, input) = split(client);
        let (read, _provider_output) = split(provider);
        let mut frames = BufReader::new(read).lines();
        let mut connection = Connection {
            input,
            output: BufReader::new(output),
            frame: Vec::new(),
            next_id: 0,
        };
        let (owner, worker) = tokio::net::UnixStream::pair().unwrap();
        let (offers, deliveries) = mpsc::channel(1);
        let (relay_lost, reconnecting) = oneshot::channel();
        let (send, input) = mpsc::channel(1);
        let mut display = Vec::new();
        let (_, outcome) = timeout(Duration::from_secs(5), async {
            tokio::join!(
                async {
                    drop(worker);
                    reconnecting.await.unwrap();
                    send.send(Ok("manual after relay loss".into()))
                        .await
                        .unwrap();
                    let prompt = provider_frame(&mut frames).await;
                    assert_eq!(prompt["method"], "turn/start");
                    assert_eq!(prompt["params"]["threadId"], THREAD);
                    assert_eq!(
                        prompt["params"]["input"][0]["text"],
                        "manual after relay loss"
                    );
                    send.send(Ok("/exit".into())).await.unwrap();
                },
                interact_with_delivery_bridge(
                    &mut connection,
                    THREAD,
                    &mut display,
                    ConsoleInput::Lines(input),
                    async {
                        assert!(relay_worker_delivery(owner, offers).await.is_err());
                        relay_lost.send(()).unwrap();
                        std::future::pending().await
                    },
                    deliveries,
                    || None,
                ),
            )
        })
        .await
        .unwrap();
        outcome.unwrap();
    }

    fn offer(
        id: &str,
        expires: Duration,
    ) -> (
        AdmittedDelivery,
        tokio::sync::oneshot::Receiver<DeliveryOutcome>,
    ) {
        let (outcome, receive) = tokio::sync::oneshot::channel();
        (
            AdmittedDelivery {
                id: id.into(),
                task_id: "task:fixture".into(),
                message: None,
                expires,
                outcome,
            },
            receive,
        )
    }

    #[tokio::test(start_paused = true)]
    async fn retired_worker_cannot_start_an_unwritten_provider_frame() {
        let (client, mut provider) = duplex(4096);
        let (output, input) = split(client);
        let (polled, pending_write) = oneshot::channel();
        let ready = std::cell::Cell::new(false);
        let mut connection = Connection {
            input: BlockedInput {
                provider: input,
                bytes_left: 0,
                released: Some(&ready),
                polled: Some(polled),
            },
            output: BufReader::new(output),
            frame: Vec::new(),
            next_id: 0,
        };
        let (terminal, input) = mpsc::channel(1);
        let (offers, deliveries) = mpsc::channel(1);
        let mut display = Vec::new();
        let clock = Instant::now();
        let (result, ()) = tokio::join!(
            interact_with_deliveries(
                &mut connection,
                THREAD,
                &mut display,
                input,
                std::future::pending(),
                Some(DeliveryOffers::Owner(deliveries)),
                || Some(clock.elapsed()),
            ),
            async {
                let (old, result) = offer("retired-permit", Duration::from_secs(2));
                offers.send(DeliveryOffer::Submit(old)).await.unwrap();
                pending_write.await.unwrap();
                drop(result);
                ready.set(true);
                let (checked, received) = oneshot::channel();
                offers
                    .send(DeliveryOffer::CheckMessage(
                        "retired-permit".into(),
                        checked,
                    ))
                    .await
                    .unwrap();
                assert!(!received.await.unwrap());
                assert!(
                    timeout(Duration::from_millis(1), provider.read_u8())
                        .await
                        .is_err()
                );
                terminal.send(Ok("/exit".into())).await.unwrap();
            },
        );
        result.unwrap();
        drop(connection);
        let mut bytes = Vec::new();
        provider.read_to_end(&mut bytes).await.unwrap();
        assert!(bytes.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn lost_worker_reply_reconciles_the_original_message_without_more_provider_input() {
        let (client, provider) = duplex(4096);
        let (output, input) = split(client);
        let (read, mut provider) = split(provider);
        let mut frames = BufReader::new(read).lines();
        let mut connection = Connection {
            input,
            output: BufReader::new(output),
            frame: Vec::new(),
            next_id: 0,
        };
        let (terminal, input) = mpsc::channel(1);
        let (offers, deliveries) = mpsc::channel(1);
        let mut display = Vec::new();
        let clock = Instant::now();
        let reference = "12345678";
        let body = azami_message::DeliveryFrame::append_reference("original message", reference);
        let (result, ()) = tokio::join!(
            interact_with_deliveries(
                &mut connection,
                THREAD,
                &mut display,
                input,
                std::future::pending(),
                Some(DeliveryOffers::Owner(deliveries)),
                || Some(clock.elapsed()),
            ),
            async {
                let (mut old, result) = offer(reference, Duration::from_secs(4));
                old.message = Some(body.clone());
                offers.send(DeliveryOffer::Submit(old)).await.unwrap();
                let frame = provider_frame(&mut frames).await;
                assert_eq!(frame["method"], "turn/start");
                assert_eq!(frame["params"]["input"][0]["text"], body);
                drop(result);
                let check = async |id: &str| {
                    let (checked, received) = oneshot::channel();
                    offers
                        .send(DeliveryOffer::CheckMessage(id.into(), checked))
                        .await
                        .unwrap();
                    received.await.unwrap()
                };
                assert!(!check(reference).await);
                for event in [
                    json!({"id": frame["id"], "result": {"threadId": THREAD, "turn": {"id": "original-turn"}}}),
                    json!({"method": "turn/started", "params": {"threadId": THREAD, "turn": {"id": "original-turn"}}}),
                    json!({"method": "item/started", "params": {
                        "threadId": THREAD, "turnId": "original-turn",
                        "item": {"type": "userMessage", "content": [{"type": "text", "text": body}]}
                    }}),
                    json!({"method": "turn/completed", "params": {"threadId": THREAD, "turn": {"id": "original-turn"}}}),
                ] {
                    provider
                        .write_all(format!("{event}\n").as_bytes())
                        .await
                        .unwrap();
                }
                assert!(check(reference).await);
                assert!(!check("87654321").await);
                let (mut duplicate, refused) = offer(reference, Duration::from_secs(4));
                duplicate.message = Some(body.clone());
                offers.send(DeliveryOffer::Submit(duplicate)).await.unwrap();
                assert_eq!(refused.await.unwrap(), DeliveryOutcome::Ignored);
                terminal.send(Ok("/exit".into())).await.unwrap();
            },
        );
        result.unwrap();
        drop(connection);
        assert!(frames.next_line().await.unwrap().is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn verifies_the_registered_member_mcp_name_and_tools() {
        let (client, provider) = duplex(4096);
        let (output, input) = split(client);
        let (read, mut provider) = split(provider);
        let mut frames = BufReader::new(read).lines();
        let mut connection = Connection {
            input,
            output: BufReader::new(output),
            frame: Vec::new(),
            next_id: 0,
        };
        let (result, ()) = tokio::join!(connection.verify_member_tools(THREAD), async {
            let request = provider_frame(&mut frames).await;
            assert_eq!(request["method"], "mcpServerStatus/list");
            assert_eq!(
                request["params"]["serverName"],
                azami_mcp::MEMBER_SERVER_NAME
            );
            let response = json!({
                "id": request["id"], "result": {"data": [{
                    "name": azami_mcp::MEMBER_SERVER_NAME,
                    "tools": {(azami_mcp::TASK_LIST): {}, (azami_mcp::TASK_RESULT): {}}
                }]}
            });
            provider
                .write_all(format!("{response}\n").as_bytes())
                .await
                .unwrap();
        },);
        result.unwrap();
    }

    #[cfg(unix)]
    #[tokio::test(start_paused = true)]
    async fn known_lifetime_loss_during_admission_prevents_the_provider_write() {
        let (client, mut provider) = duplex(4096);
        let (output, input) = split(client);
        let mut connection = Connection {
            input,
            output: BufReader::new(output),
            frame: Vec::new(),
            next_id: 0,
        };
        let (_terminal, input) = mpsc::channel(1);
        let (offers, deliveries) = mpsc::channel(1);
        let (admitted, outcome) = offer("one-permit", Duration::from_secs(2));
        let mut display = Vec::new();
        let revoked = std::cell::Cell::new(false);
        let bridge = async {
            offers.send(DeliveryOffer::Submit(admitted)).await.unwrap();
            std::future::poll_fn(|_| {
                if revoked.get() {
                    std::task::Poll::Ready(())
                } else {
                    std::task::Poll::Pending
                }
            })
            .await;
        };
        let result = timeout(
            Duration::from_secs(6),
            interact_with_delivery_bridge(
                &mut connection,
                THREAD,
                &mut display,
                ConsoleInput::Lines(input),
                bridge,
                deliveries,
                || {
                    // The bridge learns about the revocation while the owner
                    // accepts the permit, before its first provider write.
                    revoked.set(true);
                    Some(Duration::ZERO)
                },
            ),
        )
        .await
        .unwrap();
        assert!(matches!(result, Err(Error::OwnedWorker)));
        drop(connection);
        let mut bytes = Vec::new();
        provider.read_to_end(&mut bytes).await.unwrap();
        assert!(
            bytes.is_empty(),
            "revocation allowed {} provider bytes",
            bytes.len()
        );
        assert_eq!(outcome.await.unwrap(), DeliveryOutcome::NotSubmitted);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn worker_lifetime_stream_starts_one_turn_and_waits_for_its_receipt_ack() {
        worker_delivery_round_trip(false).await;
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn worker_lifetime_stream_reports_an_early_completion_once_and_returns_to_idle() {
        worker_delivery_round_trip(true).await;
    }

    #[cfg(unix)]
    async fn worker_delivery_round_trip(completed_before_response: bool) {
        use crate::owned_worker::{
            OwnedDeliveryOutcome, OwnedDeliveryReply, OwnedDeliveryRequest, read_delivery_frame,
            write_delivery_frame,
        };
        let (owner_socket, mut worker) = tokio::net::UnixStream::pair().unwrap();
        let (client, provider) = duplex(4096);
        let (output, input) = split(client);
        let (read, mut provider) = split(provider);
        let mut frames = BufReader::new(read).lines();
        let mut connection = Connection {
            input,
            output: BufReader::new(output),
            frame: Vec::new(),
            next_id: 0,
        };
        let (terminal, input) = mpsc::channel(1);
        let (offers, deliveries) = mpsc::channel(1);
        let mut display = Vec::new();
        let clock = Instant::now();
        let (owner, ()) = timeout(Duration::from_secs(5), async {
            tokio::join!(
                interact_with_delivery_bridge(
                    &mut connection, THREAD, &mut display, ConsoleInput::Lines(input),
                    async { let _ = relay_worker_delivery(owner_socket, offers).await; },
                    deliveries, || Some(clock.elapsed()),
                ),
                async {
                    let ready = || OwnedDeliveryRequest::Ready { task_id: "task:fixture".into() };
                    let submit = || OwnedDeliveryRequest::Submit {
                        admission_event_id: "admission:fixture".into(),
                        task_id: "task:fixture".into(),
                        expires: Duration::from_secs(2),
                    };
                    write_delivery_frame(&mut worker, &ready()).await.unwrap();
                    assert!(matches!(
                        read_delivery_frame::<OwnedDeliveryReply>(&mut worker).await.unwrap(),
                        OwnedDeliveryReply::Ready { idle: true }
                    ));
                    write_delivery_frame(&mut worker, &submit()).await.unwrap();
                    let start = provider_frame(&mut frames).await;
                    assert_eq!(start["method"], "turn/start");
                    assert!(start["params"]["input"][0]["text"].as_str().unwrap().contains("task:fixture"));
                    let started = json!({"method":"turn/started","params":{"threadId":THREAD,"turn":{"id":"one-turn"}}});
                    let response = json!({"id":start["id"],"result":{"turn":{"id":"one-turn"}}});
                    let done = json!({"method":"turn/completed","params":{"threadId":THREAD,"turn":{"id":"one-turn"}}});
                    let events = if completed_before_response {
                        format!("{started}\n{done}\n{response}\n")
                    } else {
                        format!("{started}\n{response}\n")
                    };
                    provider.write_all(events.as_bytes()).await.unwrap();
                    assert!(matches!(
                        read_delivery_frame::<OwnedDeliveryReply>(&mut worker).await.unwrap(),
                        OwnedDeliveryReply::Outcome { outcome: OwnedDeliveryOutcome::TurnStarted { turn_id } }
                            if turn_id == "one-turn"
                    ));
                    assert!(timeout(Duration::from_millis(20), frames.next_line()).await.is_err());
                    worker.write_u8(1).await.unwrap();
                    write_delivery_frame(&mut worker, &ready()).await.unwrap();
                    assert!(matches!(
                        read_delivery_frame::<OwnedDeliveryReply>(&mut worker).await.unwrap(),
                        OwnedDeliveryReply::Ready { idle } if idle == completed_before_response
                    ));
                    if completed_before_response {
                        write_delivery_frame(&mut worker, &submit()).await.unwrap();
                        assert!(matches!(
                            read_delivery_frame::<OwnedDeliveryReply>(&mut worker).await.unwrap(),
                            OwnedDeliveryReply::Outcome { outcome: OwnedDeliveryOutcome::Ignored }
                        ));
                    } else {
                        provider.write_all(format!("{done}\n").as_bytes()).await.unwrap();
                    }
                    terminal.send(Ok("/exit".into())).await.unwrap();
                    drop(worker);
                },
            )
        }).await.unwrap();
        assert!(owner.is_ok() || matches!(owner, Err(Error::OwnedWorker)));
    }

    #[tokio::test(start_paused = true)]
    async fn automatic_start_correlates_in_both_orders_after_permit_expiry() {
        for response_first in [true, false] {
            let (client, provider) = duplex(4096);
            let (output, input) = split(client);
            let (read, mut write) = split(provider);
            let mut connection = Connection {
                input,
                output: BufReader::new(output),
                frame: Vec::new(),
                next_id: 0,
            };
            let mut frames = BufReader::new(read).lines();
            let (displayed, mut approval_displayed) = oneshot::channel();
            let mut display = ApprovalDisplay {
                bytes: Vec::new(),
                ready: Some(displayed),
            };
            let (terminal, input) = mpsc::channel(1);
            let (offers, deliveries) = mpsc::channel(1);
            let clock = Instant::now();
            let (owner, ()) = tokio::join!(
                async {
                    let thread = connection.start().await.unwrap();
                    assert_eq!(thread, THREAD);
                    interact_with_deliveries(
                        &mut connection,
                        &thread,
                        &mut display,
                        input,
                        std::future::pending(),
                        Some(DeliveryOffers::Fixture(deliveries)),
                        || Some(clock.elapsed()),
                    )
                    .await
                },
                async {
                    for (method, result) in [
                        ("initialize", json!({})),
                        ("initialized", Value::Null),
                        ("thread/start", json!({"thread": {"id": THREAD}})),
                    ] {
                        let setup = provider_frame(&mut frames).await;
                        assert_eq!(setup["method"], method);
                        if !result.is_null() {
                            let response = json!({"id": setup["id"], "result": result});
                            write
                                .write_all(format!("{response}\n").as_bytes())
                                .await
                                .unwrap();
                        }
                    }
                    let expires = Duration::from_secs(2);
                    let (admitted, mut outcome) = offer("one-permit", expires);
                    offers.send(admitted).await.unwrap();
                    let start = provider_frame(&mut frames).await;
                    assert_eq!(start["method"], "turn/start");
                    assert_eq!(start["params"]["threadId"], THREAD);
                    assert!(
                        start["params"]["input"][0]["text"]
                            .as_str()
                            .unwrap()
                            .contains("task:fixture")
                    );
                    let response =
                        json!({"id": start["id"], "result": {"turn": {"id": "one-turn"}}});
                    let started = json!({"method": "turn/started", "params": {"threadId": THREAD, "turn": {"id": "one-turn"}}});
                    let (first, second) = if response_first {
                        (response, started)
                    } else {
                        (started, response)
                    };
                    // The same attempt cannot be written twice while it is still live.
                    let (duplicate, refused) = offer("one-permit", expires);
                    offers.send(duplicate).await.unwrap();
                    assert_eq!(refused.await.unwrap(), DeliveryOutcome::Ignored);

                    let approval = json!({
                        "id": "approval", "method": "item/commandExecution/requestApproval",
                        "params": {"threadId": THREAD, "turnId": "one-turn", "command": "fixture", "cwd": "fixture"}
                    });
                    write
                        .write_all(format!("{approval}\n{first}\n").as_bytes())
                        .await
                        .unwrap();
                    if !response_first {
                        tokio::time::advance(expires).await;
                        assert!(matches!(
                            approval_displayed.try_recv(),
                            Err(oneshot::error::TryRecvError::Empty)
                        ));
                        assert!(matches!(
                            outcome.try_recv(),
                            Err(oneshot::error::TryRecvError::Empty)
                        ));
                        write
                            .write_all(format!("{second}\n{second}\n").as_bytes())
                            .await
                            .unwrap();
                    }
                    timeout(Duration::from_secs(1), approval_displayed)
                        .await
                        .unwrap()
                        .unwrap();
                    terminal.send(Ok("/deny".into())).await.unwrap();
                    let answer = provider_frame(&mut frames).await;
                    assert_eq!(
                        answer,
                        json!({"id": "approval", "result": {"decision": "decline"}})
                    );
                    let complete = json!({"method": "turn/completed", "params": {"threadId": THREAD, "turn": {"id": "one-turn"}}});
                    write
                        .write_all(format!("{complete}\n").as_bytes())
                        .await
                        .unwrap();
                    if response_first {
                        tokio::time::advance(expires).await;
                        assert!(matches!(
                            outcome.try_recv(),
                            Err(tokio::sync::oneshot::error::TryRecvError::Empty)
                        ));
                        write
                            .write_all(format!("{second}\n{second}\n").as_bytes())
                            .await
                            .unwrap();
                    }
                    assert_eq!(
                        outcome.await.unwrap(),
                        DeliveryOutcome::TurnStarted("one-turn".into())
                    );

                    let (duplicate, refused) = offer("one-permit", expires);
                    offers.send(duplicate).await.unwrap();
                    assert_eq!(refused.await.unwrap(), DeliveryOutcome::Ignored);
                    terminal.send(Ok("/exit".into())).await.unwrap();
                },
            );
            owner.unwrap();
            drop(connection);
            assert!(frames.next_line().await.unwrap().is_none());
        }
    }

    /// Lets a fixture observe the first attempt to write without granting
    /// delivery readiness. Any allowed bytes still go to the provider.
    struct BlockedInput<'a, W> {
        provider: W,
        bytes_left: usize,
        released: Option<&'a std::cell::Cell<bool>>,
        polled: Option<oneshot::Sender<()>>,
    }

    impl<W: AsyncWrite + Unpin> AsyncWrite for BlockedInput<'_, W> {
        fn poll_write(
            mut self: Pin<&mut Self>,
            context: &mut std::task::Context<'_>,
            bytes: &[u8],
        ) -> std::task::Poll<io::Result<usize>> {
            if let Some(polled) = self.polled.take() {
                let _ = polled.send(());
            }
            let released = self.released.is_some_and(std::cell::Cell::get);
            let len = if released {
                bytes.len()
            } else {
                self.bytes_left.min(bytes.len())
            };
            if len == 0 {
                return std::task::Poll::Pending;
            }
            let count =
                std::task::ready!(Pin::new(&mut self.provider).poll_write(context, &bytes[..len]))?;
            if !released {
                self.bytes_left -= count;
            }
            std::task::Poll::Ready(Ok(count))
        }

        fn poll_flush(
            mut self: Pin<&mut Self>,
            context: &mut std::task::Context<'_>,
        ) -> std::task::Poll<io::Result<()>> {
            Pin::new(&mut self.provider).poll_flush(context)
        }

        fn poll_shutdown(
            mut self: Pin<&mut Self>,
            context: &mut std::task::Context<'_>,
        ) -> std::task::Poll<io::Result<()>> {
            Pin::new(&mut self.provider).poll_shutdown(context)
        }
    }

    #[tokio::test(start_paused = true)]
    async fn ready_terminal_activity_eof_disconnect_and_expiry_block_the_first_write() {
        for event in [
            "terminal",
            "eof",
            "disconnect",
            "provider-eof",
            "expiry",
            "suspend",
        ] {
            let (client, mut provider) = duplex(4096);
            let (output, input) = split(client);
            let (polled, pending_write) = oneshot::channel();
            let released = std::cell::Cell::new(false);
            let mut connection = Connection {
                input: BlockedInput {
                    provider: input,
                    bytes_left: 0,
                    released: Some(&released),
                    polled: Some(polled),
                },
                output: BufReader::new(output),
                frame: Vec::new(),
                next_id: 0,
            };
            let mut display = Vec::new();
            let (terminal, input) = mpsc::channel(1);
            let (offers, deliveries) = mpsc::channel(1);
            let (disconnect, disconnected) = oneshot::channel::<()>();
            let clock = Instant::now();
            let suspended = std::cell::Cell::new(Duration::ZERO);
            let (result, ()) = tokio::join!(
                interact_with_deliveries(
                    &mut connection,
                    THREAD,
                    &mut display,
                    input,
                    async {
                        let _ = disconnected.await;
                    },
                    Some(DeliveryOffers::Fixture(deliveries)),
                    || Some(clock.elapsed() + suspended.get()),
                ),
                async {
                    let expires = Duration::from_secs(2);
                    let (admitted, outcome) = offer("one-permit", expires);
                    offers.send(admitted).await.unwrap();
                    timeout(Duration::from_secs(1), pending_write)
                        .await
                        .unwrap()
                        .unwrap();
                    // Grant provider readiness in the same poll as the
                    // event that must win over writing the first byte.
                    released.set(true);
                    match event {
                        "terminal" => {
                            terminal.send(Ok("/interrupt".into())).await.unwrap();
                            assert_eq!(outcome.await.unwrap(), DeliveryOutcome::NotSubmitted);
                            // A late copy is still consumed even though nothing was written.
                            let (duplicate, ignored) = offer("one-permit", expires);
                            offers.send(duplicate).await.unwrap();
                            assert_eq!(ignored.await.unwrap(), DeliveryOutcome::Ignored);
                        }
                        "eof" => {
                            drop(terminal);
                            assert_eq!(outcome.await.unwrap(), DeliveryOutcome::NotSubmitted);
                            return;
                        }
                        "disconnect" => {
                            disconnect.send(()).unwrap();
                            assert_eq!(outcome.await.unwrap(), DeliveryOutcome::NotSubmitted);
                            return;
                        }
                        "provider-eof" => {
                            provider.shutdown().await.unwrap();
                            assert_eq!(outcome.await.unwrap(), DeliveryOutcome::NotSubmitted);
                            return;
                        }
                        "expiry" => {
                            tokio::time::advance(expires).await;
                            assert_eq!(outcome.await.unwrap(), DeliveryOutcome::NotSubmitted);
                        }
                        "suspend" => {
                            suspended.set(expires);
                            // Wake the owner with a repeat. Its provider writer
                            // is still pending and the Tokio clock has not moved.
                            let (duplicate, ignored) = offer("one-permit", expires);
                            offers.send(duplicate).await.unwrap();
                            assert_eq!(ignored.await.unwrap(), DeliveryOutcome::Ignored);
                            assert_eq!(outcome.await.unwrap(), DeliveryOutcome::NotSubmitted);
                            assert!(clock.elapsed() < expires);
                        }
                        _ => unreachable!(),
                    }
                    terminal.send(Ok("/exit".into())).await.unwrap();
                    // Keep the Worker side up while the owner exits normally.
                    terminal.closed().await;
                    drop(disconnect);
                },
            );
            match event {
                "disconnect" => assert!(matches!(result, Err(Error::OwnedWorker))),
                "provider-eof" => assert!(matches!(result, Err(Error::Connection))),
                _ => result.unwrap(),
            }
            drop(connection);
            let mut bytes = Vec::new();
            provider.read_to_end(&mut bytes).await.unwrap();
            assert!(bytes.is_empty(), "{event}: provider got input");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn unresolved_approval_keeps_automatic_input_out_of_the_provider() {
        let (client, provider) = duplex(4096);
        let (output, input) = split(client);
        let (read, mut write) = split(provider);
        let mut connection = Connection {
            input,
            output: BufReader::new(output),
            frame: Vec::new(),
            next_id: 0,
        };
        let mut frames = BufReader::new(read).lines();
        let (ready, displayed) = oneshot::channel();
        let mut display = ApprovalDisplay {
            bytes: Vec::new(),
            ready: Some(ready),
        };
        let (terminal, input) = mpsc::channel(1);
        let (offers, deliveries) = mpsc::channel(1);
        let clock = Instant::now();
        let (result, ()) = tokio::join!(
            interact_with_deliveries(
                &mut connection,
                THREAD,
                &mut display,
                input,
                std::future::pending(),
                Some(DeliveryOffers::Fixture(deliveries)),
                || Some(clock.elapsed()),
            ),
            async {
                terminal.send(Ok("manual prompt".into())).await.unwrap();
                let start = provider_frame(&mut frames).await;
                let response =
                    json!({"id": start["id"], "result": {"turn": {"id": "manual-turn"}}});
                let approval = json!({
                    "id": "approval", "method": "item/commandExecution/requestApproval",
                    "params": {"threadId": THREAD, "turnId": "manual-turn", "command": "fixture", "cwd": "fixture"}
                });
                write
                    .write_all(format!("{response}\n{approval}\n").as_bytes())
                    .await
                    .unwrap();
                timeout(Duration::from_secs(1), displayed)
                    .await
                    .unwrap()
                    .unwrap();
                let (admitted, outcome) = offer("one-permit", Duration::from_secs(2));
                offers.send(admitted).await.unwrap();
                assert_eq!(outcome.await.unwrap(), DeliveryOutcome::NotSubmitted);
                terminal.send(Ok("/deny".into())).await.unwrap();
                assert_eq!(
                    provider_frame(&mut frames).await,
                    json!({"id": "approval", "result": {"decision": "decline"}})
                );
                let complete = json!({"method": "turn/completed", "params": {"threadId": THREAD, "turn": {"id": "manual-turn"}}});
                write
                    .write_all(format!("{complete}\n").as_bytes())
                    .await
                    .unwrap();
                let (duplicate, ignored) = offer("one-permit", Duration::from_secs(2));
                offers.send(duplicate).await.unwrap();
                assert_eq!(ignored.await.unwrap(), DeliveryOutcome::Ignored);
                terminal.send(Ok("/exit".into())).await.unwrap();
            },
        );
        result.unwrap();
        drop(connection);
        assert!(frames.next_line().await.unwrap().is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn a_partial_provider_frame_closes_the_connection_with_an_unknown_outcome() {
        let (client, mut provider) = duplex(4096);
        let (output, input) = split(client);
        let (polled, pending_write) = oneshot::channel();
        let mut connection = Connection {
            input: BlockedInput {
                provider: input,
                bytes_left: 6,
                released: None,
                polled: Some(polled),
            },
            output: BufReader::new(output),
            frame: Vec::new(),
            next_id: 0,
        };
        let mut display = Vec::new();
        let (_terminal, input) = mpsc::channel(1);
        let (offers, deliveries) = mpsc::channel(1);
        let clock = Instant::now();
        let (result, ()) = tokio::join!(
            interact_with_deliveries(
                &mut connection,
                THREAD,
                &mut display,
                input,
                std::future::pending(),
                Some(DeliveryOffers::Fixture(deliveries)),
                || Some(clock.elapsed()),
            ),
            async {
                let expires = Duration::from_secs(2);
                let (admitted, outcome) = offer("one-permit", expires);
                offers.send(admitted).await.unwrap();
                timeout(Duration::from_secs(1), pending_write)
                    .await
                    .unwrap()
                    .unwrap();
                tokio::time::advance(expires).await;
                assert_eq!(outcome.await.unwrap(), DeliveryOutcome::Unknown);
            },
        );
        assert!(matches!(result, Err(Error::Connection)));
        // The same owner shutdown path drops the stdio connection on error.
        drop(connection);
        let mut bytes = Vec::new();
        provider.read_to_end(&mut bytes).await.unwrap();
        assert_eq!(bytes, b"{\"id\":");
        assert!(!bytes.contains(&b'\n'));
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test(start_paused = true)]
    async fn entering_typing_mode_wins_over_provider_write_readiness() {
        use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};

        let (client, provider) = duplex(4096);
        let (output, input) = split(client);
        let (read, _write) = split(provider);
        let (polled, pending_write) = oneshot::channel();
        let released = std::cell::Cell::new(false);
        let mut connection = Connection {
            input: BlockedInput {
                provider: input,
                bytes_left: 0,
                released: Some(&released),
                polled: Some(polled),
            },
            output: BufReader::new(output),
            frame: Vec::new(),
            next_id: 0,
        };
        let mut frames = BufReader::new(read).lines();
        let (console, terminal) = typing::Console::fixture(azami_i18n::Language::Japanese);
        let (offers, deliveries) = mpsc::channel(1);
        let clock = Instant::now();
        let mut display = Vec::new();
        let (result, ()) = tokio::join!(
            interact_with_console(
                &mut connection,
                THREAD,
                &mut display,
                ConsoleInput::Typing(console),
                std::future::pending(),
                Some(DeliveryOffers::Fixture(deliveries)),
                || Some(clock.elapsed()),
            ),
            async {
                let expires = Duration::from_secs(2);
                let (admitted, outcome) = offer("first", expires);
                offers.send(admitted).await.unwrap();
                timeout(Duration::from_secs(1), pending_write)
                    .await
                    .unwrap()
                    .unwrap();
                released.set(true);
                terminal
                    .send(Ok(Event::Key(KeyEvent::new(
                        KeyCode::Enter,
                        KeyModifiers::NONE,
                    ))))
                    .await
                    .unwrap();
                assert_eq!(outcome.await.unwrap(), DeliveryOutcome::NotSubmitted);
                let (admitted, outcome) = offer("while-typing", expires);
                offers.send(admitted).await.unwrap();
                assert_eq!(outcome.await.unwrap(), DeliveryOutcome::NotSubmitted);
                terminal
                    .send(Ok(Event::Paste("first\nsecond".into())))
                    .await
                    .unwrap();
                terminal
                    .send(Ok(Event::Key(KeyEvent::new(
                        KeyCode::Enter,
                        KeyModifiers::NONE,
                    ))))
                    .await
                    .unwrap();
                let frame = provider_frame(&mut frames).await;
                assert_eq!(frame["method"], "turn/start");
                assert_eq!(frame["params"]["input"][0]["text"], "first\nsecond");
                drop(terminal);
            }
        );
        assert!(result.is_ok());
        drop(connection);
        assert!(frames.next_line().await.unwrap().is_none());
        let display = String::from_utf8(display).unwrap();
        assert!(display.contains("入力中 | Enter で送信"));
        assert!(display.contains("待機中の Task あり"));
        let waiting = display
            .lines()
            .find(|line| *line == "待機中の Task あり")
            .unwrap();
        println!("{waiting}");
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test]
    async fn typing_preserves_the_longest_draft_the_console_accepts() {
        use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};

        let (mut console, _events) = typing::Console::fixture(azami_i18n::Language::English);
        let mut display = Vec::new();
        let limit = if cfg!(target_os = "linux") {
            4095
        } else {
            1023
        };
        let payload = "x".repeat(limit);
        console
            .key(Event::Paste(format!("{payload}too long")), &mut display)
            .await
            .unwrap();
        console
            .key(Event::Paste(payload.clone()), &mut display)
            .await
            .unwrap();
        let submitted = console
            .key(
                Event::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
                &mut display,
            )
            .await
            .unwrap();
        assert!(matches!(submitted, ConsoleAction::Line(actual) if actual == payload));
        assert!(
            String::from_utf8(display)
                .unwrap()
                .contains("Input is too long")
        );
    }

    #[tokio::test(start_paused = true)]
    async fn late_automatic_start_does_not_steal_the_next_manual_turn() {
        let (client, provider) = duplex(4096);
        let (output, input) = split(client);
        let (read, mut provider) = split(provider);
        let mut connection = Connection {
            input,
            output: BufReader::new(output),
            frame: Vec::new(),
            next_id: 0,
        };
        let mut frames = BufReader::new(read).lines();
        let (ready, displayed) = oneshot::channel();
        let mut display = ApprovalDisplay {
            bytes: Vec::new(),
            ready: Some(ready),
        };
        let (terminal, input) = mpsc::channel(1);
        let (offers, deliveries) = mpsc::channel(1);
        let clock = Instant::now();
        let (result, ()) = tokio::join!(
            interact_with_deliveries(
                &mut connection,
                THREAD,
                &mut display,
                input,
                std::future::pending(),
                Some(DeliveryOffers::Fixture(deliveries)),
                || Some(clock.elapsed()),
            ),
            async {
                let (permit, outcome) = offer("automatic-permit", Duration::from_secs(2));
                offers.send(permit).await.unwrap();
                let automatic = provider_frame(&mut frames).await;
                let response =
                    json!({"id": automatic["id"], "result": {"turn": {"id": "automatic"}}});
                let completed = json!({"method": "turn/completed", "params": {"threadId": THREAD, "turn": {"id": "automatic"}}});
                provider
                    .write_all(format!("{response}\n{completed}\n").as_bytes())
                    .await
                    .unwrap();
                // A second offer is handled after the pending provider frames.
                let (duplicate, ignored) = offer("automatic-permit", Duration::from_secs(2));
                offers.send(duplicate).await.unwrap();
                assert_eq!(ignored.await.unwrap(), DeliveryOutcome::Ignored);
                terminal.send(Ok("manual prompt".into())).await.unwrap();
                let manual = provider_frame(&mut frames).await;
                assert_eq!(manual["params"]["input"][0]["text"], "manual prompt");
                tokio::time::advance(TURN_START_CORRELATION).await;
                assert_eq!(outcome.await.unwrap(), DeliveryOutcome::Unknown);
                let stale = json!({"method": "turn/started", "params": {"threadId": THREAD, "turn": {"id": "automatic"}}});
                let response = json!({"id": manual["id"], "result": {"turn": {"id": "manual"}}});
                let message = json!({"method": "item/agentMessage/delta", "params": {"threadId": THREAD, "turnId": "manual", "delta": "manual text"}});
                let approval = json!({"id": "manual-approval", "method": "item/commandExecution/requestApproval",
                    "params": {"threadId": THREAD, "turnId": "manual", "command": "fixture", "cwd": "fixture"}});
                provider
                    .write_all(format!("{stale}\n{response}\n{message}\n{approval}\n").as_bytes())
                    .await
                    .unwrap();
                timeout(Duration::from_secs(1), displayed)
                    .await
                    .expect("manual approval should be displayed")
                    .unwrap();
                terminal.send(Ok("/deny".into())).await.unwrap();
                assert_eq!(
                    provider_frame(&mut frames).await,
                    json!({"id": "manual-approval", "result": {"decision": "decline"}})
                );
                terminal.send(Ok("/interrupt".into())).await.unwrap();
                let interrupt = provider_frame(&mut frames).await;
                assert_eq!(interrupt["method"], "turn/interrupt");
                assert_eq!(interrupt["params"]["turnId"], "manual");
                let completed = json!({"method": "turn/completed", "params": {"threadId": THREAD, "turn": {"id": "manual"}}});
                provider
                    .write_all(format!("{completed}\n").as_bytes())
                    .await
                    .unwrap();
                let (duplicate, ignored) = offer("automatic-permit", Duration::from_secs(2));
                offers.send(duplicate).await.unwrap();
                assert_eq!(ignored.await.unwrap(), DeliveryOutcome::Ignored);
                terminal.send(Ok("/exit".into())).await.unwrap();
            },
        );
        result.unwrap();
        assert!(
            String::from_utf8(display.bytes)
                .unwrap()
                .contains("manual text")
        );
        drop(connection);
        assert!(frames.next_line().await.unwrap().is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn matched_start_evidence_survives_a_terminal_flush_error() {
        struct FailSecondFlush(bool);

        impl Write for FailSecondFlush {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                Ok(bytes.len())
            }

            fn flush(&mut self) -> io::Result<()> {
                if std::mem::replace(&mut self.0, true) {
                    Err(io::ErrorKind::BrokenPipe.into())
                } else {
                    Ok(())
                }
            }
        }

        let (client, provider) = duplex(4096);
        let (output, input) = split(client);
        let (read, mut provider) = split(provider);
        let mut connection = Connection {
            input,
            output: BufReader::new(output),
            frame: Vec::new(),
            next_id: 0,
        };
        let mut frames = BufReader::new(read).lines();
        let (_terminal, input) = mpsc::channel(1);
        let (offers, deliveries) = mpsc::channel(1);
        let clock = Instant::now();
        let mut display = FailSecondFlush(false);
        let (result, outcome) = tokio::join!(
            interact_with_deliveries(
                &mut connection,
                THREAD,
                &mut display,
                input,
                std::future::pending(),
                Some(DeliveryOffers::Fixture(deliveries)),
                || Some(clock.elapsed()),
            ),
            async {
                let (permit, outcome) = offer("automatic-permit", Duration::from_secs(2));
                offers.send(permit).await.unwrap();
                let automatic = provider_frame(&mut frames).await;
                let response =
                    json!({"id": automatic["id"], "result": {"turn": {"id": "automatic"}}});
                let started = json!({"method": "turn/started", "params": {"threadId": THREAD, "turn": {"id": "automatic"}}});
                provider
                    .write_all(format!("{response}\n{started}\n").as_bytes())
                    .await
                    .unwrap();
                outcome.await
            },
        );
        assert!(
            matches!(result, Err(Error::Console(error)) if error.kind() == io::ErrorKind::BrokenPipe)
        );
        assert_eq!(
            outcome.unwrap(),
            DeliveryOutcome::TurnStarted("automatic".into())
        );
        drop(connection);
        assert!(frames.next_line().await.unwrap().is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn terminal_stop_beats_readiness_after_a_partial_provider_write() {
        for stop in [None, Some("/exit"), Some("/interrupt")] {
            let (client, mut provider) = duplex(4096);
            let (output, input) = split(client);
            let released = std::cell::Cell::new(false);
            let mut connection = Connection {
                input: BlockedInput {
                    provider: input,
                    bytes_left: 6,
                    released: Some(&released),
                    polled: None,
                },
                output: BufReader::new(output),
                frame: Vec::new(),
                next_id: 0,
            };
            let mut display = Vec::new();
            let (terminal, input) = mpsc::channel(1);
            let (offers, deliveries) = mpsc::channel(1);
            let clock = Instant::now();
            let (result, ()) = tokio::join!(
                interact_with_deliveries(
                    &mut connection,
                    THREAD,
                    &mut display,
                    input,
                    std::future::pending(),
                    Some(DeliveryOffers::Fixture(deliveries)),
                    || Some(clock.elapsed()),
                ),
                async {
                    let (permit, outcome) = offer("automatic-permit", Duration::from_secs(2));
                    offers.send(permit).await.unwrap();
                    let mut prefix = [0; 6];
                    timeout(Duration::from_secs(1), provider.read_exact(&mut prefix))
                        .await
                        .unwrap()
                        .unwrap();
                    assert_eq!(&prefix, b"{\"id\":");
                    released.set(true);
                    if let Some(stop) = stop {
                        terminal.send(Ok(stop.into())).await.unwrap();
                    }
                    drop(terminal);
                    // Wake the owner with provider output when stdin becomes writable.
                    provider.write_all(b"x").await.unwrap();
                    assert_eq!(outcome.await.unwrap(), DeliveryOutcome::Unknown);
                },
            );
            result.unwrap();
            drop(connection);
            let mut remaining = Vec::new();
            provider.read_to_end(&mut remaining).await.unwrap();
            assert!(
                remaining.is_empty(),
                "{stop:?} finished the partial frame: {remaining:?}"
            );
        }
    }

    struct ExpireOnWrite<'a, W> {
        provider: W,
        clock: &'a std::cell::Cell<Duration>,
    }

    impl<W: AsyncWrite + Unpin> AsyncWrite for ExpireOnWrite<'_, W> {
        fn poll_write(
            mut self: Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
            bytes: &[u8],
        ) -> std::task::Poll<io::Result<usize>> {
            let written = std::task::ready!(Pin::new(&mut self.provider).poll_write(cx, bytes))?;
            if written != 0 {
                self.clock.set(Duration::from_secs(2));
            }
            std::task::Poll::Ready(Ok(written))
        }

        fn poll_flush(
            mut self: Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
        ) -> std::task::Poll<io::Result<()>> {
            Pin::new(&mut self.provider).poll_flush(cx)
        }

        fn poll_shutdown(
            mut self: Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
        ) -> std::task::Poll<io::Result<()>> {
            Pin::new(&mut self.provider).poll_shutdown(cx)
        }
    }

    #[tokio::test(start_paused = true)]
    async fn expiry_on_the_final_write_keeps_the_turn_and_its_evidence() {
        let (client, provider) = duplex(4096);
        let (output, input) = split(client);
        let (read, mut provider) = split(provider);
        let clock = std::cell::Cell::new(Duration::ZERO);
        let mut connection = Connection {
            input: ExpireOnWrite {
                provider: input,
                clock: &clock,
            },
            output: BufReader::new(output),
            frame: Vec::new(),
            next_id: 0,
        };
        let mut frames = BufReader::new(read).lines();
        let (ready, displayed) = oneshot::channel();
        let mut display = ApprovalDisplay {
            bytes: Vec::new(),
            ready: Some(ready),
        };
        let (terminal, input) = mpsc::channel(1);
        let (offers, deliveries) = mpsc::channel(1);
        let (result, ()) = tokio::join!(
            interact_with_deliveries(
                &mut connection,
                THREAD,
                &mut display,
                input,
                std::future::pending(),
                Some(DeliveryOffers::Fixture(deliveries)),
                || Some(clock.get())
            ),
            async {
                let (permit, outcome) = offer("final-write", Duration::from_secs(2));
                offers.send(permit).await.unwrap();
                let start = provider_frame(&mut frames).await;
                assert_eq!(start["method"], "turn/start");
                assert_eq!(clock.get(), Duration::from_secs(2));
                let response = json!({"id": start["id"], "result": {"turn": {"id": "automatic"}}});
                let started = json!({"method": "turn/started", "params": {"threadId": THREAD, "turn": {"id": "automatic"}}});
                let approval = json!({"id": "auto-approval", "method": "item/commandExecution/requestApproval",
                    "params": {"threadId": THREAD, "turnId": "automatic", "command": "fixture", "cwd": "fixture"}});
                provider
                    .write_all(format!("{response}\n{started}\n{approval}\n").as_bytes())
                    .await
                    .unwrap();
                assert_eq!(
                    outcome.await.unwrap(),
                    DeliveryOutcome::TurnStarted("automatic".into())
                );
                timeout(Duration::from_secs(1), displayed)
                    .await
                    .unwrap()
                    .unwrap();
                terminal.send(Ok("/deny".into())).await.unwrap();
                assert_eq!(
                    provider_frame(&mut frames).await,
                    json!({"id": "auto-approval", "result": {"decision": "decline"}})
                );
                let completed = json!({"method": "turn/completed", "params": {"threadId": THREAD, "turn": {"id": "automatic"}}});
                provider
                    .write_all(format!("{completed}\n").as_bytes())
                    .await
                    .unwrap();
                let (duplicate, ignored) = offer("final-write", Duration::from_secs(2));
                offers.send(duplicate).await.unwrap();
                assert_eq!(ignored.await.unwrap(), DeliveryOutcome::Ignored);
                terminal.send(Ok("/exit".into())).await.unwrap();
            },
        );
        result.unwrap();
        drop(connection);
        assert!(frames.next_line().await.unwrap().is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn an_unconfirmed_start_notification_cannot_receive_turn_controls() {
        let (client, provider) = duplex(4096);
        let (output, input) = split(client);
        let (read, mut provider) = split(provider);
        let mut connection = Connection {
            input,
            output: BufReader::new(output),
            frame: Vec::new(),
            next_id: 0,
        };
        let mut frames = BufReader::new(read).lines();
        let (ready, displayed) = oneshot::channel();
        let mut display = ApprovalDisplay {
            bytes: Vec::new(),
            ready: Some(ready),
        };
        let (terminal, input) = mpsc::channel(1);
        let (offers, deliveries) = mpsc::channel(1);
        let clock = Instant::now();
        let (result, ()) = tokio::join!(
            interact_with_deliveries(
                &mut connection,
                THREAD,
                &mut display,
                input,
                std::future::pending(),
                Some(DeliveryOffers::Fixture(deliveries)),
                || Some(clock.elapsed())
            ),
            async {
                let (permit, outcome) = offer("automatic-permit", Duration::from_secs(2));
                offers.send(permit).await.unwrap();
                let start = provider_frame(&mut frames).await;
                let stale = json!({"method": "turn/started", "params": {"threadId": THREAD, "turn": {"id": "stale"}}});
                provider
                    .write_all(format!("{stale}\n").as_bytes())
                    .await
                    .unwrap();
                let (duplicate, ignored) = offer("automatic-permit", Duration::from_secs(2));
                offers.send(duplicate).await.unwrap();
                assert_eq!(ignored.await.unwrap(), DeliveryOutcome::Ignored);
                terminal.send(Ok("/interrupt".into())).await.unwrap();
                let response = json!({"id": start["id"], "result": {"turn": {"id": "automatic"}}});
                let approval = json!({"id": "auto-approval", "method": "item/commandExecution/requestApproval",
                    "params": {"threadId": THREAD, "turnId": "automatic", "command": "fixture", "cwd": "fixture"}});
                provider
                    .write_all(format!("{response}\n{approval}\n").as_bytes())
                    .await
                    .unwrap();
                let interrupt = provider_frame(&mut frames).await;
                assert_eq!(interrupt["method"], "turn/interrupt");
                assert_eq!(interrupt["params"]["turnId"], "automatic");
                assert_eq!(outcome.await.unwrap(), DeliveryOutcome::Unknown);
                timeout(Duration::from_secs(1), displayed)
                    .await
                    .unwrap()
                    .unwrap();
                terminal.send(Ok("/deny".into())).await.unwrap();
                assert_eq!(
                    provider_frame(&mut frames).await,
                    json!({"id": "auto-approval", "result": {"decision": "decline"}})
                );
                let completed = json!({"method": "turn/completed", "params": {"threadId": THREAD, "turn": {"id": "automatic"}}});
                provider
                    .write_all(format!("{completed}\n").as_bytes())
                    .await
                    .unwrap();
                let (duplicate, ignored) = offer("automatic-permit", Duration::from_secs(2));
                offers.send(duplicate).await.unwrap();
                assert_eq!(ignored.await.unwrap(), DeliveryOutcome::Ignored);
                terminal.send(Ok("/exit".into())).await.unwrap();
            },
        );
        result.unwrap();
        drop(connection);
        assert!(frames.next_line().await.unwrap().is_none());
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    struct ConsoleDisplay<F> {
        bytes: Vec<u8>,
        on_flush: F,
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    impl<F: FnMut(&[u8])> Write for ConsoleDisplay<F> {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.bytes.extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            (self.on_flush)(&self.bytes);
            self.bytes.clear();
            Ok(())
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn console_key(
        code: crossterm::event::KeyCode,
        modifiers: crossterm::event::KeyModifiers,
    ) -> io::Result<crossterm::event::Event> {
        use crossterm::event::{Event, KeyEvent};
        Ok(Event::Key(KeyEvent::new(code, modifiers)))
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test(start_paused = true)]
    async fn completed_turn_does_not_release_a_prompt_when_cancel_or_disconnect_is_ready() {
        use crossterm::event::{Event, KeyCode, KeyModifiers};

        for disconnect in [false, true] {
            let (client, provider) = duplex(4096);
            let (output, input) = split(client);
            let (read, mut provider) = split(provider);
            let mut frames = BufReader::new(read).lines();
            let mut connection = Connection {
                input,
                output: BufReader::new(output),
                frame: Vec::new(),
                next_id: 0,
            };
            let (console, terminal) = typing::Console::fixture(azami_i18n::Language::English);
            let (pending, waiting) = oneshot::channel();
            let (disconnect_worker, disconnected) = oneshot::channel();
            let mut pending = Some(pending);
            let mut disconnect_worker = Some(disconnect_worker);
            let mut fired = false;
            let mut display = ConsoleDisplay {
                bytes: Vec::new(),
                on_flush: |bytes: &[u8]| {
                    if String::from_utf8_lossy(bytes).contains("Prompt waiting")
                        && let Some(pending) = pending.take()
                    {
                        pending.send(()).unwrap();
                    } else if pending.is_none() && bytes == b"\n" && !fired {
                        // Completion renders a newline before the owner
                        // polls any of its inputs again.
                        fired = true;
                        if disconnect {
                            disconnect_worker.take().unwrap().send(()).unwrap();
                        } else {
                            terminal
                                .try_send(console_key(KeyCode::Char('c'), KeyModifiers::CONTROL))
                                .unwrap();
                            terminal
                                .try_send(console_key(KeyCode::Char('d'), KeyModifiers::CONTROL))
                                .unwrap();
                        }
                    }
                },
            };
            let race = async {
                tokio::join!(
                    interact_with_console(
                        &mut connection,
                        THREAD,
                        &mut display,
                        ConsoleInput::Typing(console),
                        async {
                            let _ = disconnected.await;
                        },
                        None,
                        || None,
                    ),
                    async {
                        terminal
                            .send(Ok(Event::Paste("first".into())))
                            .await
                            .unwrap();
                        terminal
                            .send(console_key(KeyCode::Enter, KeyModifiers::NONE))
                            .await
                            .unwrap();
                        let start = provider_frame(&mut frames).await;
                        assert_eq!(start["method"], "turn/start");
                        let response =
                            json!({"id": start["id"], "result": {"turn": {"id": "first-turn"}}});
                        provider
                            .write_all(format!("{response}\n").as_bytes())
                            .await
                            .unwrap();
                        terminal
                            .send(Ok(Event::Paste("cancel this".into())))
                            .await
                            .unwrap();
                        terminal
                            .send(console_key(KeyCode::Enter, KeyModifiers::NONE))
                            .await
                            .unwrap();
                        timeout(Duration::from_secs(1), waiting)
                            .await
                            .unwrap()
                            .unwrap();
                        let completed = json!({"method": "turn/completed", "params": {"threadId": THREAD, "turn": {"id": "first-turn"}}});
                        provider
                            .write_all(format!("{completed}\n").as_bytes())
                            .await
                            .unwrap();
                    },
                )
            };
            let (result, ()) = timeout(Duration::from_secs(3), race)
                .await
                .expect("console must exit after cancellation or disconnect");
            assert!(fired, "the race is triggered during completion rendering");
            drop(connection);
            let next = frames.next_line().await.unwrap();
            assert_eq!(
                next, None,
                "unexpected provider frame (disconnect={disconnect})"
            );
            if disconnect {
                assert!(matches!(result, Err(Error::OwnedWorker)));
            } else {
                result.unwrap();
            }
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test(start_paused = true)]
    async fn lifetime_loss_stops_a_manual_prompt_after_its_first_blocked_write() {
        for (queued, prefix_len) in [(true, 0), (false, 0), (true, 6)] {
            let (client, mut provider) = duplex(4096);
            let (output, input) = split(client);
            let (polled, first_write) = oneshot::channel();
            let (disconnected, loss) = oneshot::channel();
            let released = std::cell::Cell::new(false);
            let mut connection = Connection {
                input: BlockedInput {
                    provider: input,
                    bytes_left: prefix_len,
                    released: Some(&released),
                    polled: Some(polled),
                },
                output: BufReader::new(output),
                frame: Vec::new(),
                next_id: 0,
            };
            let (mut console, keys) = typing::Console::fixture(azami_i18n::Language::English);
            let (lines, plain) = mpsc::channel(1);
            let input = if queued {
                console.keep_prompt("must not arrive".into());
                ConsoleInput::Typing(console)
            } else {
                lines.try_send(Ok("must not arrive".into())).unwrap();
                ConsoleInput::Lines(plain)
            };
            let mut display = Vec::new();
            let (result, ()) = tokio::join!(
                interact_with_console(
                    &mut connection,
                    THREAD,
                    &mut display,
                    input,
                    async {
                        loss.await.unwrap();
                    },
                    None,
                    || None,
                ),
                async {
                    timeout(Duration::from_secs(1), first_write)
                        .await
                        .unwrap()
                        .unwrap();
                    if prefix_len > 0 {
                        let mut prefix = [0; 6];
                        provider.read_exact(&mut prefix).await.unwrap();
                        assert_eq!(&prefix, b"{\"id\":");
                    }
                    disconnected.send(()).unwrap();
                    released.set(true);
                    tokio::task::yield_now().await;
                    drop((keys, lines));
                },
            );
            assert!(matches!(result, Err(Error::OwnedWorker)));
            drop(connection);
            let mut remaining = Vec::new();
            provider.read_to_end(&mut remaining).await.unwrap();
            assert!(
                remaining.is_empty(),
                "queued={queued}, prefix={prefix_len}: {} additional bytes",
                remaining.len()
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn late_manual_start_does_not_reopen_an_early_completed_automatic_turn() {
        let (client, provider) = duplex(4096);
        let (output, input) = split(client);
        let (read, mut provider) = split(provider);
        let mut frames = BufReader::new(read).lines();
        let mut connection = Connection {
            input,
            output: BufReader::new(output),
            frame: Vec::new(),
            next_id: 0,
        };
        let (terminal, input) = mpsc::channel(1);
        let (offers, deliveries) = mpsc::channel(1);
        let mut display = Vec::new();
        let (result, ()) = tokio::join!(
            interact_with_deliveries(
                &mut connection,
                THREAD,
                &mut display,
                input,
                std::future::pending(),
                Some(DeliveryOffers::Fixture(deliveries)),
                || Some(Duration::ZERO),
            ),
            async {
                let notification = |method, turn| json!({"method": method, "params": {"threadId": THREAD, "turn": {"id": turn}}});
                terminal
                    .send(Ok("first manual prompt".into()))
                    .await
                    .unwrap();
                let first = provider_frame(&mut frames).await;
                assert_eq!(first["method"], "turn/start");
                let old_reply =
                    json!({"id": first["id"], "result": {"turn": {"id": "old-manual"}}});
                let old_done = notification("turn/completed", "old-manual");
                provider
                    .write_all(format!("{old_reply}\n{old_done}\n").as_bytes())
                    .await
                    .unwrap();

                let (permit, outcome) = offer("after-manual", Duration::from_secs(2));
                offers.send(permit).await.unwrap();
                let start = provider_frame(&mut frames).await;
                assert_eq!(start["method"], "turn/start");
                let late = notification("turn/started", "old-manual");
                let started = notification("turn/started", "current-auto");
                let completed = notification("turn/completed", "current-auto");
                let response =
                    json!({"id": start["id"], "result": {"turn": {"id": "current-auto"}}});
                provider
                    .write_all(format!("{late}\n{started}\n{completed}\n{response}\n").as_bytes())
                    .await
                    .unwrap();
                let outcome = outcome.await.unwrap();
                terminal
                    .send(Ok("next manual prompt".into()))
                    .await
                    .unwrap();
                let next = provider_frame(&mut frames).await;
                assert_eq!(next["method"], "turn/start");
                assert_eq!(next["params"]["input"][0]["text"], "next manual prompt");
                assert_eq!(outcome, DeliveryOutcome::TurnStarted("current-auto".into()));
                terminal.send(Ok("/exit".into())).await.unwrap();
            },
        );
        result.unwrap();
        drop(connection);
        assert!(frames.next_line().await.unwrap().is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn automatic_turn_completed_before_response_is_not_reopened() {
        let (client, provider) = duplex(4096);
        let (output, input) = split(client);
        let (read, mut provider) = split(provider);
        let mut frames = BufReader::new(read).lines();
        let mut connection = Connection {
            input,
            output: BufReader::new(output),
            frame: Vec::new(),
            next_id: 0,
        };
        let (terminal, input) = mpsc::channel(1);
        let (offers, deliveries) = mpsc::channel(1);
        let mut display = Vec::new();
        let (result, ()) = tokio::join!(
            interact_with_deliveries(
                &mut connection,
                THREAD,
                &mut display,
                input,
                std::future::pending(),
                Some(DeliveryOffers::Fixture(deliveries)),
                || Some(Duration::ZERO),
            ),
            async {
                let (permit, receipt) = offer("completed-before-response", Duration::from_secs(2));
                offers.send(permit).await.unwrap();
                let start = provider_frame(&mut frames).await;
                assert_eq!(start["method"], "turn/start");
                let started = json!({"method": "turn/started", "params": {"threadId": THREAD, "turn": {"id": "auto"}}});
                let approval = json!({"id": "old-approval", "method": "item/commandExecution/requestApproval",
                    "params": {"threadId": THREAD, "turnId": "auto", "command": "fixture", "cwd": "fixture"}});
                let completed = json!({"method": "turn/completed", "params": {"threadId": THREAD, "turn": {"id": "auto"}}});
                let response = json!({"id": start["id"], "result": {"turn": {"id": "auto"}}});
                provider
                    .write_all(
                        format!("{started}\n{approval}\n{completed}\n{response}\n").as_bytes(),
                    )
                    .await
                    .unwrap();
                assert_eq!(
                    receipt.await.unwrap(),
                    DeliveryOutcome::TurnStarted("auto".into())
                );
                let (duplicate, outcome) =
                    offer("completed-before-response", Duration::from_secs(2));
                offers.send(duplicate).await.unwrap();
                assert_eq!(outcome.await.unwrap(), DeliveryOutcome::Ignored);
                terminal.send(Ok("/approve".into())).await.unwrap();
                terminal.send(Ok("/interrupt".into())).await.unwrap();
                terminal.send(Ok("next prompt".into())).await.unwrap();
                let rejected = provider_frame(&mut frames).await;
                assert_eq!(rejected["id"], "old-approval");
                assert_eq!(rejected["error"]["code"], -32601);
                let next = provider_frame(&mut frames).await;
                assert_eq!(next["method"], "turn/start");
                assert_eq!(next["params"]["input"][0]["text"], "next prompt");
                terminal.send(Ok("/exit".into())).await.unwrap();
            },
        );
        result.unwrap();
        drop(connection);
        assert!(frames.next_line().await.unwrap().is_none());
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test(start_paused = true)]
    async fn pending_prompt_survives_turn_controls_and_is_sent_once() {
        use crossterm::event::{Event, KeyCode, KeyModifiers};
        use tokio::sync::mpsc;

        let (client, provider) = duplex(4096);
        let (output, input) = split(client);
        let (read, mut provider) = split(provider);
        let mut frames = BufReader::new(read).lines();
        let mut connection = Connection {
            input,
            output: BufReader::new(output),
            frame: Vec::new(),
            next_id: 0,
        };
        let (console, terminal) = typing::Console::fixture(azami_i18n::Language::English);
        let (pending, waiting) = oneshot::channel();
        let mut pending = Some(pending);
        let mut display = ConsoleDisplay {
            bytes: Vec::new(),
            on_flush: |bytes: &[u8]| {
                if String::from_utf8_lossy(bytes).contains("Prompt waiting")
                    && let Some(pending) = pending.take()
                {
                    pending.send(()).unwrap();
                }
            },
        };
        let (offers, deliveries) = mpsc::channel(1);
        let type_line = |line: &'static str| {
            let terminal = terminal.clone();
            async move {
                terminal.send(Ok(Event::Paste(line.into()))).await.unwrap();
                terminal
                    .send(console_key(KeyCode::Enter, KeyModifiers::NONE))
                    .await
                    .unwrap();
            }
        };
        let (result, ()) = tokio::join!(
            interact_with_console(
                &mut connection,
                THREAD,
                &mut display,
                ConsoleInput::Typing(console),
                std::future::pending(),
                Some(DeliveryOffers::Fixture(deliveries)),
                || Some(Duration::ZERO),
            ),
            async {
                type_line("first").await;
                let start = provider_frame(&mut frames).await;
                let response = json!({"id": start["id"], "result": {"turn": {"id": "first"}}});
                provider
                    .write_all(format!("{response}\n").as_bytes())
                    .await
                    .unwrap();
                type_line("keep this prompt").await;
                timeout(Duration::from_secs(1), waiting)
                    .await
                    .unwrap()
                    .unwrap();
                let (attempt, outcome) = offer("while-prompt-waits", Duration::from_secs(2));
                offers.send(attempt).await.unwrap();
                assert_eq!(outcome.await.unwrap(), DeliveryOutcome::NotSubmitted);

                for (command, decision) in [
                    ("/deny", "decline"),
                    ("/approve", "accept"),
                    ("/interrupt", "cancel"),
                ] {
                    let approval = json!({"id": command, "method": "item/commandExecution/requestApproval",
                        "params": {"threadId": THREAD, "turnId": "first", "command": "fixture", "cwd": "fixture"}});
                    let (probe, seen) = offer(command, Duration::from_secs(2));
                    provider
                        .write_all(format!("{approval}\n").as_bytes())
                        .await
                        .unwrap();
                    // The owner polls provider frames before new delivery offers.
                    offers.send(probe).await.unwrap();
                    assert_eq!(seen.await.unwrap(), DeliveryOutcome::NotSubmitted);
                    type_line(command).await;
                    assert_eq!(
                        provider_frame(&mut frames).await,
                        json!({"id": command, "result": {"decision": decision}})
                    );
                }
                let interrupt = provider_frame(&mut frames).await;
                assert_eq!(interrupt["method"], "turn/interrupt");
                assert_eq!(interrupt["params"]["turnId"], "first");
                let completed = json!({"method": "turn/completed", "params": {"threadId": THREAD, "turn": {"id": "first"}}});
                provider
                    .write_all(format!("{completed}\n").as_bytes())
                    .await
                    .unwrap();
                let next = provider_frame(&mut frames).await;
                assert_eq!(next["method"], "turn/start");
                assert_eq!(next["params"]["input"][0]["text"], "keep this prompt");
                type_line("/exit").await;
            },
        );
        result.unwrap();
        drop(connection);
        assert!(frames.next_line().await.unwrap().is_none());
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test(start_paused = true)]
    async fn ctrl_d_keeps_the_draft_during_a_partial_delivery_write() {
        edit_during_partial_delivery('d', "Draft kept.", "keep this draft").await;
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test(start_paused = true)]
    async fn ctrl_c_cancels_only_the_draft_during_a_partial_delivery_write() {
        edit_during_partial_delivery('c', "Waiting |", "replacement draft").await;
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    async fn edit_during_partial_delivery(control: char, status: &str, expected: &str) {
        use crossterm::event::{Event, KeyCode, KeyModifiers};

        let (client, provider) = duplex(4096);
        let (output, input) = split(client);
        let (mut read, mut provider) = split(provider);
        let released = std::cell::Cell::new(false);
        let mut connection = Connection {
            input: BlockedInput {
                provider: input,
                bytes_left: 6,
                released: Some(&released),
                polled: None,
            },
            output: BufReader::new(output),
            frame: Vec::new(),
            next_id: 0,
        };
        let (console, terminal) = typing::Console::fixture(azami_i18n::Language::English);
        let (kept, draft_kept) = oneshot::channel();
        let mut kept = Some(kept);
        let mut display = ConsoleDisplay {
            bytes: Vec::new(),
            on_flush: |bytes: &[u8]| {
                if String::from_utf8_lossy(bytes).contains(status)
                    && let Some(kept) = kept.take()
                {
                    kept.send(()).unwrap();
                }
            },
        };
        let (offers, deliveries) = mpsc::channel(1);
        let clock = Instant::now();
        let (result, ()) = tokio::join!(
            interact_with_console(
                &mut connection,
                THREAD,
                &mut display,
                ConsoleInput::Typing(console),
                std::future::pending(),
                Some(DeliveryOffers::Fixture(deliveries)),
                || Some(clock.elapsed()),
            ),
            async {
                let (permit, outcome) = offer("automatic-permit", Duration::from_secs(2));
                offers.send(permit).await.unwrap();
                let mut prefix = [0; 6];
                timeout(Duration::from_secs(1), read.read_exact(&mut prefix))
                    .await
                    .unwrap()
                    .unwrap();
                assert_eq!(&prefix, b"{\"id\":");
                terminal
                    .send(Ok(Event::Paste("keep this draft".into())))
                    .await
                    .unwrap();
                terminal
                    .send(console_key(KeyCode::Char(control), KeyModifiers::CONTROL))
                    .await
                    .unwrap();
                timeout(Duration::from_secs(1), draft_kept)
                    .await
                    .expect("editing must leave the conversation open")
                    .unwrap();
                released.set(true);
                provider.write_all(b"{}\n").await.unwrap();
                let mut frames = BufReader::new(read).lines();
                let suffix = timeout(Duration::from_secs(1), frames.next_line())
                    .await
                    .unwrap()
                    .unwrap()
                    .unwrap();
                let automatic: Value =
                    serde_json::from_str(&format!("{}{suffix}", str::from_utf8(&prefix).unwrap()))
                        .unwrap();
                assert_eq!(automatic["method"], "turn/start");
                let response = json!({"id": automatic["id"], "result": {"turn": {"id": "auto"}}});
                let started = json!({"method": "turn/started", "params": {"threadId": THREAD, "turn": {"id": "auto"}}});
                let completed = json!({"method": "turn/completed", "params": {"threadId": THREAD, "turn": {"id": "auto"}}});
                provider
                    .write_all(format!("{response}\n{started}\n{completed}\n").as_bytes())
                    .await
                    .unwrap();
                assert_eq!(
                    outcome.await.unwrap(),
                    DeliveryOutcome::TurnStarted("auto".into())
                );
                if control == 'c' {
                    terminal
                        .send(Ok(Event::Paste(expected.into())))
                        .await
                        .unwrap();
                }
                terminal
                    .send(console_key(KeyCode::Enter, KeyModifiers::NONE))
                    .await
                    .unwrap();
                let manual = provider_frame(&mut frames).await;
                assert_eq!(manual["method"], "turn/start");
                assert_eq!(manual["params"]["input"][0]["text"], expected);
                terminal
                    .send(console_key(KeyCode::Char('d'), KeyModifiers::CONTROL))
                    .await
                    .unwrap();
            },
        );
        result.unwrap();
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test(start_paused = true)]
    async fn typing_terminal_stop_beats_readiness_after_a_partial_provider_write() {
        use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};

        for stop in ["eof", "/exit", "ctrl-c", "idle-ctrl-d"] {
            let (client, mut provider) = duplex(4096);
            let (output, input) = split(client);
            let released = std::cell::Cell::new(false);
            let mut connection = Connection {
                input: BlockedInput {
                    provider: input,
                    bytes_left: 6,
                    released: Some(&released),
                    polled: None,
                },
                output: BufReader::new(output),
                frame: Vec::new(),
                next_id: 0,
            };
            let mut display = Vec::new();
            let (console, terminal) = typing::Console::fixture(azami_i18n::Language::English);
            let (offers, deliveries) = mpsc::channel(1);
            let clock = Instant::now();
            let (result, ()) = tokio::join!(
                interact_with_console(
                    &mut connection,
                    THREAD,
                    &mut display,
                    ConsoleInput::Typing(console),
                    std::future::pending(),
                    Some(DeliveryOffers::Fixture(deliveries)),
                    || Some(clock.elapsed())
                ),
                async {
                    let (permit, outcome) = offer("automatic-permit", Duration::from_secs(2));
                    offers.send(permit).await.unwrap();
                    let mut prefix = [0; 6];
                    timeout(Duration::from_secs(1), provider.read_exact(&mut prefix))
                        .await
                        .unwrap()
                        .unwrap();
                    assert_eq!(&prefix, b"{\"id\":");
                    released.set(true);
                    match stop {
                        "/exit" => {
                            terminal.try_send(Ok(Event::Paste("/exit".into()))).unwrap();
                            terminal
                                .try_send(Ok(Event::Key(KeyEvent::new(
                                    KeyCode::Enter,
                                    KeyModifiers::NONE,
                                ))))
                                .unwrap();
                        }
                        "ctrl-c" => {
                            terminal
                                .try_send(Ok(Event::Key(KeyEvent::new(
                                    KeyCode::Char('c'),
                                    KeyModifiers::CONTROL,
                                ))))
                                .unwrap();
                        }
                        "idle-ctrl-d" => {
                            terminal
                                .try_send(console_key(KeyCode::Char('d'), KeyModifiers::CONTROL))
                                .unwrap();
                        }
                        "eof" => drop(terminal),
                        _ => unreachable!(),
                    }
                    provider.write_all(b"x").await.unwrap();
                    assert_eq!(outcome.await.unwrap(), DeliveryOutcome::Unknown);
                },
            );
            result.unwrap();
            drop(connection);
            let mut remaining = Vec::new();
            provider.read_to_end(&mut remaining).await.unwrap();
            assert!(remaining.is_empty(), "{stop} finished the partial frame");
        }
    }

    #[cfg(windows)]
    const APPROVAL_FIXTURE_MODE: &str = "AZAMI_TEST_WINDOWS_APPROVAL_FIXTURE";

    #[cfg(windows)]
    fn approval_fixture_command(mode: &str) -> Command {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args([
                "--exact",
                "owned_codex::tests::worker_pipe_disconnect_cancels_approval_and_reaps_provider_job",
            ])
            .env(APPROVAL_FIXTURE_MODE, mode)
            .stdout(Stdio::null())
            .kill_on_drop(true);
        command
    }

    #[cfg(windows)]
    async fn run_approval_fixture_provider() {
        use std::io::BufRead as _;

        let mut descendant = approval_fixture_command("descendant")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        std::fs::write(
            std::env::var_os("AZAMI_FIXTURE_DESCENDANT").unwrap(),
            descendant.id().unwrap().to_string(),
        )
        .unwrap();

        let mut lines = io::stdin().lock().lines();
        let turn: Value = serde_json::from_str(&lines.next().unwrap().unwrap()).unwrap();
        {
            // The Rust test harness writes its own output on stdout.
            let mut protocol = io::stderr().lock();
            writeln!(
                protocol,
                "{}",
                json!({"id": turn["id"], "result": {"turn": {"id": "fixture-turn"}}})
            )
            .unwrap();
            writeln!(
                protocol,
                "{}",
                json!({
                    "id": 23,
                    "method": "item/commandExecution/requestApproval",
                    "params": {
                        "threadId": "fixture-thread",
                        "turnId": "fixture-turn",
                        "command": "fixture command",
                        "cwd": "fixture directory"
                    }
                })
            )
            .unwrap();
            protocol.flush().unwrap();
        }
        let frames = lines.take(2).collect::<io::Result<Vec<_>>>().unwrap();
        std::fs::write(
            std::env::var_os("AZAMI_FIXTURE_FRAMES").unwrap(),
            frames.join("\n"),
        )
        .unwrap();
        descendant.wait().await.unwrap();
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn worker_pipe_disconnect_cancels_approval_and_reaps_provider_job() {
        use crate::owned_worker::windows::{Process, connect, image, listen, rendezvous};
        use process_wrap::tokio::{CommandWrap, JobObject, KillOnDrop};
        use tokio::sync::oneshot;

        match std::env::var(APPROVAL_FIXTURE_MODE).as_deref() {
            Ok("provider") => return run_approval_fixture_provider().await,
            Ok("descendant") => return tokio::time::sleep(Duration::from_secs(60)).await,
            _ => {}
        }

        let dir = tempfile::tempdir().unwrap();
        let descendant_id = dir.path().join("descendant");
        let frames = dir.path().join("frames");

        let mut pipe = rendezvous().unwrap().into_os_string();
        pipe.push(format!("-approval-fixture-{}", std::process::id()));
        let pipe = std::path::PathBuf::from(pipe);
        let listener = listen(&pipe).unwrap();
        let executable = image(&std::env::current_exe().unwrap()).unwrap();
        let (owner, worker) = timeout(Duration::from_secs(5), async {
            tokio::join!(
                async { connect(&pipe, executable).unwrap() },
                listener.accept()
            )
        })
        .await
        .unwrap();

        let mut command = approval_fixture_command("provider");
        command
            .env("AZAMI_FIXTURE_DESCENDANT", &descendant_id)
            .env("AZAMI_FIXTURE_FRAMES", &frames)
            .stdin(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = CommandWrap::from(command)
            .wrap(KillOnDrop)
            .wrap(JobObject)
            .spawn()
            .unwrap();
        let provider = Process::open(child.id().unwrap()).unwrap();
        let mut connection = Connection {
            input: child.stdin().take().unwrap(),
            output: BufReader::new(child.stderr().take().unwrap()),
            frame: Vec::new(),
            next_id: 0,
        };
        let (input, terminal) = mpsc::channel(1);
        input.send(Ok("fixture prompt".into())).await.unwrap();
        let (ready, approval) = oneshot::channel();
        let mut display = ApprovalDisplay {
            bytes: Vec::new(),
            ready: Some(ready),
        };
        let (result, descendant) = timeout(Duration::from_secs(15), async {
            tokio::join!(
                interact_with_input(
                    &mut connection,
                    "fixture-thread",
                    &mut display,
                    terminal,
                    worker_disconnected(Some(owner)),
                ),
                async {
                    approval.await.unwrap();
                    let pid = std::fs::read_to_string(descendant_id)
                        .unwrap()
                        .parse()
                        .unwrap();
                    let descendant = Process::open(pid).unwrap();
                    assert!(
                        descendant.running(),
                        "the provider's descendant exited early"
                    );
                    drop(worker.unwrap());
                    descendant
                },
            )
        })
        .await
        .unwrap();
        assert!(matches!(result, Err(Error::OwnedWorker)));
        assert!(input.is_closed());
        drop(connection);
        finish_windows_provider(child).await.unwrap();
        assert!(!provider.running());
        timeout(Duration::from_secs(5), async {
            while descendant.running() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("the provider's descendant must exit with its job");
        let frames = std::fs::read_to_string(frames).unwrap();
        let received: Vec<Value> = frames
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(received.len(), 2);
        assert_eq!(received[0], json!({"id":23,"result":{"decision":"cancel"}}));
        assert_eq!(received[1]["method"], "turn/interrupt");
        assert_eq!(
            received[1]["params"],
            json!({"threadId":"fixture-thread","turnId":"fixture-turn"})
        );
    }

    #[tokio::test]
    async fn starts_one_thread_before_any_prompt() {
        let (client, provider) = duplex(4096);
        let (input, output) = split(client);
        let mut connection = Connection {
            input: output,
            output: BufReader::new(input),
            frame: Vec::new(),
            next_id: 0,
        };
        let fake = tokio::spawn(async move {
            let (read, mut write) = split(provider);
            let mut frames = BufReader::new(read).lines();
            for (method, result) in [
                ("initialize", json!({})),
                ("initialized", Value::Null),
                ("thread/start", json!({"thread": {"id": "fixture-thread"}})),
            ] {
                let frame: Value =
                    serde_json::from_str(&frames.next_line().await.unwrap().unwrap()).unwrap();
                assert_eq!(frame["method"], method);
                if !result.is_null() {
                    let response = json!({"id": frame["id"], "result": result});
                    write
                        .write_all(format!("{response}\n").as_bytes())
                        .await
                        .unwrap();
                }
            }
            assert!(frames.next_line().await.unwrap().is_none());
        });
        assert_eq!(connection.start().await.unwrap(), "fixture-thread");
        drop(connection);
        fake.await.unwrap();
    }

    #[tokio::test]
    async fn displays_response_and_cancels_an_approval_on_exit() {
        let (client, provider) = duplex(4096);
        let (input, output) = split(client);
        let mut connection = Connection {
            input: output,
            output: BufReader::new(input),
            frame: Vec::new(),
            next_id: 0,
        };
        let mut frames = BufReader::new(provider).lines();
        let mut display = Vec::new();
        let mut state = Interaction::default();
        assert_eq!(
            state
                .input(&mut connection, "owned-thread", "/new", &mut display)
                .await
                .unwrap(),
            InputAction::Continue,
        );
        assert!(
            String::from_utf8_lossy(&display)
                .contains("Use /approve, /deny, /interrupt, or /exit.")
        );
        let InputAction::Prompt(prompt) = state
            .input(
                &mut connection,
                "owned-thread",
                "fixture prompt",
                &mut display,
            )
            .await
            .unwrap()
        else {
            panic!("a plain line should request a manual turn");
        };
        let writing = TurnWrite::manual(&mut connection, "owned-thread", prompt).unwrap();
        connection.input.write_all(&writing.frame).await.unwrap();
        state.starting = Some(PendingStart::Manual(writing.request));
        let start: Value =
            serde_json::from_str(&frames.next_line().await.unwrap().unwrap()).unwrap();
        assert_eq!(start["method"], "turn/start");
        assert_eq!(start["params"]["threadId"], "owned-thread");
        let response = json!({"id": start["id"], "result": {"turn": {"id": "fixture-turn"}}});
        let control = TurnControl::resolve(
            TurnSignal::parse("owned-thread", &response),
            state.starting,
            None,
        );
        state
            .frame(
                &mut connection,
                "owned-thread",
                &response,
                control,
                &mut display,
            )
            .await
            .unwrap();
        state.frame(&mut connection, "owned-thread", &json!({
            "method": "item/agentMessage/delta",
            "params": {"threadId": "owned-thread", "turnId": "fixture-turn", "delta": "fixture response"}
        }), TurnControl::None, &mut display).await.unwrap();
        assert!(
            String::from_utf8(display.clone())
                .unwrap()
                .contains("fixture response")
        );
        state.frame(&mut connection, "owned-thread", &json!({
            "id": 23, "method": "item/commandExecution/requestApproval",
            "params": {"threadId": "owned-thread", "turnId": "fixture-turn", "command": "fixture command", "cwd": "fixture directory"}
        }), TurnControl::None, &mut display).await.unwrap();
        assert_eq!(
            state
                .input(&mut connection, "owned-thread", "/exit", &mut display)
                .await
                .unwrap(),
            InputAction::Exit,
        );
        state
            .interrupt(&mut connection, "owned-thread")
            .await
            .unwrap();
        let cancellation: Value =
            serde_json::from_str(&frames.next_line().await.unwrap().unwrap()).unwrap();
        assert_eq!(cancellation["id"], 23);
        assert_eq!(cancellation["result"]["decision"], "cancel");
        let interrupt: Value =
            serde_json::from_str(&frames.next_line().await.unwrap().unwrap()).unwrap();
        assert_eq!(interrupt["method"], "turn/interrupt");
        assert_eq!(interrupt["params"]["turnId"], "fixture-turn");
        drop(connection);
        assert!(frames.next_line().await.unwrap().is_none());
    }

    #[tokio::test]
    async fn scopes_approval_refusal_interrupt_and_exit_to_the_owned_turn() {
        let (client, provider) = duplex(4096);
        let (input, output) = split(client);
        let mut connection = Connection {
            input: output,
            output: BufReader::new(input),
            frame: Vec::new(),
            next_id: 0,
        };
        let mut frames = BufReader::new(provider).lines();
        let mut display = Vec::new();
        let mut state = Interaction {
            turn: Some("turn".into()),
            ..Interaction::default()
        };
        let approval = |id, thread| {
            json!({
                "id": id,
                "method": "item/commandExecution/requestApproval",
                "params": {
                    "threadId": thread, "turnId": "turn",
                    "command": "fixture command", "cwd": "fixture directory",
                }
            })
        };
        for (id, thread, input, expected) in [
            (10, "another-thread", "", Value::Null),
            (11, "owned-thread", "/deny", json!("decline")),
            (12, "owned-thread", "/approve", json!("accept")),
            (13, "owned-thread", "/interrupt", json!("cancel")),
        ] {
            state
                .frame(
                    &mut connection,
                    "owned-thread",
                    &approval(id, thread),
                    TurnControl::None,
                    &mut display,
                )
                .await
                .unwrap();
            state
                .input(&mut connection, "owned-thread", input, &mut display)
                .await
                .unwrap();
            let frame: Value =
                serde_json::from_str(&frames.next_line().await.unwrap().unwrap()).unwrap();
            assert_eq!(frame["id"], id);
            assert_eq!(frame["result"]["decision"], expected);
        }
        let interrupt: Value =
            serde_json::from_str(&frames.next_line().await.unwrap().unwrap()).unwrap();
        assert_eq!(interrupt["method"], "turn/interrupt");
        assert_eq!(interrupt["params"]["threadId"], "owned-thread");
        assert_eq!(interrupt["params"]["turnId"], "turn");
        assert_eq!(
            state
                .input(&mut connection, "owned-thread", "/exit", &mut display)
                .await
                .unwrap(),
            InputAction::Exit,
        );
        drop(connection);
        assert!(frames.next_line().await.unwrap().is_none());
    }
}
