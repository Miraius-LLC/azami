//! Run Claude Code in the user's console and keep its launch registered while it lives.

use std::{convert::Infallible, process::ExitStatus};

use azami_plugin::windows_process::{LocalPipe, Process, image};
use tokio::process::Command;
use winsafe::{HSTD, co};

use super::*;
use crate::{
    windows_launch::{
        Listener, connect, listen, parent_processes, remove_inherited_identity, write_frame,
    },
    windows_registration::{LaunchClaim, NamedProcess, ProviderClaim},
};

/// The executables and entry arguments of one launch.
struct Programs<'a> {
    claude: &'a Path,
    /// Arguments before the ones this launch adds.
    claude_arguments: &'a [&'a str],
    /// Arguments that select the start hook entry in the current executable.
    hook_arguments: &'a [&'a str],
}

/// Start Claude Code and wait for it alone.
///
/// Claude Code can leave a development server running on purpose, so neither the wait nor
/// the exit covers its descendants.
async fn run(programs: Programs<'_>, worker: &Path) -> Result<ExitStatus, LaunchError> {
    let azami = std::env::current_exe()?;
    let azami_image = image(&azami)?;
    let claude_image = image(programs.claude)?;
    let azami = azami
        .to_str()
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?;
    let pipe = format!(r"\\.\pipe\azami-claude-{}", Uuid::new_v4());
    let starts = listen(Path::new(&pipe))?;
    let conversation = Uuid::new_v4();

    let mut command = Command::new(programs.claude);
    remove_inherited_identity(&mut command);
    command
        // A launch from inside Claude Code is a separate conversation.
        .env_remove("CLAUDECODE")
        .env_remove("CLAUDE_CODE_SESSION_ID")
        .args(programs.claude_arguments)
        .args(launch_arguments(
            conversation,
            launch_settings(azami, programs.hook_arguments, &pipe),
        ));
    // A handler keeps this process alive on Ctrl+C. Ignoring the signal instead would be
    // inherited, and Claude Code would ignore it too.
    let _interrupts = tokio::signal::windows::ctrl_c()?;
    let console = ConsoleModes::read();
    let mut child = command.spawn()?;
    // The child handle keeps this process ID from being reused.
    let claude = child.id().and_then(|pid| Process::open(pid).ok());
    let registration = async {
        if let Some(claude) = &claude {
            let agent = NamedProcess {
                pid: claude.pid,
                image: claude_image,
            };
            // Losing the registration leaves the user's session as it is.
            let _ =
                hold_registration(starts, claude, agent, conversation, (worker, azami_image)).await;
        }
        std::future::pending::<Infallible>().await
    };
    let status = tokio::select! {
        biased;
        status = child.wait() => status,
        never = registration => match never {},
    };
    console.restore();
    Ok(status?)
}

/// Register the confirmed conversation and hold it until the Worker disconnects.
async fn hold_registration(
    starts: Listener,
    claude: &Process,
    agent: NamedProcess,
    conversation: Uuid,
    (worker, azami_image): (&Path, (u64, u64)),
) -> io::Result<()> {
    let launch = (claude.pid, claude.birth);
    conversation_started(
        async || {
            let hook = starts.accept().await?;
            let reported_by_claude = started_by(claude, &hook).unwrap_or(false);
            Ok((hook, reported_by_claude.then_some(launch)))
        },
        &launch,
        conversation,
    )
    .await?;
    drop(starts);

    let mut registration = connect(worker, azami_image).await?;
    let claim = LaunchClaim {
        id: *Uuid::new_v4().as_bytes(),
        agent,
        provider: ProviderClaim::Claude {
            startup_conversation: *conversation.as_bytes(),
        },
    };
    write_frame(&mut registration, &claim).await?;
    while registration.read_u8().await.is_ok() {}
    Ok(())
}

/// Check that the connected process descends from Claude Code while it waits.
fn started_by(claude: &Process, hook: &LocalPipe) -> io::Result<bool> {
    let reporter = Process::peer(hook)?;
    // Read the process list only after the reporter is held open.
    let parents = parent_processes()?;
    Ok(reporter.descends_from(claude, |pid| parents.get(&pid).copied()))
}

/// The entry Claude Code runs when its first conversation starts.
async fn report_start(pipe: &Path) -> io::Result<()> {
    let mut input = Vec::new();
    io::stdin().lock().take(16_385).read_to_end(&mut input)?;
    let launcher = connect(pipe, image(&std::env::current_exe()?)?).await?;
    report_conversation(launcher, &input).await
}

/// The console settings that Claude Code may leave changed when it stops abruptly.
struct ConsoleModes([(co::STD_HANDLE, Option<co::CONSOLE>); 2]);

impl ConsoleModes {
    fn read() -> Self {
        Self(
            [co::STD_HANDLE::INPUT, co::STD_HANDLE::OUTPUT].map(|which| {
                let mode = with_standard_handle(which, |handle| handle.GetConsoleMode().ok());
                (which, mode.flatten())
            }),
        )
    }

    fn restore(&self) {
        for &(which, mode) in &self.0 {
            if let Some(mode) = mode {
                with_standard_handle(which, |handle| handle.SetConsoleMode(mode).ok());
            }
        }
    }
}

fn with_standard_handle<T>(which: co::STD_HANDLE, read: impl FnOnce(&HSTD) -> T) -> Option<T> {
    let mut handle = HSTD::GetStdHandle(which).ok()?;
    let result = read(&handle);
    // The guard would close this process's own standard handle.
    let _ = handle.leak();
    Some(result)
}

#[cfg(test)]
mod tests;
