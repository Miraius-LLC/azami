//! Start and reap a Codex conversation without claiming a terminal or seat.

use std::{
    io::{self, Write as _},
    os::{fd::OwnedFd, unix::net::UnixStream},
    process::Stdio,
    time::Duration,
};

use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _, BufReader},
    process::{Child, Command},
    time::timeout,
};

use crate::codex_stdio::{Connection, Error};

const SHUTDOWN: Duration = Duration::from_secs(2);
const SUPERVISE: &str = "--azami-owned-codex-supervisor";

pub(crate) fn supervised_stdio() -> io::Result<(Command, tokio::net::UnixStream)> {
    let (lifetime, peer) = UnixStream::pair()?;
    lifetime.set_nonblocking(true)?;
    let mut supervisor = Command::new(std::env::current_exe()?);
    supervisor
        .arg(SUPERVISE)
        .process_group(0)
        .stderr(Stdio::from(OwnedFd::from(peer)));
    Ok((supervisor, tokio::net::UnixStream::from_std(lifetime)?))
}

pub(crate) async fn reap(mut child: Child) -> io::Result<()> {
    if let Ok(status) = timeout(SHUTDOWN, child.wait()).await {
        status?;
        return Ok(());
    }
    if let Some(pid) = child.id().and_then(|id| i32::try_from(id).ok()) {
        let _ = nix::sys::signal::killpg(
            nix::unistd::Pid::from_raw(pid),
            nix::sys::signal::Signal::SIGKILL,
        );
    }
    child.kill().await
}

pub(crate) async fn run() -> Result<(), Error> {
    let (mut command, lifetime) = supervised_stdio().map_err(Error::Launch)?;
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true);
    for (key, _) in std::env::vars_os() {
        let uppercase = key.to_string_lossy().to_ascii_uppercase();
        if uppercase.starts_with("AZAMI_")
            || crate::composition::is_host_environment_variable(&uppercase)
            || matches!(uppercase.as_str(), "CODEX_THREAD_ID" | "CODEX_SESSION_ID")
        {
            command.env_remove(key);
        }
    }
    let mut child = command.spawn().map_err(Error::Launch)?;
    let mut connection = Connection {
        input: child.stdin.take().ok_or(Error::Connection)?,
        output: BufReader::new(child.stdout.take().ok_or(Error::Connection)?),
        frame: Vec::new(),
        next_id: 0,
    };
    let result = timeout(Duration::from_secs(30), connection.start()).await;
    drop(connection);
    reap(child).await.map_err(Error::Launch)?;
    drop(lifetime);
    let thread = result.map_err(|_| Error::Startup)??;
    let generation = uuid::Uuid::new_v4().simple().to_string();
    writeln!(
        io::stdout().lock(),
        "{}",
        serde_json::json!({"result": {"thread_id": thread, "launch_generation": generation}})
    )
    .map_err(Error::Console)
}

pub(crate) fn supervisor_invocation() -> Option<std::process::ExitCode> {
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
