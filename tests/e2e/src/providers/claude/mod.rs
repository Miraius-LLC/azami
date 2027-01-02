pub mod ordinary;

pub mod real;

use std::{env, ffi::OsString, io, process::Stdio};

use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader},
    net::{UnixListener, UnixStream},
    process::Command,
    sync::watch,
};

use crate::peer::{
    cli_control_with, discards_input, invalid, record_input, record_provider_socket, variable,
};

use super::{InputGate, PeerResult, Provider, QueueReply, holds_input, write_turn_signal};

pub(super) const PROVIDER: Provider = Provider {
    id: "claude-code",
    name: "Claude Code",
    first_task_route: None,
    substitute: "claude",
    fixture_only: false,
    tool_approval: false,
    reads_notices: false,
    hosted_substitute_resumes: false,
    launch: |world, name, environment, terminal, session| {
        Box::pin(start(world, name, environment, terminal, session))
    },
    real: Some(ordinary::launch),
    real_executable_override: "AZAMI_TEST_CLAUDE",
    install: "Install Claude Code from https://code.claude.com/docs/en/setup and put its CLI on PATH.",
    stage_real: None,
    host: |world, directory, _, setup| {
        Box::pin(ordinary::prepare_host(world, directory, None, setup))
    },
    real_unprompted: ordinary::launch_unprompted,
    reset_substitute: Some(|member| Box::pin(reset_conversation(member))),
    reset_real: None,
    reset_real_while_held: |member| Box::pin(ordinary::reset_conversation(member)),
    real_reset_keeps_seat: false,
    queue_hold_prompt: None,
    peer,
    held_launch: None,
    held_input_launch: Some(|world, name, prefix, reply, _| {
        Box::pin(async move {
            let gate = InputGate::new(world, name, reply)?;
            let member = PROVIDER
                .start_with(world, name, &gate.environment(prefix)?)
                .await?;
            Ok((member, Box::new(gate) as Box<dyn super::HeldTurn>))
        })
    }),
    receipt_gate: Some(super::ReceiptGate {
        environment: defer_receipts,
        release: |member, marker| Box::pin(release_receipt(member, marker)),
    }),
    held_message_stage: Some("handed_off"),
    input_body,
};

fn peer(args: &[OsString]) -> Option<PeerResult<'_>> {
    match args.first()?.to_str()? {
        "claude-peer" => Some(Box::pin(serve())),
        "claude-stop" => Some(Box::pin(async { real::record_stop() })),
        _ => None,
    }
}

#[path = "../../../../support/claude_peer.rs"]
mod registration;

pub(crate) async fn serve() -> io::Result<()> {
    let _helper = if let Some(path) = env::var_os("AZAMI_E2E_FOREGROUND_HELPER") {
        // Keep an ordinary helper in the foreground group by retaining its stdin pipe.
        std::fs::hard_link(env::current_exe()?, &path)?;
        Some(
            Command::new(path)
                .arg("foreground-helper")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .kill_on_drop(true)
                .spawn()?,
        )
    } else {
        None
    };
    let session = env::var("CLAUDE_CODE_SESSION_ID").map_err(io::Error::other)?;
    let source = env::var("AZAMI_E2E_CLAUDE_SESSION_SOURCE").map_err(io::Error::other)?;
    let socket = variable("AZAMI_E2E_CLAUDE_SOCKET")?;
    let listener = registration::listen(&socket)?;
    record_provider_socket(&socket)?;
    let config = variable("HOME")?.join(".claude");
    registration::register(&config, &socket, &session)?;
    send_hook(json!({"hook_event_name":"SessionStart","session_id":session,"source":source}))
        .await?;
    let (current, observed) = watch::channel(session);
    let result = tokio::select! {
        result = cli_control_with(
            |command| {
                command.env("CLAUDE_CODE_SESSION_ID", current.borrow().as_str());
            },
            async |event| {
                if event != "clear-session" {
                    return Err(invalid());
                }
                let old = current.borrow().clone();
                send_hook(json!({"hook_event_name":"SessionEnd","session_id":old,"reason":"clear"})).await?;
                let session = uuid::Uuid::new_v4().to_string();
                registration::register(&config, &socket, &session)?;
                current.send_replace(session.clone());
                send_hook(json!({"hook_event_name":"SessionStart","session_id":session,"source":"clear"})).await?;
                Ok(json!({"session":session}))
            },
        ) => result,
        result = receive(&listener, observed) => result,
    };
    if result.is_ok() {
        let session = current.borrow().clone();
        send_hook(json!({"hook_event_name":"SessionEnd","session_id":session,"reason":"exit"}))
            .await?;
        std::fs::remove_file(
            config
                .join("sessions")
                .join(format!("{}.json", std::process::id())),
        )?;
    }
    result
}

async fn receive(listener: &UnixListener, current: watch::Receiver<String>) -> io::Result<()> {
    let release = env::var_os("AZAMI_E2E_HOLD_TURN_INPUT")
        .map(|_| UnixListener::bind(variable("AZAMI_E2E_TRANSCRIPT")?.with_file_name("turn.sock")))
        .transpose()?;
    let controlled = env::var_os("AZAMI_E2E_CONTROL_TURN").is_some();
    let mut held = release
        .as_ref()
        .filter(|_| !controlled)
        .map(|_| Vec::<(String, String)>::new());
    loop {
        let (socket, _) = tokio::select! {
            result = listener.accept() => result?,
            result = async { release.as_ref().ok_or_else(invalid)?.accept().await }, if release.is_some() => {
                let (mut signal, _) = result?;
                let mut request = String::new();
                BufReader::new(&mut signal).read_line(&mut request).await?;
                if request == "begin\n" && controlled && held.is_none() {
                    held = Some(Vec::new());
                    write_turn_signal(signal, "begun", &[]).await?;
                    continue;
                }
                if request != "release\n" {
                    return Err(invalid());
                }
                let queue = held.take().ok_or_else(invalid)?;
                if queue.is_empty() {
                    return Err(io::Error::other("No input is held"));
                }
                let active = current.borrow().clone();
                let mut released = Vec::new();
                for (session, body) in queue {
                    if session == active {
                        accept_input(&body, &session).await?;
                        released.push(body);
                    }
                }
                let inputs: Vec<_> = released.iter().map(String::as_str).collect();
                write_turn_signal(signal, "released", &inputs).await?;
                continue;
            }
        };
        let mut line = String::new();
        if BufReader::new(socket).read_line(&mut line).await? == 0 {
            continue;
        }
        let input: Value = serde_json::from_str(&line)?;
        let session = current.borrow().clone();
        if input["session_id"] != session {
            continue;
        }
        let body = input["message"]["content"].as_str().ok_or_else(invalid)?;
        if discards_input(body) {
            continue;
        }
        if let Some(queue) = held.as_mut()
            && (controlled || holds_input(body))
        {
            queue.push((session, body.to_owned()));
            let signal = UnixStream::connect(variable("AZAMI_E2E_QUEUED_SIGNAL")?).await?;
            write_turn_signal(signal, QueueReply::Send.signal(), &[body]).await?;
            continue;
        }
        accept_input(body, &session).await?;
    }
}

async fn accept_input(body: &str, session: &str) -> io::Result<()> {
    record_input(body).await?;
    if let Ok(prefix) = env::var("AZAMI_E2E_DEFER_RECEIPTS")
        && body.lines().any(|line| line.starts_with(&prefix))
    {
        return Ok(());
    }
    send_hook(json!({"hook_event_name":"UserPromptSubmit","session_id":session,"prompt":body}))
        .await
}

async fn send_hook(event: Value) -> io::Result<()> {
    let mut hook = Command::new(variable("AZAMI_E2E_BINARY")?)
        .arg("hook-receipt")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    hook.stdin
        .take()
        .ok_or_else(invalid)?
        .write_all(event.to_string().as_bytes())
        .await?;
    if !hook.wait().await?.success() {
        return Err(io::Error::other("Claude receipt hook failed"));
    }
    Ok(())
}

use crate::{Member, Result, World, world::LaunchTerminal};

async fn reset_conversation(member: &mut Member) -> Result<String> {
    let response = member.provider_event("clear-session").await?;
    response["session"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| io::Error::other("Claude did not return the new session ID").into())
}

pub(super) async fn start(
    world: &World,
    name: &str,
    environment: &[(&str, &str)],
    terminal: Option<LaunchTerminal<'_>>,
    requested_session: Option<&str>,
) -> Result<Member> {
    let source = if requested_session.is_some() {
        "resume"
    } else {
        "startup"
    };
    let session = requested_session
        .map(str::to_owned)
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let socket = world.root().join(name).join("claude.sock");
    let socket = socket.to_str().ok_or_else(invalid)?;
    let mut environment = environment.to_vec();
    environment.extend([
        ("CLAUDE_CODE_SESSION_ID", session.as_str()),
        ("AZAMI_E2E_CLAUDE_SOCKET", socket),
        ("AZAMI_E2E_CLAUDE_SESSION_SOURCE", source),
    ]);
    world
        .member_in_terminal(
            name,
            &world.root().join("bin").join(PROVIDER.substitute),
            &["claude-peer"],
            &environment,
            terminal,
        )
        .await
        .map(|member| member.with_identity("claude-code", session))
}

async fn release_receipt(member: &mut Member, marker: &str) -> Result<()> {
    let session = member
        .session_id()
        .ok_or_else(|| io::Error::other("No Claude session"))?;
    let body = json!({
        "hook_event_name": "UserPromptSubmit",
        "session_id": session,
        "prompt": member.input_containing_line(marker)?
    });
    member
        .invoke_no_output(&["hook-receipt"], &body.to_string())
        .await
}

fn defer_receipts(prefix: &str) -> (&str, &str) {
    ("AZAMI_E2E_DEFER_RECEIPTS", prefix)
}

fn cross_session_body(input: &str) -> Option<&str> {
    if let Some(notice) = input
        .strip_prefix("Another Claude session sent a message:\n")
        .or_else(|| {
            input.strip_prefix("Another Claude session sent a message while you were working:\n")
        })
    {
        let (frame, _) = notice
            .rsplit_once("\n</cross-session-message>\n\nThis came from another Claude session")?;
        return frame.strip_prefix("<cross-session-message from-mode=\"default\">\n");
    }
    input
        .split_once('\n')
        .filter(|(opening, _)| opening.starts_with("<cross-session-message "))
        .and_then(|(_, body)| body.strip_suffix("\n</cross-session-message>"))
}

fn input_body(input: &str) -> &str {
    cross_session_body(input).unwrap_or(input)
}
