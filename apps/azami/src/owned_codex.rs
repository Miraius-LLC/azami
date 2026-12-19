//! Foreground client for one Codex App Server thread.
use std::{
    collections::BTreeMap,
    io::{self, BufRead as _, Write},
    process::Stdio,
    time::Duration,
};

use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt, BufReader},
    process::Command,
    sync::mpsc,
    time::{Instant, timeout, timeout_at},
};

use tokio::io::AsyncReadExt as _;

const STARTUP: Duration = Duration::from_secs(30);
const SHUTDOWN: Duration = Duration::from_secs(2);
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
        let mut bytes = serde_json::to_vec(&value).map_err(|_| Error::Connection)?;
        if bytes.len() >= MAX_FRAME {
            return Err(Error::Connection);
        }
        bytes.push(b'\n');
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

    async fn receive(&mut self) -> Result<Value, Error> {
        loop {
            let bytes = self
                .output
                .fill_buf()
                .await
                .map_err(|_| Error::Connection)?;
            if bytes.is_empty() {
                return Err(Error::Connection);
            }
            let end = bytes.iter().position(|byte| *byte == b'\n');
            let consumed = end.map_or(bytes.len(), |index| index + 1);
            if self.frame.len() + consumed > MAX_FRAME {
                return Err(Error::Connection);
            }
            self.frame.extend_from_slice(&bytes[..consumed]);
            self.output.consume(consumed);
            if end.is_some() {
                return serde_json::from_slice(&std::mem::take(&mut self.frame))
                    .map_err(|_| Error::Connection);
            }
        }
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
                    "serverName": "azami_member",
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
                    .find(|server| server["name"] == "azami_member")
            })
            .and_then(|server| server["tools"].as_object())
            .ok_or(Error::OwnedWorker)?;
        if tools.len() != 2
            || !tools.contains_key("task_list")
            || !tools.contains_key("task_result")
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

struct Approval {
    id: Value,
    accepts: bool,
}

#[derive(Default)]
struct Interaction {
    starting: Option<u64>,
    turn: Option<String>,
    approval: Option<Approval>,
    file_changes: BTreeMap<String, String>,
    interrupt_on_start: bool,
}

impl Interaction {
    async fn frame<I: AsyncWrite + Unpin, O: AsyncBufRead + Unpin>(
        &mut self,
        connection: &mut Connection<I, O>,
        thread: &str,
        message: Value,
        display: &mut impl Write,
    ) -> Result<(), Error> {
        let params = &message["params"];
        let current = params["threadId"].as_str() == Some(thread);
        let method = message["method"].as_str();
        if method.is_some() && !message["id"].is_null() {
            if current
                && self.turn.as_deref() == params["turnId"].as_str()
                && self.turn.is_some()
                && self.approval.is_none()
                && let Some(subject) = self.approval_subject(&message)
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
        } else if let Some(method) = method {
            if current {
                match method {
                    "turn/started" if self.starting.is_some() => {
                        self.turn = params["turn"]["id"].as_str().map(str::to_owned);
                        if self.turn.is_some() {
                            self.starting = None;
                            if std::mem::take(&mut self.interrupt_on_start) {
                                self.interrupt(connection, thread).await?;
                            }
                        }
                    }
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
                                serde_json::to_string_pretty(changes)
                                    .map_err(|_| Error::Connection)?,
                            );
                        }
                    }
                    "item/completed" if self.turn.as_deref() == params["turnId"].as_str() => {
                        if let Some(id) = params["item"]["id"].as_str() {
                            self.file_changes.remove(id);
                        }
                    }
                    "turn/completed" if self.turn.as_deref() == params["turn"]["id"].as_str() => {
                        self.turn = None;
                        self.approval = None;
                        self.file_changes.clear();
                        writeln!(display).map_err(Error::Console)?;
                    }
                    "item/agentMessage/delta"
                        if self.turn.as_deref() == params["turnId"].as_str() =>
                    {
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
        } else if self.starting.is_some() && self.starting == message["id"].as_u64() {
            self.starting = None;
            self.turn = message["result"]["turn"]["id"].as_str().map(str::to_owned);
            if self.turn.is_none() {
                writeln!(display, "Codex did not start the turn.").map_err(Error::Console)?;
            }
            if std::mem::take(&mut self.interrupt_on_start) {
                self.interrupt(connection, thread).await?;
            }
        }
        display.flush().map_err(Error::Console)
    }

    async fn input<I: AsyncWrite + Unpin, O: AsyncBufRead + Unpin>(
        &mut self,
        connection: &mut Connection<I, O>,
        thread: &str,
        line: &str,
        display: &mut impl Write,
    ) -> Result<bool, Error> {
        match line.trim() {
            "/exit" => return Ok(false),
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
            prompt => {
                self.starting = Some(
                    connection
                        .request(
                            "turn/start",
                            json!({
                                "threadId": thread,
                                "input": [{ "type": "text", "text": prompt }]
                            }),
                        )
                        .await?,
                );
            }
        }
        display.flush().map_err(Error::Console)?;
        Ok(true)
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
    #[cfg(unix)] selection: azami_client::formation_entry::FormationEntryActor,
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

    #[cfg(windows)]
    let selection = azami_client::formation_entry::FormationEntryActor::default();
    let member_launch = if json_output {
        None
    } else {
        crate::owned_mcp::Launch::from_environment(selection)
            .await
            .map_err(|_| Error::OwnedWorker)?
    };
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
                launch.register(&random, pid).await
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
        if let Some(worker) = &mut worker {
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
            interact(
                &mut connection,
                &thread,
                &mut output,
                worker_disconnected(worker),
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

async fn interact<I: AsyncWrite + Unpin, O: AsyncBufRead + Unpin>(
    connection: &mut Connection<I, O>,
    thread: &str,
    display: &mut impl Write,
    disconnected: impl Future<Output = ()>,
) -> Result<(), Error> {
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
    interact_with_input(connection, thread, display, input, disconnected).await
}

async fn interact_with_input<I: AsyncWrite + Unpin, O: AsyncBufRead + Unpin>(
    connection: &mut Connection<I, O>,
    thread: &str,
    display: &mut impl Write,
    mut input: mpsc::Receiver<io::Result<String>>,
    disconnected: impl Future<Output = ()>,
) -> Result<(), Error> {
    tokio::pin!(disconnected);
    let mut state = Interaction::default();
    let result = loop {
        tokio::select! {
            biased;
            () = &mut disconnected => break Err(Error::OwnedWorker),
            line = input.recv() => {
                if let Some(line) = line
                    && state.input(connection, thread, &line.map_err(Error::Console)?, display).await?
                {
                    continue;
                }
                break Ok(());
            }
            signal = tokio::signal::ctrl_c() => {
                signal.map_err(Error::Console)?;
                if state.starting.is_none() && state.turn.is_none() {
                    return Ok(());
                }
                state.interrupt(connection, thread).await?;
            }
            message = connection.receive() => {
                state.frame(connection, thread, message?, display).await?;
            }
        }
    };
    input.close();
    let _ = timeout(SHUTDOWN, state.interrupt(connection, thread)).await;
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{BufReader, duplex, split};

    #[cfg(windows)]
    #[tokio::test]
    async fn worker_pipe_disconnect_cancels_approval_and_reaps_provider_job() {
        use azami_plugin_herdr::windows_owned::{Process, connect, image, listen, rendezvous};
        use process_wrap::tokio::{CommandWrap, JobObject, KillOnDrop};
        use tokio::sync::oneshot;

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

        let dir = tempfile::tempdir().unwrap();
        let descendant_id = dir.path().join("descendant");
        let frames = dir.path().join("frames");
        let script = r#"
$ErrorActionPreference = 'Stop'
$start = [Diagnostics.ProcessStartInfo]::new('powershell.exe', '-NoProfile -NonInteractive -Command Start-Sleep 60')
$start.UseShellExecute = $false
$start.CreateNoWindow = $true
$child = [Diagnostics.Process]::Start($start)
[IO.File]::WriteAllText($env:AZAMI_FIXTURE_DESCENDANT, [string]$child.Id)
$turn = [Console]::ReadLine() | ConvertFrom-Json
[Console]::WriteLine(('{"id":' + $turn.id + ',"result":{"turn":{"id":"fixture-turn"}}}'))
[Console]::WriteLine('{"id":23,"method":"item/commandExecution/requestApproval","params":{"threadId":"fixture-thread","turnId":"fixture-turn","command":"fixture command","cwd":"fixture directory"}}')
[Console]::Out.Flush()
[IO.File]::WriteAllLines($env:AZAMI_FIXTURE_FRAMES, @([Console]::ReadLine(), [Console]::ReadLine()))
Start-Sleep 60
"#;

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

        let mut command = Command::new("powershell.exe");
        command
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .env("AZAMI_FIXTURE_DESCENDANT", &descendant_id)
            .env("AZAMI_FIXTURE_FRAMES", &frames)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        let mut child = CommandWrap::from(command)
            .wrap(KillOnDrop)
            .wrap(JobObject)
            .spawn()
            .unwrap();
        let provider = Process::open(child.id().unwrap()).unwrap();
        let mut connection = Connection {
            input: child.stdin().take().unwrap(),
            output: BufReader::new(child.stdout().take().unwrap()),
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
        assert!(
            state
                .input(&mut connection, "owned-thread", "/new", &mut display)
                .await
                .unwrap()
        );
        assert!(
            String::from_utf8_lossy(&display)
                .contains("Use /approve, /deny, /interrupt, or /exit.")
        );
        assert!(
            state
                .input(
                    &mut connection,
                    "owned-thread",
                    "fixture prompt",
                    &mut display
                )
                .await
                .unwrap()
        );
        let start: Value =
            serde_json::from_str(&frames.next_line().await.unwrap().unwrap()).unwrap();
        assert_eq!(start["method"], "turn/start");
        assert_eq!(start["params"]["threadId"], "owned-thread");
        state
            .frame(
                &mut connection,
                "owned-thread",
                json!({
                    "id": start["id"], "result": {"turn": {"id": "fixture-turn"}}
                }),
                &mut display,
            )
            .await
            .unwrap();
        state.frame(&mut connection, "owned-thread", json!({
            "method": "item/agentMessage/delta",
            "params": {"threadId": "owned-thread", "turnId": "fixture-turn", "delta": "fixture response"}
        }), &mut display).await.unwrap();
        assert!(
            String::from_utf8(display.clone())
                .unwrap()
                .contains("fixture response")
        );
        state.frame(&mut connection, "owned-thread", json!({
            "id": 23, "method": "item/commandExecution/requestApproval",
            "params": {"threadId": "owned-thread", "turnId": "fixture-turn", "command": "fixture command", "cwd": "fixture directory"}
        }), &mut display).await.unwrap();
        assert!(
            !state
                .input(&mut connection, "owned-thread", "/exit", &mut display)
                .await
                .unwrap()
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
                    approval(id, thread),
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
        assert!(
            !state
                .input(&mut connection, "owned-thread", "/exit", &mut display)
                .await
                .unwrap()
        );
        drop(connection);
        assert!(frames.next_line().await.unwrap().is_none());
    }
}
