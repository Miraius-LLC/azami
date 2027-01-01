//! Bind receiver-side Antigravity status to locally verified process facts.

mod notice;

#[cfg(test)]
pub(crate) use notice::hold_untaken_task;
pub(crate) use notice::{
    ExistingNotice, NoticeReservationError, connect_notice_worker, reconcile_original_notice,
    recovery_notice, reserve_notice, retire_notice_worker, withdraw_unclaimed_notices,
};
pub use notice::{reply_to_invocation, take_response, write_response};

use std::{
    collections::{BTreeMap, HashMap},
    fs::{DirBuilder, File, Metadata, OpenOptions},
    io::{self, Read as _, Write as _},
    net::SocketAddrV4,
    num::NonZeroU64,
    os::unix::fs::{DirBuilderExt as _, MetadataExt as _, OpenOptionsExt as _},
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
    time::{Duration, SystemTime},
};

use azami_agent_runtime::{AgentDefinition, agy::StatusObservation, bundled_definitions};
use azami_plugin::{
    PaneObservation, SessionId, SessionObservation, TargetId,
    claude_process::{is_native_agent, process_arguments, process_ids},
    unix_process::{LaunchState, launch_state, process_info, worker_effective_uid},
    worker::{NativeSessionIdentity, TargetKind, TerminalHost},
};
use rustix::fs::{self as unix, AtFlags, Dir, FileType, Mode, OFlags};
use tokio::time::{Instant, timeout, timeout_at};

use super::{process_terminal, shared};

fn shared_runtime() -> Option<&'static AgentDefinition> {
    static RUNTIME: LazyLock<Option<AgentDefinition>> = LazyLock::new(|| {
        let mut definitions = bundled_definitions()
            .ok()?
            .into_iter()
            .filter(|definition| definition.shared_server_conversations);
        let runtime = definitions.next()?;
        definitions.next().is_none().then_some(runtime)
    });
    RUNTIME.as_ref()
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SharedReceiver {
    pub target: TargetId,
    pub conversation: Option<String>,
    receiver: shared::Process,
    connection: Option<SharedAttachment>,
    fresh_window: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct SharedAttachment {
    daemon: shared::Process,
    peer: SocketAddrV4,
}

/// What the receiver reports about its turn, for display and readiness.
#[derive(Clone, Copy, Eq, PartialEq)]
enum Activity {
    Working,
    Idle,
    /// Ready for input, although none of the current model's quota remains.
    QuotaExhausted,
}

impl Activity {
    fn as_str(self) -> &'static str {
        match self {
            Self::Working => "working",
            Self::Idle => "idle",
            Self::QuotaExhausted => "quota_exhausted",
        }
    }
}

impl SharedReceiver {
    pub fn attached(&self) -> bool {
        self.connection.is_some()
    }

    fn observation(&self, runtime: &AgentDefinition, activity: Activity) -> PaneObservation {
        PaneObservation {
            alternate_target_id: None,
            kind: if !self.attached() {
                TargetKind::DisconnectedSharedTerminal
            } else if self.conversation.is_some() || self.fresh_window {
                TargetKind::AttachedSharedTerminal
            } else {
                TargetKind::NativeTerminal
            },
            window_id: Some(self.target.0.clone()),
            target: self.target.clone(),
            workspace_id: None,
            label: Some(format!("{} ({})", runtime.display_name, self.receiver.pid)),
            session: self
                .conversation
                .as_ref()
                .map(|session| SessionObservation {
                    id: SessionId(session.clone()),
                    agent_label: Some(runtime.id.as_str().into()),
                    activity: Some(activity.as_str().into()),
                    window_rebind_verified: false,
                    ended_predecessor: None,
                }),
        }
    }

    pub(crate) fn into_delivery_identity(self) -> Option<NativeSessionIdentity> {
        self.connection?;
        let id = self.conversation?;
        Some(NativeSessionIdentity {
            target: self.target,
            binding: SessionId(id.clone()),
            agent_label: shared_runtime()?.id.as_str().into(),
            id,
        })
    }

    pub(crate) async fn sender_location(&self) -> Option<(PathBuf, PathBuf)> {
        let receiver = self.receiver;
        tokio::task::spawn_blocking(move || {
            let uid = worker_effective_uid()?;
            if shared::Process::read(receiver.pid, uid) != Some(receiver) {
                return None;
            }
            let program = process_arguments(receiver.pid)?.into_iter().next()?;
            let program = PathBuf::from(program);
            let executable = if program.is_absolute() && program.is_file() {
                program
            } else {
                let path = std::env::var_os("PATH")?;
                let runtime = shared_runtime()?.id.as_str();
                std::env::split_paths(&path)
                    .filter(|path| path.is_absolute())
                    .map(|path| path.join(runtime))
                    .find(|path| path.is_file())?
            };
            let directory = receiver_directory(receiver.pid)?;
            Some((executable, directory))
        })
        .await
        .ok()?
    }

    pub(crate) fn sender_server(&self) -> Option<(u32, SocketAddrV4)> {
        let attachment = self.connection.as_ref()?;
        let uid = worker_effective_uid()?;
        (shared::Process::read(attachment.daemon.pid, uid) == Some(attachment.daemon))
            .then_some((attachment.daemon.pid, attachment.peer))
    }
}

#[cfg(target_os = "linux")]
fn receiver_directory(pid: u32) -> Option<PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/cwd")).ok()
}

#[cfg(target_os = "macos")]
fn receiver_directory(pid: u32) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStrExt as _;

    let output = std::process::Command::new("/usr/sbin/lsof")
        .args(["-b", "-w", "-a", "-p", &pid.to_string(), "-d", "cwd", "-Fn"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let path = output
        .stdout
        .split(|byte| *byte == b'\n')
        .find_map(|line| line.strip_prefix(b"n"))?;
    let path = PathBuf::from(std::ffi::OsStr::from_bytes(path));
    path.is_absolute().then_some(path)
}

fn role(pid: u32) -> Option<bool> {
    role_arguments(&process_arguments(pid)?)
}

fn role_arguments(arguments: &[std::ffi::OsString]) -> Option<bool> {
    let (command, rest) = arguments.split_first()?;
    if Path::new(command).file_name()? != shared_runtime()?.id.as_str() {
        return None;
    }
    Some(
        rest.windows(2)
            .any(|pair| matches!(pair, [server, run] if server == "server" && run == "run")),
    )
}

#[cfg(target_os = "macos")]
fn possible_daemon(pid: u32) -> bool {
    use proc_pidinfo::{Pid, ProcBSDInfo, proc_pidinfo};

    let Some(runtime) = shared_runtime() else {
        return false;
    };
    proc_pidinfo::<ProcBSDInfo>(Pid(pid))
        .ok()
        .flatten()
        .is_some_and(|info| {
            info.pbi_comm
                .iter()
                .take_while(|unit| **unit != 0)
                .map(|unit| unit.to_ne_bytes()[0])
                .eq(runtime.id.as_str().bytes())
        })
}

#[cfg(target_os = "linux")]
fn possible_daemon(pid: u32) -> bool {
    shared_runtime().is_some_and(|runtime| {
        std::fs::read_to_string(format!("/proc/{pid}/comm"))
            .is_ok_and(|name| name.trim_end() == runtime.id.as_str())
    })
}

fn foreground(pid: u32, uid: u32) -> bool {
    process_terminal(pid, uid).is_some_and(|(_, group, foreground, stopped)| {
        group != 0 && group == foreground && !stopped
    })
}

enum CallerAncestor {
    Receiver(shared::Process),
    Daemon(shared::Process),
    /// Another agent is nearer to the command than any shared-runtime process.
    OtherAgent,
    Unverified,
}

fn caller_ancestor(mut pid: u32, uid: u32) -> Option<CallerAncestor> {
    let mut other_agent = false;
    for _ in 0..8 {
        let Some(process) = process_info(pid) else {
            break;
        };
        if pid <= 1 || process.uid != uid || process.exited {
            break;
        }
        let arguments = process_arguments(pid).unwrap_or_default();
        match role_arguments(&arguments) {
            // The nearest agent ran the command. Its seat is never the one of
            // the shared-runtime window that started it.
            Some(_) if other_agent => {
                return Some(CallerAncestor::OtherAgent);
            }
            Some(false) if foreground(pid, uid) => {
                return Some(CallerAncestor::Receiver(shared::Process {
                    pid,
                    generation: process.generation,
                }));
            }
            // Stop at the shared daemon. Its ancestors can belong to a
            // different conversation than the command it spawned.
            Some(true) => {
                return Some(CallerAncestor::Daemon(shared::Process {
                    pid,
                    generation: process.generation,
                }));
            }
            Some(false) => return Some(CallerAncestor::Unverified),
            None => {
                other_agent = other_agent || is_native_agent(pid, uid, &arguments);
                pid = process.parent;
            }
        }
    }
    other_agent.then_some(CallerAncestor::OtherAgent)
}

#[cfg(not(test))]
fn scope() -> Option<PathBuf> {
    let socket = crate::hook_receipts::socket_path().ok()?;
    let mut name = socket.file_name()?.to_owned();
    name.push(".agy");
    Some(socket.with_file_name(name))
}

#[cfg(test)]
fn scope() -> Option<PathBuf> {
    // Unit tests have fixture processes and files, not an installed callback
    // namespace. Integration tests exercise discovery in an isolated runtime.
    None
}

fn private(metadata: &Metadata, uid: u32) -> bool {
    metadata.uid() == uid && metadata.mode() & 0o077 == 0
}

fn status_name(process: shared::Process) -> String {
    format!("{}-{}.json", process.pid, process.generation)
}

#[derive(PartialEq, Eq, serde::Deserialize, serde::Serialize)]
struct StoredStatus {
    callback_started: NonZeroU64,
    #[serde(default)]
    observed_at: Option<Duration>,
    conversation_id: Option<String>,
    #[serde(default)]
    idle: bool,
    #[serde(default)]
    approval_shown: bool,
    // Callbacks can stop until the next turn, so readers compare this time.
    #[serde(default)]
    quota_resets_at: Option<SystemTime>,
    // A valid empty callback proves a fresh window only until this receiver
    // has reported a conversation. Invalid callbacks cannot prove either.
    #[serde(default)]
    fresh_window: Option<bool>,
}

impl StoredStatus {
    fn activity(&self, now: SystemTime) -> Activity {
        if !self.idle {
            Activity::Working
        } else if self.quota_resets_at.is_some_and(|reset| now < reset) {
            Activity::QuotaExhausted
        } else {
            Activity::Idle
        }
    }
}

fn observation_time() -> Option<Duration> {
    use rustix::time::{ClockId, clock_gettime};

    clock_gettime(ClockId::Monotonic).try_into().ok()
}

fn read_status(directory: &Path, receiver: shared::Process, uid: u32) -> Option<StoredStatus> {
    let directory_metadata = directory.symlink_metadata().ok()?;
    if !directory_metadata.is_dir() || !private(&directory_metadata, uid) {
        return None;
    }
    let path = directory.join(status_name(receiver));
    let file = OpenOptions::new()
        .read(true)
        .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32)
        .open(path)
        .ok()?;
    let info = file.metadata().ok()?;
    if !info.is_file() || !private(&info, uid) || info.len() > 2048 {
        return None;
    }
    serde_json::from_reader(file.take(2049)).ok()
}

/// Record only the conversation from a status callback invoked by the receiver.
/// An observation is not a seating or delivery authorization.
pub fn record_status(input: impl io::Read) -> Option<()> {
    if std::env::var_os(crate::native_input::STARTUP_NOTICE_SENDER).is_some() {
        return None;
    }
    let uid = worker_effective_uid()?;
    let callback = shared::Process::read(std::process::id(), uid)?;
    let CallerAncestor::Receiver(receiver) = caller_ancestor(callback.pid, uid)? else {
        return None;
    };
    let observed_at = observation_time();
    let observation = StatusObservation::read(input).ok();
    let directory = scope()?;
    if let Err(error) = DirBuilder::new().mode(0o700).create(&directory)
        && error.kind() != io::ErrorKind::AlreadyExists
    {
        return None;
    }
    let _lock = lock_statuses(&directory, uid)?;
    let approval_shown = observation
        .as_ref()
        .is_some_and(|status| status.approval_shown);
    let mut idle = observation.as_ref().is_some_and(|status| status.idle);
    let quota_resets_at = observation
        .as_ref()
        .and_then(|status| SystemTime::now().checked_add(status.quota_resets_in?));
    let mut fresh_window = observation
        .as_ref()
        .map(|status| status.conversation_id.is_none());
    let mut conversation_id = observation.and_then(|status| status.conversation_id);
    if let Some(previous) = read_status(&directory, receiver, uid) {
        if previous.callback_started > callback.generation {
            return Some(());
        }
        if previous.conversation_id.is_some() || previous.fresh_window == Some(false) {
            fresh_window = Some(false);
        }
        // On Linux two different callbacks can start in the same clock tick.
        // A conflict at that granularity does not prove the current selection.
        if previous.callback_started == callback.generation
            && previous.conversation_id != conversation_id
        {
            conversation_id = None;
            idle = false;
            fresh_window = Some(false);
        }
    }
    let status = StoredStatus {
        callback_started: callback.generation,
        observed_at,
        conversation_id,
        idle,
        approval_shown,
        quota_resets_at,
        fresh_window,
    };
    store_status(&directory, receiver, uid, &status)
}

fn lock_statuses(directory: &Path, uid: u32) -> Option<File> {
    let info = directory.symlink_metadata().ok()?;
    if !info.is_dir() || !private(&info, uid) {
        return None;
    }
    let lock = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32)
        .open(directory.join("publish.lock"))
        .ok()?;
    let lock_metadata = lock.metadata().ok()?;
    if !lock_metadata.is_file() || !private(&lock_metadata, uid) {
        return None;
    }
    rustix::fs::flock(&lock, rustix::fs::FlockOperation::LockExclusive).ok()?;
    Some(lock)
}

fn store_status(
    directory: &Path,
    receiver: shared::Process,
    uid: u32,
    status: &StoredStatus,
) -> Option<()> {
    let mut temporary = tempfile::NamedTempFile::new_in(directory).ok()?;
    serde_json::to_writer(&mut temporary, status).ok()?;
    temporary.flush().ok()?;
    (shared::Process::read(receiver.pid, uid) == Some(receiver)).then_some(())?;
    temporary
        .persist(directory.join(status_name(receiver)))
        .ok()?;
    Some(())
}

/// How old a busy status must be before Azami asks the server about it, and how
/// long to wait before asking the same server again.
const STALE_STATUS: Duration = Duration::from_secs(60);

fn stale_status(directory: &Path, receiver: shared::Process, uid: u32) -> Option<StoredStatus> {
    let status = read_status(directory, receiver, uid)?;
    let age = observation_time()?.checked_sub(status.observed_at?)?;
    (!status.idle && !status.approval_shown && age >= STALE_STATUS).then_some(status)
}

/// The provider runs its status callback once per change, so one lost callback
/// would leave a finished window busy. Ask its server whether any turn runs.
fn recheck_stale_statuses(receivers: &[(SharedReceiver, Activity)]) {
    static ASKED: LazyLock<Mutex<HashMap<shared::Process, Instant>>> =
        LazyLock::new(Mutex::default);
    let Some((directory, uid)) = status_directory().zip(worker_effective_uid()) else {
        return;
    };
    let mut stale: HashMap<shared::Process, Vec<_>> = HashMap::new();
    for (receiver, _) in receivers
        .iter()
        .filter(|(_, activity)| *activity == Activity::Working)
    {
        if let Some(connection) = &receiver.connection
            && let Some(status) = stale_status(&directory, receiver.receiver, uid)
        {
            let windows = stale.entry(connection.daemon).or_default();
            windows.push((receiver.clone(), status));
        }
    }
    if stale.is_empty() {
        return;
    }
    let mut asked = ASKED.lock().expect("stale status checks");
    asked.retain(|_, at| at.elapsed() < STALE_STATUS);
    for (daemon, windows) in stale {
        if asked.contains_key(&daemon) {
            continue;
        }
        asked.insert(daemon, Instant::now());
        let directory = directory.clone();
        tokio::spawn(crate::diagnostics::inherit_sink(async move {
            let (receiver, _) = &windows[0];
            let observed_at = observation_time();
            let Some((executable, working_directory)) = receiver.sender_location().await else {
                return;
            };
            let Some(server) = receiver.sender_server() else {
                return;
            };
            let answer =
                crate::native_input::server_has_no_turns(&executable, &working_directory, server);
            if timeout(STALE_STATUS, answer).await != Ok(true) {
                return;
            }
            let _ = tokio::task::spawn_blocking(move || {
                for (receiver, status) in windows {
                    publish_idle(&directory, receiver.receiver, uid, status, observed_at);
                }
            })
            .await;
        }));
    }
}

/// Replace exactly the busy status that prompted the check. A callback that
/// arrived since then knows better.
fn publish_idle(
    directory: &Path,
    receiver: shared::Process,
    uid: u32,
    stale: StoredStatus,
    observed_at: Option<Duration>,
) -> Option<()> {
    let _lock = lock_statuses(directory, uid)?;
    (read_status(directory, receiver, uid)? == stale).then_some(())?;
    let status = StoredStatus {
        observed_at,
        idle: true,
        ..stale
    };
    store_status(directory, receiver, uid, &status)
}

fn daemons(uid: u32) -> Vec<shared::Process> {
    process_ids()
        .into_iter()
        .filter(|pid| possible_daemon(*pid) && role(*pid) == Some(true))
        .filter_map(|pid| shared::Process::read(pid, uid))
        .collect()
}

fn attachment(
    receiver: shared::Process,
    daemons: &[shared::Process],
    uid: u32,
) -> Option<SharedAttachment> {
    let mut attachments = daemons.iter().copied().filter_map(|daemon| {
        let peer = shared::live_peer(receiver, daemon, uid)?;
        Some(SharedAttachment { daemon, peer })
    });
    let only = attachments.next()?;
    attachments.next().is_none().then_some(only)
}

fn observed(
    receiver: shared::Process,
    directory: &Path,
    daemons: &[shared::Process],
    uid: u32,
) -> Option<(SharedReceiver, Activity)> {
    let status = read_status(directory, receiver, uid)?;
    let (target, _) = crate::claude::native_foreground(receiver.pid)?;
    let connection = attachment(receiver, daemons, uid);
    let current = read_status(directory, receiver, uid)?;
    if shared::Process::read(receiver.pid, uid) != Some(receiver)
        || !foreground(receiver.pid, uid)
        || current.conversation_id != status.conversation_id
        || current.fresh_window != status.fresh_window
    {
        return None;
    }
    let shared = SharedReceiver {
        target,
        conversation: connection.as_ref().and(status.conversation_id),
        receiver,
        connection,
        fresh_window: status.fresh_window == Some(true),
    };
    let activity = if current.idle && notice::blocks_observation(directory, &shared, uid) {
        Activity::Working
    } else {
        current.activity(SystemTime::now())
    };
    Some((shared, activity))
}

/// Verify the current Antigravity conversation for a selected foreground PID.
pub(crate) fn conversation(pid: u32) -> Option<String> {
    let uid = worker_effective_uid()?;
    if role(pid) != Some(false) {
        return None;
    }
    observed(
        shared::Process::read(pid, uid)?,
        &scope()?,
        &daemons(uid),
        uid,
    )?
    .0
    .conversation
}

/// The agent nearest to a command, when it or an ancestor uses the shared runtime.
pub enum SharedCaller {
    Receiver(SharedReceiver),
    /// The command belongs to another agent, which must prove its own seat.
    OtherAgent,
    /// A receiver attached to the calling daemon has not reported a conversation yet.
    /// It may later prove to be the caller, but it is not evidence of a seat.
    Unreported,
    Unverified,
}

/// Verify the caller's receiver without treating the shared daemon as a window.
pub fn caller(conversation: Option<&std::ffi::OsStr>) -> Option<SharedCaller> {
    let uid = worker_effective_uid()?;
    let ancestor = caller_ancestor(std::process::id(), uid)?;
    if matches!(ancestor, CallerAncestor::OtherAgent) {
        return Some(SharedCaller::OtherAgent);
    }
    let verified = scope().and_then(|directory| match ancestor {
        CallerAncestor::Receiver(receiver) => observed(receiver, &directory, &daemons(uid), uid)
            .map(|(receiver, _)| SharedCaller::Receiver(receiver)),
        CallerAncestor::Daemon(daemon) => {
            daemon_receiver(daemon, &directory, uid, conversation?.to_str()?)
        }
        CallerAncestor::OtherAgent | CallerAncestor::Unverified => None,
    });
    Some(verified.unwrap_or(SharedCaller::Unverified))
}

fn status_process(name: &str) -> Option<shared::Process> {
    let (pid, generation) = name.strip_suffix(".json")?.split_once('-')?;
    Some(shared::Process {
        pid: pid.parse().ok()?,
        generation: generation.parse().ok()?,
    })
}

fn daemon_receiver(
    daemon: shared::Process,
    directory: &Path,
    uid: u32,
    conversation: &str,
) -> Option<SharedCaller> {
    let daemons = daemons(uid);
    if !daemons.contains(&daemon) {
        return None;
    }
    let mut matched = None;
    let mut unreported = Vec::new();
    for entry in directory.read_dir().ok()? {
        let name = entry.ok()?.file_name();
        let Some(receiver) = name.to_str().and_then(status_process) else {
            continue;
        };
        let reports = |status: &StoredStatus| {
            status.callback_started > daemon.generation
                && status.conversation_id.as_deref() == Some(conversation)
        };
        let Some(status) = read_status(directory, receiver, uid) else {
            continue;
        };
        if status.conversation_id.is_none() {
            unreported.push(receiver);
            continue;
        }
        if !reports(&status) || role(receiver.pid) != Some(false) {
            continue;
        }
        let Some((current, _)) = observed(receiver, directory, &daemons, uid) else {
            continue;
        };
        if current.conversation.as_deref() != Some(conversation)
            || !current
                .connection
                .as_ref()
                .is_some_and(|connection| connection.daemon == daemon)
        {
            continue;
        }
        if !read_status(directory, receiver, uid).is_some_and(|status| reports(&status))
            || matched.replace(current).is_some()
        {
            return None;
        }
    }
    matched.map(SharedCaller::Receiver).or_else(|| {
        unreported
            .into_iter()
            .any(|receiver| {
                role(receiver.pid) == Some(false)
                    && foreground(receiver.pid, uid)
                    && attachment(receiver, &daemons, uid)
                        .is_some_and(|connection| connection.daemon == daemon)
            })
            .then_some(SharedCaller::Unreported)
    })
}

fn status_directory() -> Option<PathBuf> {
    scope().filter(|directory| directory.is_dir())
}

async fn receivers() -> Vec<(SharedReceiver, Activity)> {
    let Some(directory) = status_directory() else {
        return Vec::new();
    };
    scan_receivers(directory).await
}

async fn scan_receivers(directory: PathBuf) -> Vec<(SharedReceiver, Activity)> {
    tokio::task::spawn_blocking(move || {
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let Some((cache, uid)) = unix::open(&directory, flags, Mode::empty())
            .ok()
            .map(File::from)
            .zip(worker_effective_uid())
        else {
            return Vec::new();
        };
        if !cache.metadata().is_ok_and(|info| private(&info, uid)) {
            return Vec::new();
        }
        let Ok(entries) = Dir::read_from(&cache) else {
            return Vec::new();
        };
        let live: Vec<_> = entries
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name();
                let receiver = status_process(name.to_str().ok()?)?;
                match launch_state((receiver.pid, receiver.generation), uid) {
                    LaunchState::Alive if role(receiver.pid) == Some(false) => Some(receiver),
                    LaunchState::Ended => {
                        if unix::statat(&cache, name, AtFlags::SYMLINK_NOFOLLOW).is_ok_and(|info| {
                            FileType::from_raw_mode(info.st_mode) == FileType::RegularFile
                                && info.st_uid == uid
                                && info.st_mode & 0o077 == 0
                        }) {
                            let _ = unix::unlinkat(&cache, name, AtFlags::empty());
                        }
                        None
                    }
                    _ => None,
                }
            })
            .collect();
        if live.is_empty() {
            return Vec::new();
        }
        let daemons = daemons(uid);
        let mut receivers: Vec<_> = live
            .into_iter()
            .filter_map(|receiver| observed(receiver, &directory, &daemons, uid))
            .collect();
        let mut windows = HashMap::new();
        for (receiver, _) in &receivers {
            *windows.entry(receiver.target.clone()).or_insert(0) += 1;
        }
        receivers.retain(|(receiver, _)| windows.get(&receiver.target) == Some(&1));
        let mut counts = HashMap::new();
        for (receiver, _) in &receivers {
            if let Some(session) = &receiver.conversation {
                *counts.entry(session.clone()).or_insert(0) += 1;
            }
        }
        for (receiver, _) in &mut receivers {
            if receiver
                .conversation
                .as_ref()
                .is_some_and(|id| counts.get(id) != Some(&1))
            {
                receiver.conversation = None;
                receiver.fresh_window = false;
            }
        }
        receivers
    })
    .await
    .unwrap_or_default()
}

pub(crate) fn for_window(
    target: &TargetId,
) -> impl Future<Output = Option<SharedReceiver>> + Send + use<> {
    let target = target.clone();
    async move {
        let mut matches = receivers()
            .await
            .into_iter()
            .filter(|(receiver, _)| receiver.target == target);
        let (first, _) = matches.next()?;
        matches.next().is_none().then_some(first)
    }
}

/// The idle receiver in this window, unless an earlier notice is outstanding.
pub(crate) fn ready_receiver(
    target: &TargetId,
) -> impl Future<Output = Option<SharedReceiver>> + Send + use<> {
    let target = target.clone();
    async move {
        let mut matches = receivers()
            .await
            .into_iter()
            .filter(|(receiver, _)| receiver.target == target);
        let (first, activity) = matches.next()?;
        if matches.next().is_some() || activity == Activity::Working {
            return None;
        }
        (!notice::held_by_reservation(&first)).then_some(first)
    }
}

/// Publish verified terminal identities alongside the other native windows.
/// Each one carries the receiver process, which ends when its window closes.
pub(crate) async fn panes() -> Vec<(PaneObservation, (u32, NonZeroU64))> {
    let receivers = receivers().await;
    if receivers.is_empty() {
        return Vec::new();
    }
    recheck_stale_statuses(&receivers);
    let Some(runtime) = shared_runtime() else {
        return Vec::new();
    };
    receivers
        .iter()
        .map(|(receiver, activity)| {
            let process = receiver.receiver;
            (
                receiver.observation(runtime, *activity),
                (process.pid, process.generation),
            )
        })
        .collect()
}

fn is_adapter_candidate(pane: &PaneObservation) -> bool {
    pane.window_id.is_some()
        && pane.session.as_ref().is_none_or(|session| {
            !matches!(
                session.agent_label.as_deref(),
                Some("codex" | "claude-code")
            )
        })
}

/// Pair an adapter pane with the same independently verified native receiver.
pub(crate) async fn qualify_adapter_panes(
    terminal: &dyn TerminalHost,
    panes: &mut BTreeMap<String, PaneObservation>,
    deadline: Instant,
) {
    let Some(directory) = status_directory() else {
        return;
    };
    if !panes.values().any(is_adapter_candidate) {
        return;
    }
    let Ok(receivers) = timeout_at(deadline, scan_receivers(directory)).await else {
        return;
    };
    if receivers.is_empty() {
        return;
    }
    let Some((runtime, uid)) = shared_runtime().zip(worker_effective_uid()) else {
        return;
    };
    for pane in panes.values_mut() {
        if !is_adapter_candidate(pane) {
            continue;
        }
        let Ok(Ok((processes, Some(_peer)))) =
            timeout_at(deadline, terminal.stamped_foreground(&pane.target, uid)).await
        else {
            continue;
        };
        let mut matches = receivers.iter().filter(|(receiver, _)| {
            processes
                .iter()
                .any(|process| process.pid == receiver.receiver.pid)
                && shared::Process::read(receiver.receiver.pid, uid) == Some(receiver.receiver)
        });
        let (Some((receiver, activity)), None) = (matches.next(), matches.next()) else {
            continue;
        };
        let Ok(Ok(Some(current))) = timeout_at(deadline, terminal.pane_at(&pane.target)).await
        else {
            continue;
        };
        if current.window_id != pane.window_id
            || shared::Process::read(receiver.receiver.pid, uid) != Some(receiver.receiver)
            || !foreground(receiver.receiver.pid, uid)
        {
            continue;
        }
        let observed = receiver.observation(runtime, *activity);
        if !observed.kind.is_shared_terminal() {
            continue;
        }
        pane.alternate_target_id = Some(observed.target.0);
        pane.kind = observed.kind;
        pane.session = observed.session;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn daemon_role_accepts_server_run_after_launch_options() {
        for (arguments, expected) in [
            (&["agy", "--settings", "example"][..], Some(false)),
            (&["agy", "server", "run"][..], Some(true)),
            (
                &["/bin/agy", "--log-file=example", "server", "run"][..],
                Some(true),
            ),
            (&["agy", "--example", "server", "status"][..], Some(false)),
            (&["agy", "server", "--example", "run"][..], Some(false)),
            (&["other", "server", "run"][..], None),
        ] {
            let args: Vec<_> = arguments.iter().map(std::ffi::OsString::from).collect();
            assert_eq!(role_arguments(&args), expected, "{arguments:?}");
        }
    }

    #[test]
    fn a_lost_idle_callback_keeps_the_quota_reset_time() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("statuses");
        DirBuilder::new().mode(0o700).create(&directory).unwrap();
        let uid = worker_effective_uid().unwrap();
        let receiver = shared::Process::read(std::process::id(), uid).unwrap();
        let reset = SystemTime::now() + Duration::from_secs(600);
        let busy = StoredStatus {
            callback_started: receiver.generation,
            observed_at: Some(Duration::from_secs(1)),
            conversation_id: Some("current".into()),
            idle: false,
            approval_shown: false,
            quota_resets_at: Some(reset),
            fresh_window: Some(false),
        };
        store_status(&directory, receiver, uid, &busy).unwrap();
        let stale = read_status(&directory, receiver, uid).unwrap();
        let before = reset - Duration::from_secs(1);
        assert!(stale.activity(before) == Activity::Working);

        let checked_at = Some(Duration::from_secs(61));
        publish_idle(&directory, receiver, uid, stale, checked_at).unwrap();

        let recovered = read_status(&directory, receiver, uid).unwrap();
        assert_eq!(recovered.observed_at, checked_at);
        assert!(recovered.activity(before) == Activity::QuotaExhausted);
        assert!(recovered.activity(reset) == Activity::Idle);
    }

    #[test]
    fn delivery_identity_requires_the_reopened_shared_conversation() {
        let process = |pid, generation| shared::Process {
            pid,
            generation: NonZeroU64::new(generation).unwrap(),
        };
        let receiver = |attached: bool, conversation: Option<&str>| SharedReceiver {
            target: TargetId("same-window".into()),
            conversation: conversation.map(str::to_owned),
            receiver: process(10, 200),
            connection: attached.then(|| SharedAttachment {
                daemon: process(11, 201),
                peer: "127.0.0.1:1234".parse().unwrap(),
            }),
            fresh_window: conversation.is_none(),
        };

        assert!(
            receiver(false, Some("previous-conversation"))
                .into_delivery_identity()
                .is_none()
        );
        assert!(receiver(true, None).into_delivery_identity().is_none());
        let runtime = shared_runtime().unwrap();
        let mut fresh = receiver(true, None);
        assert_eq!(
            fresh.observation(runtime, Activity::Idle).kind,
            TargetKind::AttachedSharedTerminal,
        );
        fresh.fresh_window = false;
        assert_eq!(
            fresh.observation(runtime, Activity::Idle).kind,
            TargetKind::NativeTerminal
        );
        let reopened = receiver(true, Some("previous-conversation"))
            .into_delivery_identity()
            .unwrap();
        assert_eq!(reopened.target, TargetId("same-window".into()));
        assert_eq!(reopened.binding, SessionId("previous-conversation".into()));
        assert_eq!(reopened.id, "previous-conversation");
    }
}
