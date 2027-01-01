//! An offline Antigravity peer with a shared conversation service.
//! The fixture models Enter selecting Allow, without running a command.

use std::{
    ffi::OsString,
    fs::{self, OpenOptions},
    io::{self, BufRead as _, Write},
    path::Path,
};

use serde_json::{Value, json};

use super::PeerResult;

pub(super) fn peer(args: &[OsString]) -> Option<PeerResult<'_>> {
    if std::env::args_os().next().is_some_and(|arg| {
        std::path::Path::new(&arg)
            .file_name()
            .is_some_and(|name| name == "agy")
    }) {
        return Some(Box::pin(terminal(args)));
    }
    if args.first()?.to_str()? != "agy-peer" {
        return None;
    }
    Some(Box::pin(async {
        let session = args
            .get(1)
            .and_then(|arg| arg.to_str())
            .ok_or_else(crate::peer::invalid)?;
        serve(session.to_owned())
    }))
}

fn serve(mut conversation: String) -> io::Result<()> {
    let mut output = io::stdout().lock();
    emit(
        &mut output,
        json!({"hookEventName":"SessionStart","conversationId":conversation}),
    )?;
    for line in io::stdin().lock().lines() {
        let action: Value = serde_json::from_str(&line?)?;
        match (action["start"].as_str(), action["prompt"].as_str()) {
            (Some(session), None) => {
                conversation = session.to_owned();
                emit(
                    &mut output,
                    json!({"hookEventName":"SessionStart","conversationId":conversation}),
                )?;
            }
            (None, Some(prompt)) => {
                emit(
                    &mut output,
                    json!({"hookEventName":"PreInvocation","conversationId":conversation,"lastUserInput":prompt}),
                )?;
                emit(
                    &mut output,
                    json!({"hookEventName":"Stop","conversationId":conversation,"fullyIdle":true,"continuationActive":false}),
                )?;
            }
            _ => return Err(crate::peer::invalid()),
        }
    }
    Ok(())
}

fn emit(output: &mut impl Write, event: Value) -> io::Result<()> {
    writeln!(output, "{event}")?;
    output.flush()
}

pub(crate) mod notice;
mod shared;
pub(crate) use shared::Server;

const SETTINGS: &str = ".gemini/antigravity-cli/settings.json";
/// Makes the next startup notice reach the daemon only after this delay.
pub(crate) const SLOW_NOTICE: &str = "agy-slow-notice";
pub(crate) const SLOW_NOTICE_DELAY: std::time::Duration = std::time::Duration::from_secs(10);
/// Keeps the next delivered notice's sender open, then records that it finished.
pub(crate) const LINGERING_SENDER: &str = "agy-lingering-sender";
pub(crate) const SENDER_FINISHED: &str = "agy-sender-finished";
pub(crate) const STARTUP_ATTEMPTS: &str = "agy-startup-attempts.jsonl";
/// The number of turns `server status` reports, or 0 without this file.
pub(crate) const ACTIVE_TURNS: &str = "agy-active-turns";
/// Holds each `server status` reply while this file exists.
pub(crate) const HOLD_SERVER_STATUS: &str = "agy-hold-server-status";
const SERVER_STATUS_QUERIES: &str = "agy-server-status-queries";
pub(crate) const FOREIGN_NOTICE: &str = "agy-foreign-notice.json";
const FOREIGN_DAEMON: &str = "agy-foreign.sock";
const REPLACE_NOTICE_DAEMON: &str = "agy-replace-notice-daemon";

pub(crate) fn enable_auto_start(world: &crate::World) -> io::Result<()> {
    let settings = world.root().join("home").join(SETTINGS);
    fs::create_dir_all(settings.parent().ok_or_else(crate::peer::invalid)?)?;
    fs::write(settings, br#"{"sharedServer":"auto-start"}"#)
}

pub(crate) fn server_status_queries(world: &crate::World) -> io::Result<usize> {
    match fs::read_to_string(world.root().join(SERVER_STATUS_QUERIES)) {
        Ok(queries) => Ok(queries.lines().count()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(0),
        Err(error) => Err(error),
    }
}

pub(crate) fn assert_no_send(world: &crate::World) -> io::Result<()> {
    match fs::read_to_string(world.root().join(STARTUP_ATTEMPTS)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
        Ok(attempts) => Err(io::Error::other(format!(
            "Azami invoked an Antigravity notice sender {} time(s) for an embedded window",
            attempts.lines().count()
        ))),
    }
}

fn auto_start(home: &Path) -> io::Result<bool> {
    match fs::read(home.join(SETTINGS)) {
        Ok(settings) => {
            let settings: Value = serde_json::from_slice(&settings)?;
            Ok(settings["sharedServer"] == "auto-start")
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

/// The conversation that Antigravity gives to every tool it starts.
pub const CONVERSATION_ENV: &str = "ANTIGRAVITY_CONVERSATION_ID";

/// Substitutes that a tool can start as another agent.
pub(crate) fn nested_agents() -> impl Iterator<Item = &'static str> {
    super::PROVIDERS
        .iter()
        .filter(|provider| !provider.fixture_only)
        .map(|provider| provider.substitute)
}

pub(crate) const SERVER_ENV: &str = "AZAMI_E2E_AGY_SERVER";

pub(crate) fn endpoint(root: &std::path::Path) -> Option<std::path::PathBuf> {
    let path = root.join(shared::SOCKET);
    path.exists().then_some(path)
}

pub(crate) const PROVIDER: super::Provider = super::Provider {
    id: "agy",
    name: "Antigravity CLI",
    first_task_route: None,
    substitute: "agy",
    fixture_only: true,
    tool_approval: true,
    reads_notices: true,
    hosted_substitute_resumes: false,
    launch: |world, name, environment, terminal, requested| {
        Box::pin(start(world, name, environment, terminal, requested))
    },
    real: None,
    real_executable_override: "AZAMI_TEST_AGY",
    install: "The offline fixture is selected explicitly.",
    stage_real: None,
    host: |_, _, _, _| Box::pin(unsupported()),
    real_unprompted: |_, _, _, _, _| Box::pin(unsupported()),
    reset_substitute: Some(|member| {
        Box::pin(async move {
            let status = member.provider_event("clear-session").await?;
            Ok(required_text(&status, "conversation_id")?.to_owned())
        })
    }),
    reset_real: None,
    reset_real_while_held: |_| Box::pin(unsupported()),
    real_reset_keeps_seat: false,
    queue_hold_prompt: None,
    peer,
    held_launch: None,
    held_input_launch: Some(|world, name, prefix, reply, terminal| {
        Box::pin(async move {
            if !matches!(reply, super::QueueReply::Send) || terminal.is_some() {
                return unsupported().await;
            }
            let gate = super::InputGate::new(world, name, reply)?;
            let member = start(world, name, &gate.environment(prefix)?, None, None).await?;
            Ok((member, Box::new(gate) as Box<dyn super::HeldTurn>))
        })
    }),
    receipt_gate: None,
    held_message_stage: None,
    input_body: |text| text,
};

async fn start(
    world: &crate::World,
    name: &str,
    environment: &[(&str, &str)],
    terminal: Option<crate::world::LaunchTerminal<'_>>,
    requested: Option<&str>,
) -> crate::Result<crate::Member> {
    let session = requested
        .map(str::to_owned)
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    world
        .member_in_terminal(
            name,
            &world.root().join("bin/agy"),
            &["--server", "--resume", &session],
            environment,
            terminal,
        )
        .await
        .map(|member| member.with_identity("agy", session))
}

pub(crate) async fn start_ordinary<'a>(
    world: &crate::World,
    name: &str,
    launcher: Option<&'a crate::world::TerminalLauncher<'a>>,
    conversation: Option<&str>,
    owns_daemon: bool,
) -> crate::Result<crate::Member> {
    let resume;
    let args = if let Some(conversation) = conversation {
        resume = ["--resume", conversation];
        resume.as_slice()
    } else {
        &[]
    };
    let environment: &[(&str, &str)] = if owns_daemon {
        &[("AZAMI_E2E_AGY_DAEMON_OWNER", "1")]
    } else {
        &[]
    };
    world
        .member_in_terminal(
            name,
            &world.root().join("bin/agy"),
            args,
            environment,
            launcher.map(crate::world::LaunchTerminal::External),
        )
        .await
        .map(|member| member.with_identity("agy", conversation.map(str::to_owned)))
}

pub(crate) async fn start_daemon_owner(
    world: &crate::World,
    session: &str,
) -> crate::Result<crate::Member> {
    world
        .member_in_terminal(
            "agy-daemon-owner",
            &world.root().join("bin/agy"),
            &["--server", "--resume", session],
            &[("AZAMI_E2E_AGY_DAEMON_OWNER", "1")],
            None,
        )
        .await
        .map(|member| member.with_identity("agy", session.to_owned()))
}

pub(crate) async fn emit_daemon_hook(world: &crate::World, session: &str) -> crate::Result<Value> {
    Ok(shared::request(
        &world.root().join(shared::SOCKET).with_extension("hk"),
        json!({"conversationId":session}),
    )
    .await?)
}

pub(crate) async fn daemon_cli_command(
    world: &crate::World,
    session: &str,
    args: &[&str],
    stdin: Option<&str>,
) -> crate::Result<Value> {
    Ok(shared::request(
        &world.root().join(shared::SOCKET).with_extension("hk"),
        json!({
            "conversationId": session,
            "rootConversationId": session,
            "cliProbe": {
                "args": args,
                "stdin": stdin,
            },
        }),
    )
    .await?)
}

pub(crate) async fn daemon_task_commands(
    world: &crate::World,
    foreign: bool,
    (conversation, root): (Option<&str>, Option<&str>),
    team: &str,
    (task, kind, body): (&str, &str, &str),
) -> crate::Result<Value> {
    daemon_task_commands_through(world, foreign, (conversation, root), team, (task, kind, body), None).await
}

/// Run the daemon's Task commands from another agent that its tool started.
pub(crate) async fn daemon_task_commands_through(
    world: &crate::World,
    foreign: bool,
    (conversation, root): (Option<&str>, Option<&str>),
    team: &str,
    (task, kind, body): (&str, &str, &str),
    through: Option<&str>,
) -> crate::Result<Value> {
    let endpoint = if foreign { FOREIGN_DAEMON } else { shared::SOCKET };
    Ok(shared::request(
        &world.root().join(endpoint).with_extension("hk"),
        json!({"conversationId":conversation,"rootConversationId":root,
            "taskProbe":{"team":team,"task":task,"kind":kind,"body":body,"through":through}}),
    )
    .await?)
}

pub(crate) async fn invoke_notice_hook(

    world: &crate::World,
    session: &str,
    notice: &str,
    record: bool,
) -> crate::Result<Value> {
    Ok(shared::request(
        &world.root().join(shared::SOCKET).with_extension("hk"),
        json!({"conversationId":session, "lastUserInput":notice, "record":record}),
    )
    .await?)
}

pub(crate) async fn replace_next_notice_daemon(
    world: &crate::World,
) -> crate::Result<tokio::process::Child> {
    let child = start_foreign_daemon(world).await?;
    fs::write(world.root().join(REPLACE_NOTICE_DAEMON), "")?;
    Ok(child)
}

pub(crate) async fn invoke_later_notice_hook(
    world: &crate::World,
    session: &str,
    notice: &str,
    foreign: bool,
) -> crate::Result<Value> {
    let daemon = if foreign { FOREIGN_DAEMON } else { shared::SOCKET };
    Ok(shared::request(
        &world.root().join(daemon).with_extension("hk"),
        json!({"conversationId":session, "lastUserInput":notice, "invocationNum":1}),
    )
    .await?)
}

pub(crate) async fn start_foreign_daemon(
    world: &crate::World,
) -> crate::Result<tokio::process::Child> {
    let mut command = world.command(&world.root().join("bin/agy"))?;
    let child = command
        .args(["server", "run"])
        .env(SERVER_ENV, world.root().join(FOREIGN_DAEMON))
        .env("AZAMI_E2E_AGY_DAEMON_OWNER", "1")
        .env("AZAMI_E2E_BINARY", world.binary())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .spawn()?;
    Ok(shared::ready_daemon(child).await?)
}

async fn unsupported<T>() -> crate::Result<T> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "Antigravity is an offline ordinary-terminal fixture",
    )
    .into())
}

fn required_text<'a>(record: &'a Value, key: &str) -> io::Result<&'a str> {
    record[key].as_str().ok_or_else(crate::peer::invalid)
}

async fn terminal(args: &[OsString]) -> io::Result<()> {
    let arguments = args
        .iter()
        .map(|arg| arg.to_str().ok_or_else(crate::peer::invalid))
        .collect::<io::Result<Vec<_>>>()?;
    if let Some(input) = arguments.iter().position(|argument| *argument == "-i") {
        // Count launches even if the sender has no usable server endpoint.
        let executable = std::env::current_exe()?;
        let directory = executable.parent().ok_or_else(crate::peer::invalid)?;
        let root = if directory.ends_with("bin") {
            directory.parent().ok_or_else(crate::peer::invalid)?
        } else {
            directory
        };
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(root.join(STARTUP_ATTEMPTS))?
            .write_all(format!("{}\n", json!(arguments.get(input + 1))).as_bytes())?;
    }
    let socket = crate::peer::variable(SERVER_ENV)?;
    match arguments.as_slice() {
        ["server", "run"] => shared::run_daemon(&socket).await,
        ["server", "status"] => {
            let root = socket.parent().ok_or_else(crate::peer::invalid)?;
            let turns = fs::read_to_string(root.join(ACTIVE_TURNS)).unwrap_or_else(|_| "0".into());
            let mut queries = fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(root.join(SERVER_STATUS_QUERIES))?;
            std::io::Write::write_all(&mut queries, b"status\n")?;
            let held = tokio::time::Instant::now();
            while root.join(HOLD_SERVER_STATUS).exists()
                && held.elapsed() < std::time::Duration::from_secs(5)
            {
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
            let (pid, address) = shared::discovered_daemon(&socket)?;
            println!(
                "Status: running\nPID: {pid}\nAddress: http://{address}\nActive turns: {turns}"
            );
            Ok(())
        }
        ["--server", "--resume", session, "-i", body] => {
            let root = socket.parent().ok_or_else(crate::peer::invalid)?;
            if body.starts_with("Azami Message ")
                && fs::remove_file(root.join(REPLACE_NOTICE_DAEMON)).is_ok()
            {
                // Model discovery changing after the public status check.
                let reply = shared::request(
                    &root.join(FOREIGN_DAEMON).with_extension("hk"),
                    json!({"conversationId":session, "lastUserInput":body}),
                )
                .await?;
                return fs::write(
                    root.join(FOREIGN_NOTICE),
                    json!({"notice":body, "hook":reply}).to_string(),
                );
            }
            if fs::remove_file(root.join(SLOW_NOTICE)).is_ok() {
                tokio::time::sleep(SLOW_NOTICE_DELAY).await;
            }
            let status = shared::request(
                &socket,
                json!({"action":"input","conversation":session,"body":body}),
            )
            .await?;
            if status["queued_inputs"].as_u64().unwrap_or_default() > 0 {
                println!("{status}");
            }
            if fs::remove_file(root.join(LINGERING_SENDER)).is_ok() {
                // Outlast the scene's four-second deadline, as a long turn does.
                tokio::time::sleep(std::time::Duration::from_secs(6)).await;
                fs::write(root.join(SENDER_FINISHED), [])?;
            }
            Ok(())
        }
        ["--server", "--resume", session] if std::env::var_os("AZAMI_E2E_CONTROL").is_none() => {
            paste(&socket, session).await
        }
        ["--server", "--resume", session] => receive(&socket, Some(session), true).await,
        ["--resume", session] => {
            let home = crate::peer::variable("HOME")?;
            receive(&socket, Some(session), auto_start(&home)?).await
        }
        [] | ["--server"] => {
            let home = crate::peer::variable("HOME")?;
            let attached = arguments == ["--server"] || auto_start(&home)?;
            receive(&socket, None, attached).await
        }
        _ => Err(crate::peer::invalid()),
    }
}

async fn paste(socket: &std::path::Path, session: &str) -> io::Result<()> {
    use rustix::termios::{OptionalActions, tcgetattr, tcsetattr};

    let status = shared::request(socket, json!({"action":"status","conversation":session})).await?;
    let stdin = io::stdin();
    let original = tcgetattr(&stdin)?;
    let mut raw = original.clone();
    raw.make_raw();
    tcsetattr(&stdin, OptionalActions::Now, &raw)?;
    let input = emit(&mut io::stdout().lock(), status).and_then(|()| read_paste(stdin.lock()));
    tcsetattr(&stdin, OptionalActions::Now, &original)?;
    let request = match input? {
        Some(body) => json!({"action":"paste","conversation":session,"body":body}),
        None => json!({"action":"enter","conversation":session}),
    };
    shared::request(socket, request).await?;
    Ok(())
}

fn read_paste(mut input: impl io::BufRead) -> io::Result<Option<String>> {
    const OPEN: &[u8; 6] = b"\x1b[200~";
    const CLOSE: &[u8] = b"\x1b[201~";
    let mut opening = [0; OPEN.len()];
    input.read_exact(&mut opening[..1])?;
    if matches!(opening[0], b'\r' | b'\n') {
        return Ok(None);
    }
    input.read_exact(&mut opening[1..])?;
    if opening != *OPEN {
        return Err(crate::peer::invalid());
    }
    let mut body = Vec::new();
    loop {
        if input.read_until(b'~', &mut body)? == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        if body.ends_with(CLOSE) {
            body.truncate(body.len() - CLOSE.len());
            break;
        }
    }
    let mut submit = [0];
    input.read_exact(&mut submit)?;
    if !matches!(submit[0], b'\r' | b'\n') {
        return Err(crate::peer::invalid());
    }
    String::from_utf8(body).map(Some).map_err(io::Error::other)
}

async fn receive(
    socket: &std::path::Path,
    session: Option<&str>,
    attached: bool,
) -> io::Result<()> {
    let _owned_daemon = if std::env::var_os("AZAMI_E2E_AGY_DAEMON_OWNER").is_some() {
        Some(shared::start_owned_daemon(socket).await?)
    } else {
        None
    };
    let connection = if attached {
        Some(shared::attach(socket).await?)
    } else {
        None
    };
    let transcript = crate::peer::variable("AZAMI_E2E_TRANSCRIPT")?;
    let window = transcript.parent().ok_or_else(crate::peer::invalid)?;
    let hold = std::env::var("AZAMI_E2E_HOLD_TURN_INPUT").ok();
    let queued = std::env::var("AZAMI_E2E_QUEUED_SIGNAL").ok();
    let observe = async |session: Option<&str>, idle: bool| {
        let status = shared::request(
            socket,
            json!({
                "action":"open","conversation":session,"window":window,"attached":attached,
                "hold_prefix":hold,"queued_signal":queued
            }),
        )
        .await?;
        publish_hook(
            json!({"conversation_id":session,"agent_state":if idle { "idle" } else { "working" }}),
            true,
        )
        .await?;
        println!("{status}");
        Ok::<Value, io::Error>(status)
    };
    let ui = attached
        .then(|| tokio::net::UnixListener::bind(window.join("agy-ui.sock")))
        .transpose()?;
    let gate = hold
        .as_ref()
        .map(|_| tokio::net::UnixListener::bind(window.join("turn.sock")))
        .transpose()?;
    observe(session, true).await?;
    crate::peer::record_provider_socket(socket)?;
    let mut current = session.map(str::to_owned);
    let control = crate::peer::cli_control_with(
        |_| {},
        async |event| match event {
            event if event.starts_with("resume:") => {
                let session = event
                    .strip_prefix("resume:")
                    .ok_or_else(crate::peer::invalid)?;
                uuid::Uuid::parse_str(session).map_err(io::Error::other)?;
                let status = observe(Some(session), true).await?;
                current = Some(session.to_owned());
                Ok(status)
            }
            "clear-session" => {
                let next = uuid::Uuid::new_v4().to_string();
                let status = observe(Some(&next), true).await?;
                current = Some(next);
                Ok(status)
            }
            "first-local-turn" | "first-local-turn-busy" => {
                if current.is_none() {
                    let id = uuid::Uuid::new_v4().to_string();
                    observe(Some(&id), event == "first-local-turn").await?;
                    current = Some(id);
                }
                shared::request(
                        socket,
                        json!({"action":"local-input","window":window,"body":"Fixture first local input","hold_turn":event == "first-local-turn-busy"}),
                    ).await
            }
            "window-status" => {
                shared::request(socket, json!({"action":"window-status","window":window})).await
            }
            "lose-conversation-status" => {
                publish_status(None).await?;
                Ok(json!({"reported":null}))
            }
            event if event.starts_with("quota-") => {
                let (state, reset) = event
                    .strip_prefix("quota-")
                    .and_then(|event| event.split_once(':'))
                    .ok_or_else(crate::peer::invalid)?;
                let state = match state {
                    "idle" => "idle",
                    "busy" => "working",
                    _ => return Err(crate::peer::invalid()),
                };
                let reset: u64 = reset.parse().map_err(io::Error::other)?;
                publish_hook(
                    json!({
                        "conversation_id":current, "agent_state":state,
                        "model":{"quota_bucket":"gemini-5h"},
                        "quota":{"gemini-5h":{"remaining_fraction":0,"reset_in_seconds":reset}}
                    }),
                    true,
                )
                .await?;
                Ok(json!({"idle":state == "idle"}))
            }
            "turn-idle" | "turn-busy" => {
                let state = if event == "turn-idle" { "idle" } else { "working" };
                publish_hook(
                    json!({"conversation_id":current, "agent_state":state}),
                    true,
                )
                .await?;
                Ok(json!({"idle":state == "idle"}))
            }
            "approval-shown" => {
                publish_hook(
                    json!({"conversation_id":current, "agent_state":"tool_use",
                        "tool_confirmation_pending":true}),
                    true,
                )
                .await?;
                Ok(json!({"idle":false}))
            }
            "approval-pending" | "hold-before-approval" | "receiver-allow" | "receiver-deny" => {
                shared::request(
                    socket,
                    json!({"action":event,"conversation":current,"window":window}),
                )
                .await
            }
            "approval-status" => {
                shared::request(socket, json!({"action":"status","conversation":current})).await
            }
            _ => Err(crate::peer::invalid()),
        },
    );
    let result = if let Some(ui) = ui {
        tokio::select! {
            result = control => result,
            result = display(ui, socket, window) => result,
            result = async { release(gate.ok_or_else(crate::peer::invalid)?, socket, session.ok_or_else(crate::peer::invalid)?).await }, if hold.is_some() => result,
        }
    } else {
        control.await
    };
    let close = shared::request(socket, json!({"action":"close","window":window})).await;
    drop(connection);
    result.and(close.map(drop))
}

async fn publish_status(conversation: Option<&str>) -> io::Result<()> {
    publish_hook(json!({"conversation_id":conversation,"agent_state":"idle"}), true).await
}

async fn publish_hook(payload: Value, status_callback: bool) -> io::Result<()> {
    run_callback(payload, status_callback.then_some("AZAMI_AGY_STATUS_LINE"))
        .await
        .map(|_| ())
}

async fn run_callback(payload: Value, mode: Option<&str>) -> io::Result<Vec<u8>> {
    use std::process::Stdio;

    use tokio::{io::AsyncWriteExt as _, process::Command};

    let mut command = Command::new(crate::peer::variable("AZAMI_E2E_BINARY")?);
    if let Some(mode) = mode {
        command.env(mode, "1");
    }
    let mut callback = command
        .arg("hook-receipt")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    callback
        .stdin
        .take()
        .ok_or_else(crate::peer::invalid)?
        .write_all(payload.to_string().as_bytes())
        .await?;
    let output = callback.wait_with_output().await?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(io::Error::other(
            "Antigravity fixture status callback failed",
        ))
    }
}

async fn display(ui: tokio::net::UnixListener, socket: &Path, window: &Path) -> io::Result<()> {
    use tokio::io::{AsyncBufReadExt as _, BufReader};

    loop {
        let (stream, _) = ui.accept().await?;
        let mut stream = BufReader::new(stream);
        let mut line = String::new();
        while stream.read_line(&mut line).await? != 0 {
            let event: Value = serde_json::from_str(&line)?;
            line.clear();
            if let Some(body) = event.as_str() {
                println!("{body}");
            } else if let Some(body) = event["injected"].as_str() {
                notice::read(window, body).await?;
            } else if let Some(id) = event["finished"].as_str() {
                let status =
                    shared::request(socket, json!({"action":"window-status","window":window}))
                        .await?;
                if status["conversation_id"] == id {
                    publish_hook(json!({"conversation_id":id,"agent_state":"idle"}), true).await?;
                }
            }
        }
    }
}

async fn release(
    gate: tokio::net::UnixListener,
    endpoint: &std::path::Path,
    session: &str,
) -> io::Result<()> {
    use tokio::io::{AsyncBufReadExt as _, BufReader};

    let (stream, _) = gate.accept().await?;
    let mut stream = BufReader::new(stream);
    let mut command = String::new();
    stream.read_line(&mut command).await?;
    if command != "release\n" {
        return Err(crate::peer::invalid());
    }
    let answer =
        shared::request(endpoint, json!({"action":"release","conversation":session})).await?;
    let bodies: Vec<String> = serde_json::from_value(answer["released"].clone())?;
    let bodies: Vec<_> = bodies.iter().map(String::as_str).collect();
    super::write_turn_signal(stream.into_inner(), "released", &bodies).await?;
    // This branch owns only the one-shot input gate. The window stays open.
    std::future::pending().await
}

#[cfg(test)]
#[test]
fn bracketed_paste_is_only_submitted_on_enter() {
    let paste = b"\x1b[200~a~b\nc\x1b[201~";
    assert_eq!(
        read_paste(&paste[..]).unwrap_err().kind(),
        io::ErrorKind::UnexpectedEof
    );
    let submitted = [&paste[..], b"\r"].concat();
    assert_eq!(
        read_paste(submitted.as_slice()).unwrap().as_deref(),
        Some("a~b\nc")
    );
    assert_eq!(read_paste(b"\r".as_slice()).unwrap(), None);
}
