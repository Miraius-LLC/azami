//! Give a Windows window's dedicated Codex server the lifetime of its terminal.

use std::{
    ffi::OsString,
    fs::File,
    io,
    path::{Path, PathBuf},
    process::{ExitStatus, Stdio},
    time::Duration,
};

use tokio::{
    process::Command,
    signal::windows::{ctrl_c, ctrl_close, ctrl_shutdown},
    time::{Instant, sleep_until},
};

use crate::{
    codex_arguments::{caller_environment_override, selects_server, server_config_arguments},
    windows_launch::{spawn_in_job, spawn_in_job_without_window},
};

const PREFIX: &str = "azami-codex-";
const SERVER_LOG: &str = "app-server.stderr.log";
const SAVED_LOG: &str = "azami-codex-last.stderr.log";
const STARTUP: Duration = Duration::from_secs(10);

/// What ended a launch. Both processes and their descendants are gone by then.
#[derive(Debug)]
pub(crate) enum End {
    /// The user left the Codex terminal.
    Terminal(ExitStatus),
    /// The dedicated server never listened.
    ServerStartup(ServerExit),
    /// The dedicated server stopped while the terminal was open.
    ServerRunning(ServerExit),
    /// Windows closed the console.
    ConsoleClosed,
}

#[derive(Debug)]
pub(crate) struct ServerExit {
    /// Absent when the server was still running at the startup deadline.
    pub(crate) status: Option<ExitStatus>,
    /// Where the server's own diagnostics were kept, if they could be saved.
    pub(crate) diagnostic: Option<PathBuf>,
}

/// The processes to register while the launcher still holds both of them open.
pub(crate) struct Started<'a> {
    pub(crate) socket: &'a Path,
    pub(crate) server: u32,
    pub(crate) terminal: u32,
}

/// Run a dedicated App Server and the standard Codex terminal until either ends.
///
/// `codex` starts one Codex command. `register` returns a guard that is dropped
/// after both processes stop. Each process belongs to a job that this process
/// holds, so Windows also stops them when the launcher is terminated.
pub(crate) async fn run<Registration>(
    codex: impl Fn() -> Command,
    arguments: &[OsString],
    register: impl FnOnce(Started<'_>) -> Registration,
) -> io::Result<End> {
    if selects_server(arguments) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Azami sets the Codex socket for this launch",
        ));
    }
    // Ctrl+C belongs to the terminal. Receive it here before starting Codex so
    // it does not end the launcher. Children do not inherit this handler.
    let _interrupt = ctrl_c()?;
    let mut closed = ctrl_close()?;
    let mut shutdown = ctrl_shutdown()?;

    let directory = tempfile::Builder::new().prefix(PREFIX).tempdir()?;
    let log = directory.path().join(SERVER_LOG);
    // Codex creates this directory itself and rejects one with inherited access.
    let socket = directory.path().join("socket").join("app.sock");
    let address = format!(
        "unix://{}",
        socket.to_str().ok_or(io::ErrorKind::InvalidInput)?
    );

    let mut server = None;
    let mut terminal = None;
    let mut registration = None;
    let launch = async {
        let mut command = codex();
        command
            .args(["app-server", "--listen", &address])
            .args(["-c", "thread_unload_delay_secs=2"])
            .args(server_config_arguments(arguments))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(File::create_new(&log)?);
        // Without a console of its own, the server would receive the terminal's Ctrl+C.
        let server = server.insert(spawn_in_job_without_window(command)?);
        // A job's wait also waits for descendants. Watch only the process itself
        // so that a command left behind by Codex cannot keep the launch open.
        let server = server.inner_mut();
        let deadline = Instant::now() + STARTUP;
        while std::fs::symlink_metadata(&socket).is_err() {
            let status = server.try_wait()?;
            let now = Instant::now();
            if status.is_some() || now >= deadline {
                return Ok(End::ServerStartup(ServerExit {
                    status,
                    diagnostic: None,
                }));
            }
            sleep_until((now + Duration::from_millis(15)).min(deadline)).await;
        }

        let mut command = codex();
        command
            .args(["--remote", &address])
            .args(["-c", azami_agent_runtime::CODEX_TUI_CONFIG_OVERRIDE])
            .args(
                crate::composition::CODEX_SHELL_ENVIRONMENT
                    .into_iter()
                    .filter_map(|key| {
                        std::env::var(key)
                            .ok()
                            .map(|value| caller_environment_override(key, value))
                    })
                    .flatten(),
            )
            .args(arguments);
        let terminal = terminal.insert(spawn_in_job(command)?).inner_mut();
        if let (Some(server), Some(terminal)) = (server.id(), terminal.id()) {
            registration = Some(register(Started {
                socket: &socket,
                server,
                terminal,
            }));
        }
        tokio::select! {
            biased;
            status = server.wait() => Ok(End::ServerRunning(ServerExit {
                status: Some(status?),
                diagnostic: None,
            })),
            status = terminal.wait() => Ok(End::Terminal(status?)),
        }
    };
    let mut end = tokio::select! {
        biased;
        _ = closed.recv() => Ok(End::ConsoleClosed),
        _ = shutdown.recv() => Ok(End::ConsoleClosed),
        end = launch => end,
    };
    for child in [&mut terminal, &mut server].into_iter().flatten() {
        // The leader may be gone already. Its job still holds any descendants.
        let _ = Box::into_pin(child.kill()).await;
    }
    drop(registration);
    if let Ok(End::ServerStartup(exit) | End::ServerRunning(exit)) = &mut end {
        let saved = std::env::temp_dir().join(SAVED_LOG);
        exit.diagnostic = std::fs::rename(&log, &saved).ok().map(|()| saved);
    }
    end
}

#[cfg(test)]
mod tests;
