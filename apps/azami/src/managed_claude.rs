//! Foreground ownership and launch-scoped evidence for an interactive Claude child.

use std::{
    fs::{File, OpenOptions},
    io::{self, Read as _, Write as _},
    os::{fd::AsFd as _, unix::process::CommandExt as _},
    time::Duration,
};

use azami_client::{ManagedClaudePhase, ManagedRestartStatus, ReportManagedClaudeRequest};
use nix::sys::signal::{SigSet, SigmaskHow, Signal, pthread_sigmask};
use rustix::{
    fs::{OFlags, fcntl_getfl, fcntl_setfl},
    process::{Pid, getpgrp},
    termios::{OptionalActions, Termios, isatty, tcgetattr, tcgetpgrp, tcsetattr, tcsetpgrp},
};
use serde::Deserialize;
use tokio::{
    io::AsyncReadExt as _,
    net::{UnixListener, UnixStream},
    process::{Child, Command},
    time::{Instant, timeout, timeout_at},
};
use uuid::Uuid;

const CHILD: &str = "--azami-managed-claude-child";
const HOOK: &str = "--azami-managed-claude-start";
const SOCKET_ENV: &str = "AZAMI_MANAGED_CLAUDE_START_SOCKET";
const STARTUP_BUDGET: Duration = Duration::from_secs(15);
const FRAME_BUDGET: Duration = Duration::from_millis(500);

#[derive(Debug, thiserror::Error)]
pub enum LaunchError {
    #[error("Run this command from the foreground of an interactive terminal.")]
    ForegroundRequired,
    #[error("The managed Claude launch or terminal operation failed: {0}")]
    Io(#[from] io::Error),
    #[error("The managed Claude terminal operation failed: {0}")]
    Terminal(#[from] rustix::io::Errno),
}

pub fn internal_invocation() -> Option<std::process::ExitCode> {
    let mut args = std::env::args_os().skip(1);
    match args.next()?.to_str()? {
        CHILD => Some(child_entry(args.next(), args.next())),
        HOOK if args.next().is_none() => {
            let _ = report_start();
            Some(std::process::ExitCode::SUCCESS)
        }
        _ => None,
    }
}

fn child_entry(
    uuid: Option<std::ffi::OsString>,
    settings: Option<std::ffi::OsString>,
) -> std::process::ExitCode {
    let (Some(uuid), Some(settings)) = (uuid, settings) else {
        return std::process::ExitCode::FAILURE;
    };
    if std::env::var_os(SOCKET_ENV).is_none() {
        return std::process::ExitCode::FAILURE;
    }
    let Ok(terminal) = OpenOptions::new().read(true).write(true).open("/dev/tty") else {
        return std::process::ExitCode::FAILURE;
    };
    // Wait for the parent to grant foreground ownership before Claude reads.
    let deadline = std::time::Instant::now() + FRAME_BUDGET;
    while tcgetpgrp(&terminal) != Ok(getpgrp()) {
        if std::time::Instant::now() >= deadline {
            return std::process::ExitCode::FAILURE;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let error = std::process::Command::new("claude")
        .arg("--session-id")
        .arg(uuid)
        .arg("--settings")
        .arg(settings)
        .exec();
    let _ = writeln!(io::stderr().lock(), "Could not start Claude Code: {error}");
    std::process::ExitCode::FAILURE
}

#[derive(Deserialize)]
struct StartupReport {
    hook_event_name: String,
    source: String,
    session_id: String,
}

fn report_start() -> io::Result<()> {
    let Some(path) = std::env::var_os(SOCKET_ENV) else {
        return Ok(());
    };
    let mut bytes = Vec::new();
    io::stdin().lock().take(16_385).read_to_end(&mut bytes)?;
    let report: StartupReport = serde_json::from_slice(&bytes)?;
    if report.hook_event_name != "SessionStart" || report.source != "startup" {
        return Ok(());
    }
    if Uuid::parse_str(&report.session_id).is_err() {
        return Ok(());
    }
    let mut socket = std::os::unix::net::UnixStream::connect(path)?;
    socket.set_write_timeout(Some(FRAME_BUDGET))?;
    socket.write_all(report.session_id.as_bytes())?;
    socket.shutdown(std::net::Shutdown::Write)?;
    // Keep the reporting process alive until the parent has read its peer
    // credentials and frame. Closing the stream acknowledges that read.
    socket.set_read_timeout(Some(FRAME_BUDGET))?;
    socket.read_exact(&mut [0]).or_else(|error| {
        if error.kind() == io::ErrorKind::UnexpectedEof {
            Ok(())
        } else {
            Err(error)
        }
    })
}

struct Terminal {
    tty: File,
    owner: Pid,
    original: Termios,
    stdio_flags: [Option<OFlags>; 3],
}

impl Terminal {
    fn foreground() -> Result<Self, LaunchError> {
        let tty = OpenOptions::new()
            .read(true)
            .write(true)
            .open("/dev/tty")
            .map_err(|_| LaunchError::ForegroundRequired)?;
        let owner = getpgrp();
        if tcgetpgrp(&tty)? != owner {
            return Err(LaunchError::ForegroundRequired);
        }
        let original = tcgetattr(&tty)?;
        let [stdin, stdout, stderr] = [
            io::stdin().as_fd(),
            io::stdout().as_fd(),
            io::stderr().as_fd(),
        ]
        .map(|fd| isatty(fd).then(|| fcntl_getfl(fd)).transpose());
        Ok(Self {
            tty,
            owner,
            original,
            stdio_flags: [stdin?, stdout?, stderr?],
        })
    }

    fn restore(&self) -> Result<(), LaunchError> {
        // Only this synchronous section runs with SIGTTOU blocked. The
        // waiting parent is a background process group until it reclaims TTY.
        let mut blocked = SigSet::empty();
        blocked.add(Signal::SIGTTOU);
        let mut prior = SigSet::empty();
        pthread_sigmask(SigmaskHow::SIG_BLOCK, Some(&blocked), Some(&mut prior))
            .map_err(io::Error::from)?;
        let restored = tcsetpgrp(&self.tty, self.owner)
            .and_then(|()| tcsetattr(&self.tty, OptionalActions::Now, &self.original));
        pthread_sigmask(SigmaskHow::SIG_SETMASK, Some(&prior), None).map_err(io::Error::from)?;
        restored?;
        for (fd, flags) in [
            io::stdin().as_fd(),
            io::stdout().as_fd(),
            io::stderr().as_fd(),
        ]
        .into_iter()
        .zip(self.stdio_flags)
        {
            if let Some(flags) = flags {
                fcntl_setfl(fd, flags)?;
            }
        }
        Ok(())
    }
}

struct Launch {
    child: Child,
    group: Pid,
    reports: UnixListener,
    _private: tempfile::TempDir,
}

impl Launch {
    async fn start(terminal: &Terminal, uuid: Uuid) -> Result<Self, LaunchError> {
        let executable = std::env::current_exe()?;
        let executable_text = executable.to_str().ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, "Invalid Azami executable path")
        })?;
        let private = tempfile::Builder::new()
            .prefix("azami-claude-")
            .tempdir_in("/tmp")?;
        let socket = private.path().join("start.sock");
        let reports = UnixListener::bind(&socket)?;
        let settings = serde_json::json!({
            "hooks": {"SessionStart": [{"matcher": "startup", "hooks": [{
                "type": "command",
                "command": format!("{} {HOOK}", azami_cli::quote_shell_word(executable_text)),
            }]}]}
        });
        let mut child = Command::new(executable)
            .process_group(0)
            .env(SOCKET_ENV, socket)
            .args([CHILD, &uuid.to_string(), &settings.to_string()])
            .spawn()?;
        let group = child
            .id()
            .and_then(|pid| i32::try_from(pid).ok())
            .and_then(Pid::from_raw)
            .ok_or_else(|| io::Error::other("Claude child has no process group"))?;
        if let Err(error) = tcsetpgrp(&terminal.tty, group) {
            // The helper cannot exec Claude before it has foreground control.
            let _ = child.wait().await;
            return Err(error.into());
        }
        Ok(Self {
            child,
            group,
            reports,
            _private: private,
        })
    }
}

async fn startup_verified(reports: &UnixListener, group: Pid, uuid: Uuid) -> bool {
    let deadline = Instant::now() + STARTUP_BUDGET;
    timeout_at(deadline, async {
        while let Ok((stream, _)) = reports.accept().await {
            if verify_report(stream, group, uuid).await {
                return true;
            }
        }
        false
    })
    .await
    .unwrap_or(false)
}

async fn verify_report(stream: UnixStream, group: Pid, uuid: Uuid) -> bool {
    let allowed = stream.peer_cred().ok().is_some_and(|peer| {
        peer.uid() == rustix::process::geteuid().as_raw()
            && peer
                .pid()
                .is_some_and(|pid| is_child_reporter(pid, group.as_raw_pid()))
    });
    if !allowed {
        return false;
    }
    let mut frame = Vec::new();
    matches!(
        timeout(FRAME_BUDGET, stream.take(37).read_to_end(&mut frame)).await,
        Ok(Ok(36)) if frame == uuid.to_string().as_bytes()
    )
}

fn is_child_reporter(mut process: i32, child: i32) -> bool {
    // Claude can run hooks in separate process groups. Verify ancestry while
    // the owned child and its waiting hook are still alive.
    for _ in 0..16 {
        if process == child {
            return true;
        }
        let Some(parent) = parent_pid(process) else {
            return false;
        };
        if parent <= 1 || parent == process {
            return false;
        }
        process = parent;
    }
    false
}

#[cfg(target_os = "macos")]
fn parent_pid(process: i32) -> Option<i32> {
    use proc_pidinfo::{Pid, ProcBSDInfo, proc_pidinfo};
    let information = proc_pidinfo::<ProcBSDInfo>(Pid(process.try_into().ok()?)).ok()??;
    information.pbi_ppid.0.try_into().ok()
}

#[cfg(target_os = "linux")]
fn parent_pid(process: i32) -> Option<i32> {
    // The parent PID follows the single-letter process state after the name.
    let stat = std::fs::read_to_string(format!("/proc/{process}/stat")).ok()?;
    stat.rsplit_once(')')?
        .1
        .split_whitespace()
        .nth(1)?
        .parse()
        .ok()
}

struct ManagedTerminal {
    client: azami_client::ManagedLaunchChannel,
    host: Box<dyn azami_plugin::WorkerHost>,
    pane: azami_plugin::TargetId,
    parent_id: String,
}

impl ManagedTerminal {
    async fn connect() -> Option<Self> {
        let config = crate::MemberConfiguration::capture().ok()?;
        let settings = config.resolve().ok()?;
        let origin = settings.server_url.as_ref()?.value.as_str();
        let client = crate::enrolled_worker_client(origin, 1500).ok()?;
        Some(Self {
            client: client.managed_launch_channel().await.ok()?,
            host: Box::new(crate::member_host(&settings).ok()?),
            pane: config.pane,
            parent_id: Uuid::new_v4().to_string(),
        })
    }

    async fn report(
        &self,
        session: &ObservedLaunch,
        phase: ManagedClaudePhase,
        claim: Option<&Claim>,
    ) -> Option<ManagedRestartStatus> {
        self.client
            .report(ReportManagedClaudeRequest {
                pane_id: self.pane.0.clone(),
                parent_id: self.parent_id.clone(),
                session_id: session.uuid.to_string(),
                binding_session_id: session.binding.clone(),
                phase: phase.into(),
                command_id: claim.map_or_else(String::new, |claim| claim.command.clone()),
                exited_session_id: claim
                    .map_or_else(String::new, |claim| claim.exited_binding.clone()),
                ..Default::default()
            })
            .await
            .ok()
    }

    async fn register_running(&self, uuid: Uuid, claim: Option<&Claim>) -> Option<ObservedLaunch> {
        let until = Instant::now() + STARTUP_BUDGET;
        timeout_at(until, async {
            let uuid_text = uuid.to_string();
            let mut transferred = claim.is_none();
            loop {
                if let Ok(identities) = self.host.native_sessions().await
                    && let Some(identity) = identities.into_iter().find(|identity| {
                        identity.target == self.pane
                            && identity.id == uuid_text
                            && identity.agent_label == "claude"
                    })
                {
                    let launch = ObservedLaunch {
                        uuid,
                        binding: identity.binding.0,
                    };
                    if !transferred {
                        match self
                            .report(&launch, ManagedClaudePhase::Started, claim)
                            .await
                            .as_ref()
                            .map(|response| response.phase.as_str())
                        {
                            Some("seated") => transferred = true,
                            Some("unseated") => return None,
                            _ => {}
                        }
                    }
                    if transferred
                        && self
                            .report(&launch, ManagedClaudePhase::Running, None)
                            .await
                            .is_some_and(|response| response.phase == "running")
                    {
                        return Some(launch);
                    }
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        })
        .await
        .ok()
        .flatten()
    }

    async fn await_claim(&self, exited: &ObservedLaunch) -> Claim {
        loop {
            if let Some(response) = self.report(exited, ManagedClaudePhase::Exited, None).await
                && response.phase == "claimed"
                && let (Ok(successor), Ok(_)) = (
                    Uuid::parse_str(&response.successor_session_id),
                    Uuid::parse_str(&response.command_id),
                )
                && successor != exited.uuid
            {
                return Claim {
                    exited_binding: exited.binding.clone(),
                    successor,
                    command: response.command_id,
                };
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    }

    async fn unseated(&self, claim: &Claim, phase: ManagedClaudePhase) {
        let launch = ObservedLaunch {
            uuid: claim.successor,
            binding: claim.exited_binding.clone(),
        };
        self.report(&launch, phase, Some(claim)).await;
    }
}

struct Claim {
    exited_binding: String,
    successor: Uuid,
    command: String,
}

struct ObservedLaunch {
    uuid: Uuid,
    binding: String,
}

pub async fn run() -> Result<(), LaunchError> {
    let terminal = Terminal::foreground()?;
    let mut interrupt = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt())?;
    let mut managed: Option<ManagedTerminal> = None;
    let mut claim: Option<Claim> = None;
    loop {
        let uuid = claim
            .as_ref()
            .map_or_else(Uuid::new_v4, |claim| claim.successor);
        let launched = Launch::start(&terminal, uuid).await;
        if launched.is_err()
            && let Some((managed, claim)) = managed.as_ref().zip(claim.as_ref())
        {
            managed.unseated(claim, ManagedClaudePhase::NoStart).await;
        }
        let Launch {
            mut child,
            group,
            reports,
            _private,
        } = launched?;
        let establish = async {
            let verified = startup_verified(&reports, group, uuid).await;
            drop(reports);
            if verified && managed.is_none() {
                managed = ManagedTerminal::connect().await;
            }
            let mut registered = None;
            if let Some(managed) = managed.as_ref() {
                if verified {
                    registered = managed.register_running(uuid, claim.as_ref()).await;
                }
                if registered.is_none()
                    && let Some(claim) = claim.as_ref()
                {
                    managed.unseated(claim, ManagedClaudePhase::Unseated).await;
                }
            }
            (verified, registered)
        };
        let (exit, verified, registered) = tokio::select! {
            biased;
            status = child.wait() => (status, false, None),
            (verified, registered) = establish => (child.wait().await, verified, registered),
        };
        terminal.restore()?;
        let exited_cleanly = exit?.success();
        if registered.is_none()
            && let Some((managed, claim)) = managed.as_ref().zip(claim.as_ref())
        {
            managed.unseated(claim, ManagedClaudePhase::Unseated).await;
        }
        if verified {
            writeln!(io::stderr().lock(), "Claude Code startup verified.")?;
        }
        writeln!(
            io::stderr().lock(),
            "Claude Code exited. Waiting in the same terminal. Press Ctrl+C to leave."
        )?;
        let Some((managed, registered)) =
            managed.as_ref().zip(registered.filter(|_| exited_cleanly))
        else {
            interrupt.recv().await;
            return Ok(());
        };
        claim = tokio::select! {
            biased;
            _ = interrupt.recv() => return Ok(()),
            claim = managed.await_claim(&registered) => Some(claim),
        };
    }
}

pub(super) async fn request_restart(
    args: azami_cli::member_current::RestartArgs,
    binding: &mut Option<crate::MemberConnectionBinding>,
    output: &mut dyn io::Write,
    json: bool,
    language: azami_cli::Language,
) -> Result<(), azami_cli::Failure> {
    use azami_cli::{Failure, MemberArgs, quote_shell_word, service_message};
    use azami_client::RequestManagedRestartRequest;

    let command = args
        .command_id
        .unwrap_or_else(|| Uuid::new_v4().to_string());
    if Uuid::parse_str(&command).is_err() || args.member.is_empty() {
        return Err(Failure::InvalidArguments);
    }
    let mut actor = MemberArgs {
        run: args.team.unwrap_or_default(),
        as_member: String::new(),
    };
    crate::resolve_member_selection(&mut actor, binding).await?;
    let client = crate::configured_member_client(&actor, binding).await?;
    let inspect = format!(
        "azami member restart {} --command-id={} --team={}",
        quote_shell_word(&args.member),
        quote_shell_word(&command),
        quote_shell_word(&actor.run),
    );
    let response = client
        .request_managed_restart(RequestManagedRestartRequest {
            command_id: command.clone(),
            team_id: actor.run.clone(),
            member_id: args.member.clone(),
            fresh: args.fresh,
            ..Default::default()
        })
        .await
        .map_err(|error| {
            Failure::RunWrite {
                error,
                subcommand: "member-restart",
                command_id: Some(command.clone()),
                inspect_command: Some(inspect.clone()),
            }
            .for_member(&actor)
        })?;
    if json {
        let next = matches!(response.phase.as_str(), "reserved" | "claimed").then_some(&inspect);
        return azami_cli::write_json(output, &serde_json::json!({
            "actor": {"mode": "member", "team_id": actor.run, "member_id": actor.as_member},
            "result": {
                "team_id": response.team_id,
                "member_id": response.member_id,
                "command_id": command,
                "phase": response.phase,
                "successor_member_id": (!response.successor_member_id.is_empty()).then_some(response.successor_member_id),
                "role_id": (!response.role_id.is_empty()).then_some(response.role_id),
                "next_commands": next.into_iter().collect::<Vec<_>>(),
            }
        })).map_err(Failure::OutputFailed);
    }
    writeln!(
        output,
        "{}\n{} | {} | {}",
        service_message(language, &format!("managed-restart-{}", response.phase)),
        response.team_id.escape_debug(),
        response.member_id.escape_debug(),
        command
    )
    .map_err(Failure::OutputFailed)?;
    if response.phase == "seated" {
        writeln!(
            output,
            "{} | {}",
            response.successor_member_id.escape_debug(),
            response.role_id.escape_debug()
        )
        .map_err(Failure::OutputFailed)?;
    }
    if matches!(response.phase.as_str(), "reserved" | "claimed") {
        writeln!(output, "{inspect}").map_err(Failure::OutputFailed)?;
    }
    Ok(())
}
