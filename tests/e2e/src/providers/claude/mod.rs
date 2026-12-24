pub mod ordinary;

pub mod real;

use std::{env, ffi::OsString, io, process::Stdio};

use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader},
    net::UnixListener,
    process::Command,
    sync::watch,
};

use crate::peer::{
    cli_control_with, discards_input, invalid, record_input, record_provider_socket, variable,
};

use super::{PeerResult, Provider};

pub(super) const PROVIDER: Provider = Provider {
    id: "claude-code",
    name: "Claude Code",
    substitute: "claude",
    launch: |world, name, environment, terminal, session| {
        Box::pin(start(world, name, environment, terminal, session))
    },
    real: Some(ordinary::launch),
    real_executable_override: "AZAMI_TEST_CLAUDE",
    stage_real: None,
    real_unprompted: ordinary::launch_unprompted,
    reset_substitute: Some(|member| Box::pin(reset_conversation(member))),
    reset_real: None,
    peer,
    task_prompt: None,
    held_launch: None,
    receipt_gate: Some(super::ReceiptGate {
        environment: defer_receipts,
        release: |member, marker| Box::pin(release_receipt(member, marker)),
    }),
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
        std::fs::remove_file(socket)?;
    }
    result
}

async fn receive(listener: &UnixListener, current: watch::Receiver<String>) -> io::Result<()> {
    loop {
        let (socket, _) = listener.accept().await?;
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
        record_input(body).await?;
        if let Ok(prefix) = env::var("AZAMI_E2E_DEFER_RECEIPTS")
            && body.lines().any(|line| line.starts_with(&prefix))
        {
            continue;
        }
        send_hook(json!({"hook_event_name":"UserPromptSubmit","session_id":session,"prompt":body}))
            .await?;
    }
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
    if let Some(notice) = input.strip_prefix("Another Claude session sent a message:\n") {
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
