//! Foreground ownership and launch-scoped evidence for an interactive Claude child.

use std::{
    fs::{File, OpenOptions},
    io::{self, Read as _, Write as _},
    os::{fd::AsFd as _, unix::process::CommandExt as _},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use azami_client::{
    Client, ManagedClaudePhase, ManagedLaunchWatch, ManagedRestartStatus,
    ReportManagedClaudeRequest,
};
use azami_plugin::{
    TargetId,
    unix_process::{process_info, process_is_zombie, worker_effective_uid},
};
use nix::sys::signal::{SigSet, SigmaskHow, Signal, pthread_sigmask};
use rustix::{
    fs::{OFlags, fcntl_getfl, fcntl_setfl},
    process::{Pid, getpgrp},
    termios::{OptionalActions, Termios, isatty, tcgetattr, tcgetpgrp, tcsetattr, tcsetpgrp},
};
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _},
    net::{UnixListener, UnixStream},
    process::{Child, Command},
    sync::Mutex,
    task::JoinSet,
    time::{Instant, timeout},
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
    #[error("The managed agent launch or terminal operation failed: {0}")]
    Io(#[from] io::Error),
    #[error("The managed agent terminal operation failed: {0}")]
    Terminal(#[from] rustix::io::Errno),
    #[error("{0}")]
    CodexDiagnostic(String),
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

fn launch_session(bytes: &[u8]) -> Option<String> {
    let session = azami_cli::read_claude_launch_start(bytes)?;
    Uuid::parse_str(&session).ok()?;
    Some(session)
}

fn report_start() -> io::Result<()> {
    let Some(path) = std::env::var_os(SOCKET_ENV) else {
        return Ok(());
    };
    let mut bytes = Vec::new();
    io::stdin().lock().take(16_385).read_to_end(&mut bytes)?;
    let Some(session) = launch_session(&bytes) else {
        return Ok(());
    };
    let mut socket = std::os::unix::net::UnixStream::connect(path)?;
    socket.set_write_timeout(Some(FRAME_BUDGET))?;
    socket.write_all(session.as_bytes())?;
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

pub(crate) struct Terminal {
    tty: File,
    owner: Pid,
    original: Termios,
    stdio_flags: [Option<OFlags>; 3],
}

impl Terminal {
    pub(crate) fn foreground() -> Result<Self, LaunchError> {
        let tty = OpenOptions::new()
            .read(true)
            .write(true)
            .open("/dev/tty")
            .map_err(|_| LaunchError::ForegroundRequired)?;
        let owner = getpgrp();
        if tcgetpgrp(&tty)? != owner {
            return Err(LaunchError::ForegroundRequired);
        }
        Self::capture(tty, owner)
    }

    fn capture(tty: File, owner: Pid) -> Result<Self, LaunchError> {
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

    pub(crate) fn give_foreground_to(&self, group: Pid) -> Result<(), LaunchError> {
        Ok(tcsetpgrp(&self.tty, group)?)
    }

    pub(crate) fn suspend_foreground_job(&self, group: Pid) -> Result<(), LaunchError> {
        use rustix::process::{Signal, getpid, kill_process, kill_process_group};

        let suspended = Self::capture(self.tty.try_clone()?, self.owner)?;
        self.restore()?;
        loop {
            // The shell waits for Azami's job, not the separate foreground group.
            kill_process(getpid(), Signal::STOP)?;
            if tcgetpgrp(&self.tty)? == self.owner {
                break;
            }
        }
        suspended.restore()?;
        self.give_foreground_to(group)?;
        Ok(kill_process_group(group, Signal::CONT)?)
    }

    pub(crate) fn owns_foreground(&self) -> bool {
        tcgetpgrp(&self.tty) == Ok(self.owner)
    }

    pub(crate) fn restore(&self) -> Result<(), LaunchError> {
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
    process: Option<Process>,
    private: tempfile::TempDir,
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
            "hooks": {"SessionStart": [{"matcher": azami_cli::CLAUDE_LAUNCH_START_MATCHER, "hooks": [{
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
        let process = process_at(group.as_raw_pid()).ok();
        if let Err(error) = terminal.give_foreground_to(group) {
            // The helper cannot exec Claude before it has foreground control.
            let _ = child.wait().await;
            return Err(error);
        }
        Ok(Self {
            child,
            group,
            reports,
            process,
            private,
        })
    }
}

/// Wait for the launched conversation to report its start.
///
/// Claude holds back every hook until the user trusts a new folder, so the caller
/// ends this wait when the child exits. The Server expires a claimed restart itself.
async fn startup_verified(reports: &UnixListener, process: Option<Process>, uuid: Uuid) -> bool {
    let Some(process) = process else {
        return false;
    };
    while let Ok((stream, _)) = reports.accept().await {
        if verify_report(stream, process, uuid).await {
            return true;
        }
    }
    false
}

async fn verify_report(stream: UnixStream, child: Process, uuid: Uuid) -> bool {
    let Some(reporter) = stream.peer_cred().ok().and_then(|peer| {
        if peer.uid() != rustix::process::geteuid().as_raw() {
            return None;
        }
        child_reporter(peer.pid()?, child.pid)
    }) else {
        return false;
    };
    let mut frame = Vec::new();
    if !matches!(
        timeout(FRAME_BUDGET, stream.take(37).read_to_end(&mut frame)).await,
        Ok(Ok(36))
    ) {
        return false;
    }
    std::str::from_utf8(&frame).is_ok_and(|session| {
        azami_worker::matches_claude_session(&child, &reporter, &uuid.to_string(), session)
    })
}

fn child_reporter(mut process: i32, child: i32) -> Option<Process> {
    // Claude can run hooks in separate process groups. Verify ancestry while
    // the owned child and its waiting hook are still alive.
    for _ in 0..16 {
        let current = process_at(process).ok()?;
        if process == child {
            return Some(current);
        }
        if current.parent <= 1 || current.parent == process {
            return None;
        }
        process = current.parent;
    }
    None
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Process {
    pid: i32,
    parent: i32,
    birth: u64,
}

fn process_at(pid: i32) -> io::Result<Process> {
    let info = process_info(pid.try_into().map_err(io::Error::other)?)
        .ok_or(io::ErrorKind::InvalidData)?;
    Ok(Process {
        pid,
        parent: info.parent.try_into().map_err(io::Error::other)?,
        birth: info.generation.get(),
    })
}

fn owns_child(parent: Process, child: Process) -> bool {
    child.parent == parent.pid
        && child.birth >= parent.birth
        && parent.is_current()
        && process_at(child.pid).is_ok_and(|observed| observed == child)
}

impl Process {
    fn is_current(self) -> bool {
        process_at(self.pid).is_ok_and(|process| process.birth == self.birth)
    }

    fn has_exited(self) -> bool {
        let Ok(raw) = u32::try_from(self.pid) else {
            return false;
        };
        generation_exited(self.birth, process_info(raw), || {
            Pid::from_raw(self.pid).is_some_and(|pid| {
                match rustix::process::test_kill_process(pid) {
                    Err(rustix::io::Errno::SRCH) => true,
                    Ok(()) => worker_effective_uid().is_some_and(|uid| process_is_zombie(raw, uid)),
                    Err(_) => false,
                }
            })
        })
    }
}

fn generation_exited(
    birth: u64,
    observed: Option<azami_plugin::unix_process::ProcessInfo>,
    confirm_exit: impl FnOnce() -> bool,
) -> bool {
    match observed {
        Some(current) => current.generation.get() != birth || current.exited,
        None => confirm_exit(),
    }
}

fn relay_socket(receipt: &Path) -> PathBuf {
    receipt.with_file_name("claude.sock")
}

async fn read_frame<M: buffa::Message>(stream: &mut UnixStream) -> io::Result<M> {
    let size = stream.read_u32().await? as usize;
    if size == 0 || size > 16_384 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = vec![0; size];
    stream.read_exact(&mut bytes).await?;
    M::decode_from_slice(&bytes).map_err(io::Error::other)
}

async fn write_frame(stream: &mut UnixStream, message: &impl buffa::Message) -> io::Result<()> {
    let bytes = message.encode_to_vec();
    stream
        .write_u32(u32::try_from(bytes.len()).map_err(io::Error::other)?)
        .await?;
    stream.write_all(&bytes).await
}

pub(crate) fn worker_relay(
    receipt: &Path,
    client: &Client,
    host: Arc<dyn azami_plugin::WorkerHost>,
) -> Option<JoinSet<()>> {
    let listener = crate::managed_worker::Socket::bind(relay_socket(receipt)).ok()?;
    let client = client.clone();
    let mut relay = JoinSet::new();
    relay.spawn(async move {
        let mut parents = JoinSet::new();
        loop {
            tokio::select! {
                result = listener.accept() => {
                    if let Ok(stream) = result {
                        let client = client.clone();
                        let host = Arc::clone(&host);
                        parents.spawn(async move { let _ = relay_parent(stream, client, host.as_ref()).await; });
                    }
                }
                _ = parents.join_next(), if !parents.is_empty() => {}
            }
        }
    });
    Some(relay)
}

async fn parent_disconnected(stream: &UnixStream) -> io::Result<()> {
    loop {
        stream.readable().await?;
        match stream.try_read(&mut [0]) {
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
            Ok(0) => return Ok(()),
            Ok(_) => return Err(io::ErrorKind::InvalidData.into()),
            Err(error) => return Err(error),
        }
    }
}

async fn relay_parent(
    mut stream: UnixStream,
    client: Client,
    host: &dyn azami_plugin::WorkerHost,
) -> io::Result<()> {
    let parent = stream
        .peer_cred()?
        .pid()
        .and_then(|pid| process_at(pid).ok())
        .ok_or(io::ErrorKind::PermissionDenied)?;
    let mut child_pid = stream.read_u32().await?;
    let first = read_frame::<ReportManagedClaudeRequest>(&mut stream).await?;
    if first.phase.as_known() != Some(ManagedClaudePhase::Running) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut request = first.clone();
    let mut running: Option<(String, String, Process)> = None;
    let mut claimed: Option<ManagedRestartStatus> = None;
    let mut starting_child = None;
    let mut seated_child = None;
    let mut watch: Option<ManagedLaunchWatch> = None;
    let mut channel = None;
    loop {
        let phase = request.phase.as_known();
        if request.parent_id != first.parent_id
            || request.pane_id != first.pane_id
            || !parent.is_current()
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let previous = running.as_ref();
        let matches_claim = claimed.as_ref().is_some_and(|claim| {
            claim.command_id == request.command_id
                && claim.successor_session_id == request.session_id
        });
        match phase {
            Some(ManagedClaudePhase::Running) => {}
            Some(ManagedClaudePhase::Exited)
                if previous.is_some_and(|(uuid, binding, child)| {
                    uuid == &request.session_id
                        && child.has_exited()
                        && (azami_formation::PlainClaudeSession::parse(binding).is_none()
                            || u32::try_from(parent.pid)
                                .ok()
                                .and_then(azami_worker::claude::native_foreground)
                                .is_some_and(|(target, _)| target.0 == request.pane_id))
                }) => {}
            Some(
                ManagedClaudePhase::Started
                | ManagedClaudePhase::NoStart
                | ManagedClaudePhase::Unseated,
            ) if matches_claim => {}
            _ => return Err(io::ErrorKind::InvalidData.into()),
        }
        request.exited_session_id =
            previous.map_or_else(String::new, |(_, binding, _)| binding.clone());
        let mut verified_child = None;
        let response = tokio::select! {
            biased;
            // There is at most one outstanding frame. Readability during
            // reporting means EOF or a protocol violation.
            disconnected = parent_disconnected(&stream) => return disconnected,
            response = async {
                request.binding_session_id = match phase {
                    Some(ManagedClaudePhase::Running | ManagedClaudePhase::Started) => {
                        let Some(child) = i32::try_from(child_pid).ok().and_then(|pid| process_at(pid).ok())
                            .filter(|child| owns_child(parent, *child)) else {
                                return Some(unobserved());
                            };
                        if phase == Some(ManagedClaudePhase::Running)
                            && previous.is_some_and(|(uuid, _, old)| {
                                (uuid != &request.session_id || old != &child)
                                    && !seated_child.as_ref().is_some_and(|(uuid, new)| {
                                        uuid == &request.session_id && new == &child
                                    })
                            })
                        {
                            return Some(unobserved());
                        }
                        if phase == Some(ManagedClaudePhase::Started)
                            && starting_child.is_some_and(|known| known != child)
                        {
                            return Some(unobserved());
                        }
                        let target = azami_plugin::TargetId(request.pane_id.clone());
                        let binding = timeout(FRAME_BUDGET, async {
                            let identities = host.native_sessions_at(&target).await.ok()?;
                            let identity = identities.into_iter().find(|identity| identity.target == target
                                && identity.id == request.session_id && identity.agent_label == "claude-code")?;
                            host.is_foreground_process(&target, child_pid).await.ok()?
                                .then_some(identity.binding.0)
                        }).await.ok().flatten();
                        let Some(binding) = binding.filter(|binding| owns_child(parent, child)
                            && previous.is_none_or(|(_, old, process)| *process != child || old == binding))
                        else {
                            return Some(unobserved());
                        };
                        if phase == Some(ManagedClaudePhase::Started) {
                            starting_child = Some(child);
                        }
                        verified_child = Some(child);
                        binding
                    }
                    _ => request.exited_session_id.clone(),
                };
                if channel.is_none() {
                    channel = client.managed_launch_channel().await.ok();
                }
                let client = channel.as_ref()?;
                if watch.is_none() {
                    // Restore only a Running report already verified and accepted on
                    // this local parent connection. The parent frame is not evidence.
                    let mut registration = ReportManagedClaudeRequest {
                        pane_id: first.pane_id.clone(),
                        parent_id: first.parent_id.clone(),
                        ..Default::default()
                    };
                    if let Some((session, binding, _)) = previous {
                        registration.phase = ManagedClaudePhase::Running.into();
                        registration.session_id.clone_from(session);
                        registration.binding_session_id.clone_from(binding);
                    }
                    watch = client.watch(registration).await.ok();
                }
                let current = watch.as_mut()?;
                request.parent_connection.clone_from(&current.connection);
                tokio::select! {
                    biased;
                    () = current.closed() => None,
                    response = client.report(request.clone()) => response.ok(),
                }
            } => response,
        };
        if let Some(response) = &response {
            match response.phase.as_str() {
                "running" if phase == Some(ManagedClaudePhase::Running) => {
                    running = Some((
                        request.session_id.clone(),
                        request.binding_session_id.clone(),
                        verified_child.ok_or(io::ErrorKind::InvalidData)?,
                    ));
                }
                "claimed" if phase == Some(ManagedClaudePhase::Exited) => {
                    claimed = Some(response.clone());
                    starting_child = None;
                    seated_child = None;
                }
                "seated" if phase == Some(ManagedClaudePhase::Started) => {
                    seated_child = verified_child.map(|child| (request.session_id.clone(), child));
                }
                _ => {}
            }
        } else {
            watch = None;
            channel = None;
        }
        write_frame(&mut stream, &response.unwrap_or_else(unobserved)).await?;
        request = loop {
            // Dropping a lost Server stream does not drop the verified local
            // parent. The next frame opens a new Server subscription.
            if let Some(current) = watch.as_mut() {
                // Poll liveness before reading the next request, without
                // cancelling a partially read local frame.
                tokio::select! {
                    biased;
                    () = current.closed() => {
                        watch = None;
                        channel = None;
                        continue;
                    }
                    ready = stream.readable() => ready?,
                }
            }
            child_pid = stream.read_u32().await?;
            break read_frame(&mut stream).await?;
        };
    }
}

fn unobserved() -> ManagedRestartStatus {
    ManagedRestartStatus {
        phase: "unobserved".into(),
        ..Default::default()
    }
}

struct ManagedTerminal {
    stream: Mutex<Option<UnixStream>>,
    pane: TargetId,
    parent_id: String,
}

impl ManagedTerminal {
    async fn connect(pane: TargetId) -> Option<Self> {
        let receipt = azami_worker::hook_receipts::socket_path().ok()?;
        let stream = UnixStream::connect(relay_socket(&receipt)).await.ok()?;
        if !stream
            .peer_cred()
            .is_ok_and(|peer| peer.uid() == nix::unistd::Uid::effective().as_raw())
        {
            return None;
        }
        Some(Self {
            stream: Mutex::new(Some(stream)),
            pane,
            parent_id: Uuid::new_v4().to_string(),
        })
    }

    async fn report(
        &self,
        session: Uuid,
        phase: ManagedClaudePhase,
        claim: Option<&Claim>,
        child_pid: u32,
    ) -> Option<ManagedRestartStatus> {
        let mut stream = self.stream.lock().await;
        let mut peer = stream.take()?;
        let exchange = timeout(Duration::from_secs(6), async {
            peer.write_u32(child_pid).await?;
            write_frame(
                &mut peer,
                &ReportManagedClaudeRequest {
                    pane_id: self.pane.0.clone(),
                    parent_id: self.parent_id.clone(),
                    session_id: session.to_string(),
                    phase: phase.into(),
                    command_id: claim.map_or_else(String::new, |claim| claim.command.clone()),
                    ..Default::default()
                },
            )
            .await?;
            read_frame::<ManagedRestartStatus>(&mut peer).await
        })
        .await;
        let response = exchange.ok()?.ok()?;
        *stream = Some(peer);
        Some(response)
    }

    async fn register_running(
        &self,
        uuid: Uuid,
        claim: Option<&Claim>,
        group: Pid,
    ) -> Option<Uuid> {
        let child_pid = u32::try_from(group.as_raw_pid()).ok()?;
        let deadline = Instant::now() + STARTUP_BUDGET;
        // Finish an in-flight exchange before the parent sends its final report.
        async {
            let mut transferred = claim.is_none();
            while Instant::now() < deadline {
                if !transferred {
                    match self
                        .report(uuid, ManagedClaudePhase::Started, claim, child_pid)
                        .await?
                        .phase
                        .as_str()
                    {
                        "seated" => transferred = true,
                        "unseated" => return None,
                        _ => {}
                    }
                }
                if transferred
                    && self
                        .report(uuid, ManagedClaudePhase::Running, None, child_pid)
                        .await?
                        .phase
                        == "running"
                {
                    return Some(uuid);
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
            None
        }
        .await
    }

    async fn await_claim(&self, exited: Uuid) -> Option<Claim> {
        loop {
            let response = self
                .report(exited, ManagedClaudePhase::Exited, None, 0)
                .await?;
            if response.phase == "claimed"
                && let (Ok(successor), Ok(_)) = (
                    Uuid::parse_str(&response.successor_session_id),
                    Uuid::parse_str(&response.command_id),
                )
                && successor != exited
            {
                return Some(Claim {
                    successor,
                    command: response.command_id,
                });
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    }

    /// Report that the claimed launch has no seat. Returns whether the Server
    /// answered, because the Worker also answers while it is disconnected.
    async fn unseated(&self, claim: &Claim, phase: ManagedClaudePhase) -> bool {
        self.report(claim.successor, phase, Some(claim), 0)
            .await
            .is_some_and(|response| response.phase != "unobserved")
    }
}

struct Claim {
    successor: Uuid,
    command: String,
}

fn explain_relay_loss(claim: Option<&Claim>) -> io::Result<()> {
    let mut diagnostic = io::stderr().lock();
    writeln!(
        diagnostic,
        "Managed restart is unavailable from this terminal."
    )?;
    if let Some(claim) = claim {
        writeln!(
            diagnostic,
            "Inspect Command ID {} from the coordinator seat.",
            claim.command
        )
    } else {
        writeln!(
            diagnostic,
            "Inspect the original Command ID from the coordinator seat before requesting another restart."
        )
    }
}

struct SupervisedLaunch {
    exited_cleanly: bool,
    verified: bool,
    registered: Option<Uuid>,
    reported_loss: bool,
}

async fn supervise_launched_claude(
    (mut child, group): (Child, Pid),
    managed: &mut Option<ManagedTerminal>,
    claim: Option<&Claim>,
    uuid: Uuid,
    target: Option<&TargetId>,
    verify_startup: impl std::future::Future<Output = bool>,
    restore_terminal: impl FnOnce() -> Result<(), LaunchError>,
) -> Result<SupervisedLaunch, LaunchError> {
    let establish = async {
        let verified = verify_startup.await;
        if verified
            && managed.is_none()
            && let Some(target) = target
        {
            *managed = ManagedTerminal::connect(target.clone()).await;
        }
        let mut registered = None;
        let mut unseated_reported = false;
        if let Some(managed) = managed.as_ref() {
            if verified {
                registered = managed.register_running(uuid, claim, group).await;
            }
            if registered.is_none()
                && let Some(claim) = claim
            {
                unseated_reported = managed.unseated(claim, ManagedClaudePhase::Unseated).await;
            }
        }
        (verified, registered, unseated_reported)
    };
    let (exit, verified, registered, reported_loss, unseated_reported) = tokio::select! {
        biased;
        status = child.wait() => (status, false, None, false, false),
        (verified, registered, unseated_reported) = establish => {
            let reported_loss = if let Some((managed, claim)) = managed.as_ref().zip(claim)
                && managed.stream.lock().await.is_none()
            {
                explain_relay_loss(Some(claim))?;
                true
            } else {
                false
            };
            (
                child.wait().await,
                verified,
                registered,
                reported_loss,
                unseated_reported,
            )
        },
    };
    restore_terminal()?;
    let exited_cleanly = exit?.success();
    if !unseated_reported
        && registered.is_none()
        && let Some((managed, claim)) = managed.as_ref().zip(claim)
    {
        managed.unseated(claim, ManagedClaudePhase::Unseated).await;
    }
    Ok(SupervisedLaunch {
        exited_cleanly,
        verified,
        registered,
        reported_loss,
    })
}

pub async fn run(target: Option<TargetId>) -> Result<(), LaunchError> {
    let terminal = Terminal::foreground()?;
    let target = target.or_else(|| {
        azami_worker::claude::native_foreground(std::process::id()).map(|(target, _)| target)
    });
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
            child,
            group,
            reports,
            process,
            private,
        } = launched?;
        let verify = async move {
            let verified = startup_verified(&reports, process, uuid).await;
            drop(reports);
            drop(private);
            verified
        };
        let SupervisedLaunch {
            exited_cleanly,
            verified,
            registered,
            reported_loss,
        } = supervise_launched_claude(
            (child, group),
            &mut managed,
            claim.as_ref(),
            uuid,
            target.as_ref(),
            verify,
            || terminal.restore(),
        )
        .await?;
        if verified {
            writeln!(io::stderr().lock(), "Claude Code startup verified.")?;
        }
        if let Some(managed) = managed.as_ref()
            && managed.stream.lock().await.is_none()
        {
            if !reported_loss {
                explain_relay_loss(claim.as_ref())?;
            }
            return Ok(());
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
            claim = managed.await_claim(registered) => claim,
        };
        if claim.is_none() {
            explain_relay_loss(None)?;
            return Ok(());
        }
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
    let selector = MemberArgs {
        run: args.team.unwrap_or_default(),
        as_member: String::new(),
    };
    let (actor, proof) = crate::formation_entry::prepare_managed_restart(
        &selector,
        &args.member,
        &command,
        args.fresh,
        binding,
    )
    .await?;
    let inspect = format!(
        "azami member move {} --fresh --command-id={} --team={}",
        quote_shell_word(&args.member),
        quote_shell_word(&command),
        quote_shell_word(&actor.run),
    );
    use azami_client::formation_entry::{
        execute_formation_entry_request::Command as WireCommand,
        execute_formation_entry_response::Result as WireResult,
    };
    let result = proof
        .execute(WireCommand::from(RequestManagedRestartRequest {
            command_id: command.clone(),
            team_id: actor.run.clone(),
            member_id: args.member.clone(),
            fresh: args.fresh,
            ..Default::default()
        }))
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
    let WireResult::ManagedRestart(response) = result else {
        return Err(
            Failure::MemberConnection(azami_client::ClientError::ProtocolIncompatible)
                .for_member(&actor),
        );
    };
    let next: Vec<_> = matches!(response.phase.as_str(), "reserved" | "claimed")
        .then_some(inspect.as_str())
        .into_iter()
        .collect();
    if json {
        return azami_cli::write_json(output, &serde_json::json!({
            "actor": {"mode": "member", "team_id": actor.run, "member_id": actor.as_member},
            "result": {
                "team_id": response.team_id,
                "member_id": response.member_id,
                "command_id": command,
                "phase": response.phase,
                "successor_member_id": (!response.successor_member_id.is_empty()).then_some(response.successor_member_id),
                "role_id": (!response.role_id.is_empty()).then_some(response.role_id),
                "next_commands": next,
                "message": service_message(language, &format!("managed-restart-{}", response.phase)),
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
    for command in next {
        writeln!(output, "{command}").map_err(Failure::OutputFailed)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_session_start_and_resume_require_a_concrete_conversation() {
        let session = Uuid::new_v4().to_string();
        let hook = |event: &str, source: &str, id: &str| {
            serde_json::json!({"hook_event_name": event, "source": source, "session_id": id})
                .to_string()
        };
        for source in ["startup", "resume"] {
            let payload = hook("SessionStart", source, &session);
            assert_eq!(
                launch_session(payload.as_bytes()),
                Some(session.clone()),
                "{source}"
            );
        }
        for (event, source, id) in [
            ("SessionStart", "clear", session.as_str()),
            ("SessionStart", "fork", session.as_str()),
            ("UserPromptSubmit", "startup", session.as_str()),
            ("SessionStart", "resume", ""),
            ("SessionStart", "startup", "unknown"),
        ] {
            assert!(launch_session(hook(event, source, id).as_bytes()).is_none());
        }
    }

    #[tokio::test]
    async fn a_start_report_requires_the_current_launch_and_conversation() {
        let stem = tempfile::tempdir_in("/tmp").unwrap();
        let path = stem.path().join("start");
        let reports = UnixListener::bind(&path).unwrap();
        let current = process_at(i32::try_from(std::process::id()).unwrap()).unwrap();
        let stale = Process {
            birth: current.birth - 1,
            ..current
        };
        let session = Uuid::new_v4();
        for (launch, report, accepted) in [
            (current, session, true),
            (current, Uuid::new_v4(), false),
            (stale, session, false),
        ] {
            let mut hook = UnixStream::connect(&path).await.unwrap();
            hook.write_all(report.to_string().as_bytes()).await.unwrap();
            hook.shutdown().await.unwrap();
            let (stream, _) = reports.accept().await.unwrap();
            assert_eq!(verify_report(stream, launch, session).await, accepted);
        }
    }

    fn observed(generation: u64) -> Option<azami_plugin::unix_process::ProcessInfo> {
        Some(azami_plugin::unix_process::ProcessInfo {
            uid: 0,
            generation: generation.try_into().unwrap(),
            parent: 1,
            exited: false,
        })
    }

    #[test]
    fn living_child_preserves_its_launch() {
        assert!(!generation_exited(10, observed(10), || unreachable!()));
    }

    #[test]
    fn absent_pid_or_a_new_generation_proves_exit() {
        assert!(generation_exited(10, observed(11), || unreachable!()));
        assert!(generation_exited(10, None, || true));
    }

    #[test]
    fn failed_process_observation_without_confirmed_absence_preserves_the_launch() {
        assert!(!generation_exited(10, None, || false));
    }

    #[test]
    fn an_unreaped_child_can_report_its_launch_exited() {
        use rustix::process::{WaitId, WaitIdOptions, test_kill_process, waitid};

        let mut child = std::process::Command::new("/bin/sleep")
            .arg("60")
            .spawn()
            .unwrap();
        let pid = i32::try_from(child.id()).unwrap();
        let process = process_at(pid).unwrap();
        let raw = Pid::from_raw(pid).unwrap();
        child.kill().unwrap();
        let exited = waitid(
            WaitId::Pid(raw),
            WaitIdOptions::EXITED | WaitIdOptions::NOWAIT,
        )
        .unwrap()
        .is_some();
        let pid_exists = test_kill_process(raw).is_ok();
        let detected = process.has_exited();
        child.wait().unwrap();
        assert!(exited);
        assert!(pid_exists);
        assert!(detected);
    }

    async fn receive_report(peer: &mut UnixStream) -> ReportManagedClaudeRequest {
        peer.read_u32().await.unwrap();
        read_frame(peer).await.unwrap()
    }

    #[derive(Clone, Copy, PartialEq)]
    enum LateReport {
        Current,
        OtherConversation,
        None,
    }

    /// Supervise a launch whose first report arrives after the startup budget.
    /// Returns what was registered and whether the start socket is gone.
    async fn supervise_late_report(
        late: LateReport,
        claim: Option<Claim>,
    ) -> (SupervisedLaunch, Uuid, bool) {
        let private = tempfile::tempdir_in("/tmp").unwrap();
        let path = private.path().join("start.sock");
        let reports = UnixListener::bind(&path).unwrap();
        let (socket, mut worker) = UnixStream::pair().unwrap();
        let answers = socket.as_fd().try_clone_to_owned().unwrap();
        let mut managed = Some(ManagedTerminal {
            stream: Mutex::new(Some(socket)),
            pane: azami_plugin::TargetId("fixture".into()),
            parent_id: Uuid::new_v4().to_string(),
        });
        let mut child = Command::new("/bin/cat")
            .stdin(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let stdin = child.stdin.take();
        let group = Pid::from_raw(i32::try_from(child.id().unwrap()).unwrap()).unwrap();
        let session = claim
            .as_ref()
            .map_or_else(Uuid::new_v4, |claim| claim.successor);
        let command = claim.as_ref().map(|claim| claim.command.clone());
        // The test process sends the report, so it stands in for the hook.
        let process = process_at(i32::try_from(std::process::id()).unwrap()).ok();
        let verify = async move {
            let verified = startup_verified(&reports, process, session).await;
            drop(reports);
            drop(private);
            verified
        };
        let conversation = async {
            tokio::time::pause();
            tokio::time::advance(STARTUP_BUDGET * 4).await;
            tokio::time::resume();
            // Let an expired launcher drop its socket before the report arrives.
            for _ in 0..8 {
                tokio::task::yield_now().await;
            }
            let report = match late {
                LateReport::Current => Some(session),
                LateReport::OtherConversation => Some(Uuid::new_v4()),
                LateReport::None => None,
            };
            if let Some(report) = report
                && let Ok(mut hook) = UnixStream::connect(&path).await
            {
                hook.write_all(report.to_string().as_bytes()).await.unwrap();
                hook.shutdown().await.unwrap();
                // The launcher closes the stream after it has read the report.
                let _ = hook.read(&mut [0]).await;
                let accepted = command
                    .is_some()
                    .then_some((ManagedClaudePhase::Started, "seated"))
                    .into_iter()
                    .chain([(ManagedClaudePhase::Running, "running")])
                    .filter(|_| late == LateReport::Current);
                for (expected, answer) in accepted {
                    let report = receive_report(&mut worker).await;
                    assert_eq!(report.phase.as_known(), Some(expected));
                    assert_eq!(report.session_id, session.to_string());
                    let response = ManagedRestartStatus {
                        phase: answer.into(),
                        ..Default::default()
                    };
                    write_frame(&mut worker, &response).await.unwrap();
                }
                // An exit seen before the last answer would hide the registration.
                while rustix::io::ioctl_fionread(&answers).unwrap() > 0 {
                    tokio::task::yield_now().await;
                }
            }
            drop(stdin);
        };
        let launch = supervise_launched_claude(
            (child, group),
            &mut managed,
            claim.as_ref(),
            session,
            None,
            verify,
            || Ok(()),
        );
        // Allow ten seconds beyond the clock advance above.
        let (launched, ()) = timeout(STARTUP_BUDGET * 4 + Duration::from_secs(10), async {
            tokio::join!(launch, conversation)
        })
        .await
        .expect("the launcher kept waiting after Claude exited");
        (launched.unwrap(), session, !path.exists())
    }

    async fn assert_late_report_registers(claim: Option<Claim>) {
        let (launched, session, socket_removed) =
            supervise_late_report(LateReport::Current, claim).await;
        assert!(launched.verified);
        assert_eq!(launched.registered, Some(session));
        assert!(socket_removed);
    }

    #[tokio::test]
    async fn a_start_report_after_folder_trust_still_registers_the_launch() {
        assert_late_report_registers(None).await;
    }

    #[tokio::test]
    async fn a_late_start_report_still_seats_a_claimed_restart() {
        assert_late_report_registers(Some(Claim {
            successor: Uuid::new_v4(),
            command: Uuid::new_v4().to_string(),
        }))
        .await;
    }

    #[tokio::test]
    async fn waiting_for_a_start_report_ends_with_the_child() {
        for late in [LateReport::OtherConversation, LateReport::None] {
            let (launched, _, socket_removed) = supervise_late_report(late, None).await;
            assert!(!launched.verified);
            assert_eq!(launched.registered, None);
            assert!(socket_removed);
        }
    }

    #[tokio::test]
    async fn cancelled_launch_exchange_closes_the_socket_before_an_unseated_report() {
        for child_exits in [false, true] {
            let (socket, mut worker) = UnixStream::pair().unwrap();
            let launcher = ManagedTerminal {
                stream: Mutex::new(Some(socket)),
                pane: azami_plugin::TargetId("fixture".into()),
                parent_id: Uuid::new_v4().to_string(),
            };
            let claim = Claim {
                successor: Uuid::new_v4(),
                command: Uuid::new_v4().to_string(),
            };
            let mut child = Command::new("/bin/cat")
                .stdin(std::process::Stdio::piped())
                .kill_on_drop(true)
                .spawn()
                .unwrap();
            let stdin = child.stdin.take();
            let (sent, received) = tokio::sync::oneshot::channel();
            let worker_side = async {
                let started = receive_report(&mut worker).await;
                assert_eq!(started.phase.as_known(), Some(ManagedClaudePhase::Started));
                assert_eq!(started.command_id, claim.command);
                sent.send(()).unwrap();
                if child_exits {
                    drop(stdin);
                }
                assert_eq!(
                    worker.read_u8().await.unwrap_err().kind(),
                    io::ErrorKind::UnexpectedEof
                );
            };
            let launch_side = async {
                let exchange = launcher.report(
                    claim.successor,
                    ManagedClaudePhase::Started,
                    Some(&claim),
                    123,
                );
                tokio::select! {
                    _ = async {
                        received.await.unwrap();
                        if child_exits {
                            assert!(child.wait().await.unwrap().success());
                        } else {
                            tokio::time::sleep(Duration::from_millis(1)).await;
                        }
                    } => {}
                    _ = exchange => panic!("Worker has not replied"),
                }
                assert!(launcher.stream.lock().await.is_none());
                launcher
                    .unseated(&claim, ManagedClaudePhase::Unseated)
                    .await;
            };
            timeout(Duration::from_secs(3), async {
                tokio::join!(worker_side, launch_side)
            })
            .await
            .expect("the cancelled exchange closed the connection");
        }
    }

    #[tokio::test]
    async fn disconnected_worker_ends_claim_waiting_without_another_exchange() {
        let (socket, worker) = UnixStream::pair().unwrap();
        let launcher = ManagedTerminal {
            stream: Mutex::new(Some(socket)),
            pane: azami_plugin::TargetId("fixture".into()),
            parent_id: Uuid::new_v4().to_string(),
        };
        drop(worker);
        let claim = timeout(Duration::from_secs(1), launcher.await_claim(Uuid::new_v4()))
            .await
            .expect("the launcher stopped waiting for the replaced Worker");
        assert!(claim.is_none());
        assert!(launcher.stream.lock().await.is_none());
    }

    #[tokio::test]
    async fn claimed_launch_reports_unseated_until_the_server_answers() {
        for (establish_finishes_first, answers) in [
            (true, ["unseated"].as_slice()),
            (false, ["unseated"].as_slice()),
            // The Worker answers alone while its Server connection is down.
            (true, ["unobserved", "unseated"].as_slice()),
        ] {
            let (socket, mut worker) = UnixStream::pair().unwrap();
            let mut managed = Some(ManagedTerminal {
                stream: Mutex::new(Some(socket)),
                pane: azami_plugin::TargetId("fixture".into()),
                parent_id: Uuid::new_v4().to_string(),
            });
            let claim = Claim {
                successor: Uuid::new_v4(),
                command: Uuid::new_v4().to_string(),
            };
            let mut child = Command::new("/bin/cat")
                .stdin(std::process::Stdio::piped())
                .kill_on_drop(true)
                .spawn()
                .unwrap();
            let pid = Pid::from_raw(i32::try_from(child.id().unwrap()).unwrap()).unwrap();
            let mut stdin = child.stdin.take();
            let (unseated_tx, unseated_rx) = tokio::sync::oneshot::channel();
            let expected = (claim.command.clone(), claim.successor.to_string());
            let worker_side = async move {
                let mut unseated = 0usize;
                let mut notify = Some(unseated_tx);
                while let Ok(child_pid) = worker.read_u32().await {
                    let report: ReportManagedClaudeRequest = read_frame(&mut worker).await.unwrap();
                    assert_eq!(child_pid, 0);
                    assert_eq!(report.phase.as_known(), Some(ManagedClaudePhase::Unseated));
                    assert_eq!(report.command_id, expected.0);
                    assert_eq!(report.session_id, expected.1);
                    unseated += 1;
                    write_frame(
                        &mut worker,
                        &ManagedRestartStatus {
                            phase: answers[unseated - 1].into(),
                            command_id: report.command_id,
                            ..Default::default()
                        },
                    )
                    .await
                    .unwrap();
                    if let Some(notify) = notify.take() {
                        let _ = notify.send(());
                    }
                }
                unseated
            };
            let supervise_side = async {
                let release_child = async {
                    if establish_finishes_first {
                        unseated_rx.await.unwrap();
                    }
                    drop(stdin.take());
                };
                let supervise = async {
                    let verify = async {
                        if establish_finishes_first {
                            false
                        } else {
                            std::future::pending::<bool>().await
                        }
                    };
                    let outcome = supervise_launched_claude(
                        (child, pid),
                        &mut managed,
                        Some(&claim),
                        claim.successor,
                        None,
                        verify,
                        || Ok(()),
                    )
                    .await
                    .unwrap();
                    assert!(outcome.exited_cleanly);
                    assert!(!outcome.verified);
                    assert!(outcome.registered.is_none());
                    assert!(!outcome.reported_loss);
                    drop(managed);
                };
                tokio::join!(release_child, supervise);
            };
            let (unseated, ()) = timeout(Duration::from_secs(3), async {
                tokio::join!(worker_side, supervise_side)
            })
            .await
            .expect("claimed unseated supervision completed within budget");
            assert_eq!(
                unseated,
                answers.len(),
                "Unseated reports sent when establish_finishes_first={establish_finishes_first}"
            );
        }
    }

    /// A claimed restart whose Worker side settles reports in a real Ledger.
    struct ClaimedRestart {
        storage: Arc<azami_storage::Storage>,
        worker_digest: [u8; 32],
        team: azami_formation::RunId,
        leader_binding: azami_formation::SeatBinding,
        member_binding: azami_formation::SeatBinding,
    }

    const RESTART_ORIGIN: &str = "http://127.0.0.1:8000";

    impl ClaimedRestart {
        async fn new(database_url: &str) -> Self {
            use azami_application::{InitialSeating, SeatingCommand};
            use azami_formation::{
                FormationDefinition, MemberId, RoleId, RunId, RunStart, SeatBinding, SeatingActor,
                SeatingChange,
            };
            use azami_storage::{MigrationMode, Storage, test_fixtures::seed_enrolled_worker};

            let storage = Arc::new(Storage::connect(database_url).await.unwrap());
            storage.migrate(MigrationMode::Explicit).await.unwrap();
            let _reader = storage.register_ledger_reader().await.unwrap();
            let suffix = Uuid::new_v4();
            let mut worker_digest = [0; 32];
            worker_digest[..16].copy_from_slice(suffix.as_bytes());
            let node = format!("node-{suffix}");
            seed_enrolled_worker(&storage, &node, RESTART_ORIGIN, &worker_digest)
                .await
                .unwrap();
            let team = RunId(format!("run:managed-unseated-{suffix}"));
            let binding = |pane: &str| SeatBinding {
                window_id: None,
                node_id: node.clone(),
                pane_id: pane.into(),
                session_id: format!("{pane}-session"),
            };
            let leader_binding = binding("lead");
            let member_binding = binding("member");
            azami_application::RunLifecycle::new(Arc::clone(&storage))
                .start_with_seating(
                    &SeatingCommand {
                        run: &team,
                        command_id: &format!("start-{suffix}"),
                        occurred_at: 1,
                        actor: &SeatingActor::Operator {
                            operator_id: "operator".into(),
                        },
                    },
                    InitialSeating {
                        start: RunStart {
                            definition: FormationDefinition::from_toml(
                                "version = 1\nid = 'team'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'work'\n",
                            )
                            .unwrap(),
                            definition_digest: "fixture".into(),
                            azami_version: "0.0.3".into(),
                            policy_version: "1".into(),
                            enrolled_create: None,
                        },
                        operator_id: "operator".into(),
                        communication_tag: None,
                        source_run: None,
                        seats: vec![
                            SeatingChange::Add {
                                role: RoleId("lead".into()),
                                member: MemberId("leader".into()),
                                binding: leader_binding.clone(),
                            },
                            SeatingChange::Add {
                                role: RoleId("work".into()),
                                member: MemberId("worker".into()),
                                binding: member_binding.clone(),
                            },
                        ],
                    },
                    |_| true,
                )
                .await
                .unwrap();
            Self {
                storage,
                worker_digest,
                team,
                leader_binding,
                member_binding,
            }
        }

        /// Abandon one replacement, returning its reports, writers and elapsed time.
        async fn abandon(&self, establish_finishes_first: bool) -> (usize, usize, Duration) {
            use azami_formation::MemberId;
            use azami_storage::managed_restart::{ExitedLaunch, RestartIntent};

            let (socket, mut worker) = UnixStream::pair().unwrap();
            let parent_id = Uuid::new_v4().to_string();
            let mut managed = Some(ManagedTerminal {
                stream: Mutex::new(Some(socket)),
                pane: TargetId(self.member_binding.pane_id.clone()),
                parent_id: parent_id.clone(),
            });
            let claim = Claim {
                successor: Uuid::new_v4(),
                command: Uuid::new_v4().to_string(),
            };
            let launch = ExitedLaunch {
                parent: parent_id,
                session: self.member_binding.session_id.clone(),
            };
            let successor = claim.successor.to_string();
            let credential = (RESTART_ORIGIN, &self.worker_digest);
            let node = &self.member_binding.node_id;
            self.storage
                .managed_restart_request(
                    (&claim.command, &MemberId("worker".into())),
                    (
                        &self.team,
                        &MemberId("leader".into()),
                        &self.leader_binding,
                        credential,
                    ),
                    Some(RestartIntent {
                        origin: RESTART_ORIGIN,
                        successor_session: &successor,
                        successor_member: &format!("member-{}", claim.command),
                    }),
                    None,
                    |_| Ok(launch.clone()),
                    |_| Ok(()),
                )
                .await
                .unwrap()
                .unwrap();
            let claimed = self
                .storage
                .claim_managed_restart(
                    (node, &self.member_binding.pane_id),
                    credential,
                    &launch,
                    |_, _| async { Some(()) },
                )
                .await
                .unwrap()
                .unwrap();
            assert_eq!(claimed.phase, "claimed");

            let mut child = Command::new("/bin/cat")
                .stdin(std::process::Stdio::piped())
                .kill_on_drop(true)
                .spawn()
                .unwrap();
            let pid = Pid::from_raw(i32::try_from(child.id().unwrap()).unwrap()).unwrap();
            let stdin = child.stdin.take();
            let (settled_tx, settled_rx) = tokio::sync::oneshot::channel();
            let worker_side = async {
                let mut reports = 0;
                let mut settled_tx = Some(settled_tx);
                while worker.read_u32().await.is_ok() {
                    let report: ReportManagedClaudeRequest = read_frame(&mut worker).await.unwrap();
                    assert_eq!(report.phase.as_known(), Some(ManagedClaudePhase::Unseated));
                    reports += 1;
                    let saved = self
                        .storage
                        .finish_managed_restart_unseated(
                            node,
                            credential,
                            (&report.command_id, &launch, &report.session_id),
                            false,
                            || true,
                        )
                        .await
                        .unwrap();
                    assert_eq!(saved.phase, "unseated");
                    write_frame(
                        &mut worker,
                        &ManagedRestartStatus {
                            phase: saved.phase,
                            command_id: saved.command_id,
                            ..Default::default()
                        },
                    )
                    .await
                    .unwrap();
                    if let Some(settled) = settled_tx.take() {
                        let _ = settled.send(());
                    }
                }
                reports
            };
            let supervise = async {
                let release = async {
                    if establish_finishes_first {
                        settled_rx.await.unwrap();
                    }
                    drop(stdin);
                };
                let verify = async {
                    if !establish_finishes_first {
                        std::future::pending::<()>().await;
                    }
                    false
                };
                let supervised = supervise_launched_claude(
                    (child, pid),
                    &mut managed,
                    Some(&claim),
                    claim.successor,
                    None,
                    verify,
                    || Ok(()),
                );
                let ((), outcome) = tokio::join!(release, supervised);
                let outcome = outcome.unwrap();
                assert!(outcome.exited_cleanly);
                assert!(outcome.registered.is_none());
                drop(managed);
            };
            let started = Instant::now();
            let ((reports, ()), writers) =
                azami_storage::test_fixtures::count_writer_acquisitions(async {
                    tokio::join!(worker_side, supervise)
                })
                .await;
            (reports, writers, started.elapsed())
        }
    }

    async fn assert_abandoned_restart_settles_once(database_url: &str) {
        let restart = ClaimedRestart::new(database_url).await;
        for establish_finishes_first in [true, false] {
            let (reports, writers, _) = restart.abandon(establish_finishes_first).await;
            assert_eq!(
                (reports, writers),
                (1, 1),
                "Unseated (reports, Ledger writers) when establish_finishes_first={establish_finishes_first}"
            );
        }
    }

    #[tokio::test]
    async fn abandoned_restart_settles_once_in_the_ledger() {
        let sqlite = azami_storage::test_fixtures::SqliteFixture::new()
            .await
            .unwrap();
        assert_abandoned_restart_settles_once(sqlite.url()).await;
    }

    #[tokio::test]
    #[ignore = "requires a disposable PostgreSQL cluster"]
    async fn postgres_abandoned_restart_settles_once_in_the_ledger() {
        let database = azami_storage::PostgresDatabase::create().await.unwrap();
        assert_abandoned_restart_settles_once(database.url()).await;
    }
}
