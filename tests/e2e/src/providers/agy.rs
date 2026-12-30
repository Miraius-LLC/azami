//! An offline Antigravity peer with a shared conversation service.
//! The fixture does not model approval decisions or full long-input evidence.

use std::{
    ffi::OsString,
    io::{self, BufRead as _, Write},
};

use serde_json::{Value, json};

use super::PeerResult;

pub(super) fn peer(args: &[OsString]) -> Option<PeerResult<'_>> {
    if std::env::args_os()
        .next()
        .is_some_and(|arg| std::path::Path::new(&arg).file_name().is_some_and(|name| name == "agy"))
    {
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

mod shared;
pub(crate) use shared::Server;

pub(crate) const SERVER_ENV: &str = "AZAMI_E2E_AGY_SERVER";

pub(crate) fn endpoint(root: &std::path::Path) -> Option<std::path::PathBuf> {
    let path = root.join(shared::SOCKET);
    path.exists().then_some(path)
}

pub(super) const PROVIDER: super::Provider = super::Provider {
    id: "agy",
    name: "Antigravity CLI",
    first_task_route: None,
    substitute: "agy",
    fixture_only: true,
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

async fn unsupported<T>() -> crate::Result<T> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "Antigravity is an offline ordinary-terminal fixture").into())
}

fn required_text<'a>(record: &'a Value, key: &str) -> io::Result<&'a str> {
    record[key].as_str().ok_or_else(crate::peer::invalid)
}

async fn terminal(args: &[OsString]) -> io::Result<()> {
    let arguments = args
        .iter()
        .map(|arg| arg.to_str().ok_or_else(crate::peer::invalid))
        .collect::<io::Result<Vec<_>>>()?;
    let socket = crate::peer::variable(SERVER_ENV)?;
    match arguments.as_slice() {
        ["--server", "--resume", session, "-i", body] => {
            shared::request(
                &socket,
                json!({"action":"input","conversation":session,"body":body}),
            )
            .await?;
            Ok(())
        }
        ["--server", "--resume", session] => receive(&socket, session, true).await,
        ["--resume", session] => receive(&socket, session, false).await,
        _ => Err(crate::peer::invalid()),
    }
}

async fn receive(socket: &std::path::Path, session: &str, attached: bool) -> io::Result<()> {
    let transcript = crate::peer::variable("AZAMI_E2E_TRANSCRIPT")?;
    let window = transcript.parent().ok_or_else(crate::peer::invalid)?;
    let hold = std::env::var("AZAMI_E2E_HOLD_TURN_INPUT").ok();
    let queued = std::env::var("AZAMI_E2E_QUEUED_SIGNAL").ok();
    let observe = async |session: &str| {
        let status = shared::request(
            socket,
            json!({
    "action":"open","conversation":session,"window":window,"attached":attached,
    "hold_prefix":hold,"queued_signal":queued
}),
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
    observe(session).await?;
    crate::peer::record_provider_socket(socket)?;
    let control = crate::peer::cli_control_with(
        |_| {},
        async |event| {
            if event != "clear-session" {
                return Err(crate::peer::invalid());
            }
            observe(&uuid::Uuid::new_v4().to_string()).await
        },
    );
    let result = if let Some(ui) = ui {
        tokio::select! {
            result = control => result,
            result = display(ui) => result,
            result = async { release(gate.ok_or_else(crate::peer::invalid)?, socket, session).await }, if hold.is_some() => result,
        }
    } else {
        control.await
    };
    let close = shared::request(socket, json!({"action":"close","window":window})).await;
    result.and(close.map(drop))
}

async fn display(ui: tokio::net::UnixListener) -> io::Result<()> {
    use tokio::io::{AsyncBufReadExt as _, BufReader};

    loop {
        let (stream, _) = ui.accept().await?;
        let mut line = String::new();
        if BufReader::new(stream).read_line(&mut line).await? != 0 {
            let body: String = serde_json::from_str(&line)?;
            println!("{body}");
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
    let answer = shared::request(
        endpoint,
        json!({"action":"release","conversation":session}),
    )
    .await?;
    let bodies: Vec<String> = serde_json::from_value(answer["released"].clone())?;
    let bodies: Vec<_> = bodies.iter().map(String::as_str).collect();
    super::write_turn_signal(stream.into_inner(), "released", &bodies).await?;
    // This branch owns only the one-shot input gate. The window stays open.
    std::future::pending().await
}
