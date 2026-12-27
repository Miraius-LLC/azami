//! Launch real Claude Code on an ordinary terminal.

use std::{fs, io, path::Path};

use serde_json::Value;
use tokio::{io::AsyncWriteExt as _, net::UnixStream};

use super::real as claude;

use crate::{
    Result, World,
    real::{Control, LocalModel, TerminalConversation, sandbox, terminal::Launch},
};

async fn start_claude(
    world: &World,
    name: &str,
    executable: &Path,
    seed: bool,
    session: Option<&str>,
    retained: Option<&crate::world::Terminal>,
) -> Result<TerminalConversation> {
    let executable = executable.canonicalize()?;
    let root = world.root().canonicalize()?;
    let directory = root.join(name);
    let profile = root.join("home").join(name);
    let socket = profile.join("message.sock");
    let runtime = if session.is_some() {
        match fs::remove_file(&socket) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        tempfile::Builder::new()
            .prefix("reopen-")
            .tempdir_in(&directory)?
            .keep()
    } else {
        fs::create_dir(&directory)?;
        directory.clone()
    };
    let model = LocalModel::start(claude::router).await?;
    let service = format!(
        "127.0.0.1:{}",
        world
            .origin()
            .rsplit_once(':')
            .expect("local HTTPS origin")
            .1
    )
    .parse()?;
    let policy = sandbox(
        &runtime,
        world.root(),
        model.address,
        service,
        Some(&executable),
    )?;
    let control = Control::new(&runtime.join("tool.sock"), &world.peer, world.binary())?;
    let (mut command, terminal) = match retained {
        Some(terminal) => world.terminal_on_profile(&executable, &policy, terminal)?,
        None => world.terminal_with_profile(&executable, &policy)?,
    };
    let hook = format!("'{}' hook-receipt", world.binary().display());
    command
        .env("CLAUDE_CODE_TMPDIR", world.root())
        .env("USER", "fixture");
    claude::configure(
        &mut command,
        &profile,
        &directory,
        model.address,
        &hook,
        control.tool(),
        &format!("'{}' claude-stop", world.peer.display()),
    )?;
    if let Some(session) = session {
        command.args(["--resume", session]);
    } else if seed {
        command.arg("Prepare the disposable conversation.");
    }
    let registration = profile.join("sessions");
    let delivery_socket = socket.clone();
    let submit = Box::new(move |prompt| {
        let registration = registration.clone();
        let socket = socket.clone();
        Box::pin(async move { send_prompt(&registration, &socket, prompt).await })
            as std::pin::Pin<Box<dyn Future<Output = Result<()>>>>
    });
    let command = match retained {
        Some(terminal) => world.retained_launch(terminal, command, &runtime)?,
        None => command,
    };
    let mut window = TerminalConversation::start(Launch {
        command,
        terminal,
        ready: "❯",
        directory: &runtime,
        profile,
        inputs: claude::inputs,
        model,
        control,
        deadline: world.deadline.at(),
        submit: Some(submit),
        turn_finished: claude::turn_finished,
    })
    .await?;
    window.provider_pid = fs::read_to_string(runtime.join("terminal-agent.pid"))
        .ok()
        .and_then(|value| value.parse().ok());
    window.delivery_socket = Some(delivery_socket);
    window.conversation.set_session_identity(control_session_id);
    Ok(window)
}

fn control_session_id(profile: &Path, _: &str) -> Result<uuid::Uuid> {
    let session = socket_session(&profile.join("sessions"), &profile.join("message.sock"))?;
    Ok(uuid::Uuid::parse_str(&session)?)
}

fn socket_session(directory: &Path, socket: &Path) -> Result<String> {
    let mut registrations = Vec::new();
    for entry in fs::read_dir(directory)? {
        let path = entry?.path();
        if path.extension().is_some_and(|ext| ext == "json") {
            let record: Value = serde_json::from_slice(&fs::read(path)?)?;
            if record["messagingSocketPath"].as_str() == socket.to_str()
                && let Some(session) = record["sessionId"].as_str()
            {
                registrations.push(session.to_owned());
            }
        }
    }
    registrations.sort_unstable();
    registrations.dedup();
    let [session] = registrations.as_slice() else {
        return Err(io::Error::other("fixture messaging socket has no unique session").into());
    };
    Ok(session.clone())
}

async fn send_prompt(directory: &Path, socket: &Path, prompt: String) -> Result<()> {
    let session = socket_session(directory, socket)?;
    let frame = serde_json::json!({        "type": "user", "session_id": session,
        "message": {"role": "user", "content": prompt},
    });
    let mut connection = UnixStream::connect(socket).await?;
    connection
        .write_all(format!("{frame}\n").as_bytes())
        .await?;
    Ok(())
}

pub(super) fn launch<'a>(
    world: &'a World,
    name: &'a str,
    environment: &'a [(&'a str, &'a str)],
    terminal: Option<crate::world::LaunchTerminal<'a>>,
    session: Option<&'a str>,
) -> crate::providers::LaunchResult<'a> {
    Box::pin(async move {
        if matches!(terminal, Some(crate::world::LaunchTerminal::External(_)))
            || !environment.is_empty()
        {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "real Claude needs an ordinary terminal",
            )
            .into());
        }
        let executable = super::PROVIDER.real_executable()?;
        let retained = match terminal.as_ref() {
            Some(crate::world::LaunchTerminal::Reuse(terminal)) => Some(terminal.as_ref()),
            _ => None,
        };
        let window = start_claude(world, name, &executable, true, session, retained).await?;
        crate::Member::real_conversation(super::PROVIDER.id, window, world)
    })
}

pub(super) fn launch_unprompted<'a>(
    world: &'a World,
    name: &'a str,
    _: &'a [(&'a str, &'a str)],
    _: Option<crate::world::LaunchTerminal<'a>>,
    _: Option<&'a str>,
) -> crate::providers::LaunchResult<'a> {
    Box::pin(async move {
        let executable = super::PROVIDER.real_executable()?;
        let window = start_claude(world, name, &executable, false, None, None).await?;
        crate::Member::real_conversation(super::PROVIDER.id, window, world)
    })
}

pub async fn prepare_host(
    world: &World,
    directory: &Path,
    session: Option<&str>,
    setup: &crate::providers::HostProfileSetup<'_>,
) -> Result<crate::real::HostConversation> {
    let executable = super::PROVIDER.real_executable()?.canonicalize()?;
    let profile = directory.join("profile");
    let runtime = if session.is_some() {
        match fs::remove_file(profile.join("message.sock")) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        tempfile::Builder::new()
            .prefix("resume-")
            .tempdir_in(directory)?
            .keep()
    } else {
        directory.to_path_buf()
    };
    let model = LocalModel::start(claude::router).await?;
    let policy = sandbox(
        &runtime,
        world.root(),
        model.address,
        world.api_address()?,
        Some(&executable),
    )?;
    let control = Control::new(&runtime.join("tool.sock"), &world.peer, world.binary())?;
    let mut command = world.command_in_sandbox(&executable, &policy)?;
    command
        .env("CLAUDE_CODE_TMPDIR", world.root())
        .env("USER", "fixture");
    let hook = format!("'{}' hook-receipt", world.binary().display());
    claude::configure(
        &mut command,
        &profile,
        directory,
        model.address,
        &hook,
        control.tool(),
        &format!("'{}' claude-stop", world.peer.display()),
    )?;
    setup(profile.clone()).await?;
    if let Some(session) = session {
        command.args(["--resume", session]);
    } else if std::env::var_os("AZAMI_E2E_HERDR_DAY").is_none() {
        command.arg("Prepare the disposable conversation.");
    }
    Ok(crate::real::HostConversation {
        command,
        profile,
        inputs: claude::inputs,
        model,
        control,
        finish_turn: claude::turn_finished,
        input_timeout: crate::team::DEFAULT_INPUT_TIMEOUT,
        ready: &["❯"],
    })
}

pub(in crate::providers) async fn reset_conversation(member: &mut crate::Member) -> Result<String> {
    let previous = member.control_session_id()?;
    member.wait_for_cli_turn().await?;
    member.send_real_terminal_line("/clear")?;
    let mut updates = tokio::time::interval(std::time::Duration::from_millis(20));
    loop {
        updates.tick().await;
        if let Ok(current) = member.control_session_id()
            && current != previous
        {
            return Ok(current.to_string());
        }
    }
}
