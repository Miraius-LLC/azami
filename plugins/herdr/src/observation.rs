use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    os::unix::{
        ffi::OsStrExt,
        fs::{FileTypeExt, MetadataExt},
    },
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use crate::connection::{FirstRequestError, connect_and_write};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use crate::worker::{CodexThreadProbe, codex_launch_directory, dedicated_codex_socket};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use azami_plugin::claude_process::ProcessConversation;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use azami_plugin::unix_process::{process_stamp, worker_effective_uid};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use azami_plugin::worker::{
    NativeRouteRejection, PaneQualifier, TerminalForeground, TerminalInventory, TerminalPane,
    TerminalPeer, TerminalProcess,
};
use azami_plugin::worker::{NativeSessionIdentity, ReceiptSessionMatch};
use azami_plugin::{
    ContinuityLost, HostFuture, HostUnavailable, ObservationChange, ObservationSnapshot,
    ObservationSubscription, ObservationUpdates, PaneObservation, SessionId, SessionObservation,
    TargetId,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, BufReader},
    net::UnixStream,
    time::Instant,
};

const SUBSCRIPTION_ID: &str = "observations";
const SNAPSHOT_ID: &str = "snapshot";
const MAX_FRAME_BYTES: usize = 8 * 1024 * 1024;
const OBSERVATION_SNAPSHOT_BUDGET: Duration = Duration::from_secs(2);
const SNAPSHOT_ATTEMPTS: usize = 8;
const QUIET_RECONCILIATION_INTERVAL: Duration = Duration::from_secs(5);

type Panes = BTreeMap<String, PaneObservation>;
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[derive(Clone, Debug, Eq, PartialEq)]
struct ClaudeEvidence {
    owner: ProcessConversation,
    continuity_only: bool,
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
impl ClaudeEvidence {
    fn qualified(
        panes: &Panes,
        evidence: BTreeMap<String, azami_plugin::worker::PaneQualification>,
    ) -> BTreeMap<String, Self> {
        evidence
            .into_iter()
            .filter_map(|(id, evidence)| {
                let session = &panes.get(&id)?.session.as_ref()?.id;
                let [source, provider, session] =
                    serde_json::from_str::<[String; 3]>(&session.0).ok()?;
                (source == "herdr:claude" && provider == "claude").then_some((
                    id,
                    Self {
                        owner: ProcessConversation {
                            pid: evidence.process.0,
                            generation: evidence.process.1,
                            session_id: session,
                        },
                        continuity_only: evidence.continuity_only,
                    },
                ))
            })
            .collect()
    }

    fn process(&self) -> (u32, std::num::NonZeroU64) {
        (self.owner.pid, self.owner.generation)
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[derive(Clone)]
struct KnownPaneStart {
    pane_id: String,
    retry_interrupted: bool,
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[derive(Clone, Default)]
struct ClaudeReconciliation {
    known_cursor: Option<KnownPaneStart>,
    discovery_cursor: Option<String>,
    evidence: BTreeMap<String, ClaudeEvidence>,
    provider_sessions: BTreeMap<String, Option<SessionId>>,
}

#[cfg(test)]
async fn observe(socket: Arc<PathBuf>) -> Result<ObservationSubscription, HostUnavailable> {
    observe_terminal(socket, Arc::default()).await
}

#[cfg(any(test, not(any(target_os = "linux", target_os = "macos"))))]
pub(crate) async fn observe_terminal(
    socket: Arc<PathBuf>,
    refresh: Arc<tokio::sync::Notify>,
) -> Result<ObservationSubscription, HostUnavailable> {
    subscribe(
        socket,
        refresh,
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        (None, None, None),
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        None,
    )
    .await
    .map(Updates::into_subscription)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) type PaneLaunches = BTreeMap<String, azami_plugin::worker::OwnedLaunch>;
#[cfg(any(target_os = "linux", target_os = "macos"))]
type ObservationSources = (
    Option<Box<dyn PaneQualifier>>,
    Option<tokio::sync::watch::Receiver<PaneLaunches>>,
    Option<CodexThreadProbe>,
);

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) async fn observe_qualified(
    socket: Arc<PathBuf>,
    refresh: Arc<tokio::sync::Notify>,
    sources: ObservationSources,
    observation: ObservationSender,
) -> Result<ObservationSubscription, HostUnavailable> {
    let updates = subscribe(socket.clone(), refresh, sources, Some(observation.clone())).await;
    publish_observation(&observation, &socket, updates.is_ok());
    updates.map(Updates::into_subscription)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
type ObservationSender =
    tokio::sync::watch::Sender<Option<azami_plugin::worker::AdapterObservation>>;

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn publish_observation(status: &ObservationSender, endpoint: &Path, available: bool) {
    let observed_at_unix_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|time| time.as_millis().try_into().ok());
    status.send_replace(observed_at_unix_ms.map(|observed_at_unix_ms| {
        azami_plugin::worker::AdapterObservation {
            endpoint: endpoint.to_owned(),
            available,
            observed_at_unix_ms,
        }
    }));
}

async fn subscribe(
    socket: Arc<PathBuf>,
    refresh: Arc<tokio::sync::Notify>,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    (mut qualifier, mut owned, codex_thread): ObservationSources,
    #[cfg(any(target_os = "linux", target_os = "macos"))] observation: Option<ObservationSender>,
) -> Result<Updates, HostUnavailable> {
    let deadline = Instant::now() + OBSERVATION_SNAPSHOT_BUDGET;
    let (stream, mut current) = tokio::time::timeout_at(deadline, async {
        let mut stream = subscribe_lifecycle(&socket).await?;
        let panes = read_stable_snapshot(&socket, &mut stream).await?;
        Ok::<_, ContinuityLost>((stream, panes))
    })
    .await
    .map_err(|_| {
        tracing::warn!("Herdr observation subscription timed out before a stable snapshot");
        HostUnavailable
    })?
    .map_err(|_| HostUnavailable)?;
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let (claude, continuity_only) = {
        let mut claude = ClaudeReconciliation::default();
        if let Some(qualifier) = &mut qualifier {
            let evidence = qualifier
                .reconcile(&mut current, &Panes::new(), deadline.into_std())
                .await;
            claude.evidence = ClaudeEvidence::qualified(&current, evidence);
        } else {
            claude
                .refresh(&socket, &mut current, &Panes::new(), deadline)
                .await;
        }
        let continuity_only = claude.continuity_only();
        (claude, continuity_only)
    };
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    verify_window_rebinds(
        &socket,
        &mut current,
        &claude.evidence,
        deadline,
        codex_thread,
    )
    .await;

    Ok(Updates {
        socket,
        refresh,
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        observation,
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        qualifier,
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        codex_thread,
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        reported_owned: owned
            .as_mut()
            .map(|watch| watch.borrow_and_update().clone())
            .unwrap_or_default(),
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        owned,
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        reported_continuity: continuity_only.clone(),
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        reported_claude: claude.evidence.clone(),
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        claude,
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        reported_continuity: BTreeSet::new(),
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        continuity_only,
        stream,
        current,
        pending: VecDeque::new(),
        window_layout_changed: false,
        needs_refresh: false,
        reconcile_at: Instant::now() + QUIET_RECONCILIATION_INTERVAL,
        ended: None,
    })
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
async fn verify_window_rebinds(
    socket: &Path,
    current: &mut Panes,
    claude: &BTreeMap<String, ClaudeEvidence>,
    deadline: Instant,
    codex_thread: Option<CodexThreadProbe>,
) {
    for (id, pane) in current {
        let limit = deadline.min(Instant::now() + Duration::from_millis(150));
        if qualify_dedicated_codex(socket, pane, codex_thread, limit).await {
            continue;
        }
        reconcile_window_session(socket, pane, claude.get(id), limit).await;
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
async fn reconcile_window_session(
    socket: &Path,
    pane: &mut PaneObservation,
    claude: Option<&ClaudeEvidence>,
    deadline: Instant,
) {
    let Some(owner) = prove_window_session(socket, pane, claude, deadline).await else {
        return;
    };
    if let Some(session) = &mut pane.session {
        session.window_rebind_verified = owner == session.id;
        session.id = owner;
    } else {
        pane.session = Some(SessionObservation {
            id: owner,
            agent_label: Some("codex".into()),
            activity: None,
            window_rebind_verified: true,
        });
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) fn snapshot_deadline() -> Instant {
    Instant::now() + OBSERVATION_SNAPSHOT_BUDGET
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) async fn qualify_dedicated_codex(
    socket: &Path,
    pane: &mut PaneObservation,
    probe: Option<CodexThreadProbe>,
    deadline: Instant,
) -> bool {
    let Some(probe) = probe else { return false };
    let Some(window) = pane.window_id.as_deref() else {
        return false;
    };
    let Some(directory) = codex_launch_directory(window) else {
        return false;
    };
    if pane
        .session
        .as_ref()
        .is_some_and(|session| session.agent_label.as_deref() != Some("codex"))
        || std::fs::symlink_metadata(directory)
            .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
    {
        return false;
    }

    // A dedicated launch can be unready even when Herdr has an earlier ID.
    // Clear that report before waiting for the listener and its thread.
    let activity = pane.session.take().and_then(|session| session.activity);
    if Instant::now() >= deadline {
        return true;
    }
    let discover = || dedicated_codex_socket(socket, &pane.target, window);
    if let Ok(Some(id)) = tokio::time::timeout_at(deadline, async {
        let endpoint = discover().await.ok()??;
        let id = probe(&endpoint).await?;
        (window_id_at(socket, &pane.target).await.ok()?.as_deref() == Some(window)
            && discover().await.ok()?.as_ref() == Some(&endpoint))
        .then_some(id)
    })
    .await
    {
        pane.session = Some(SessionObservation {
            window_rebind_verified: false,
            id: session_binding("herdr:codex", "codex", &id),
            agent_label: Some("codex".into()),
            activity,
        });
    }
    true
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
async fn prove_window_session(
    socket: &Path,
    pane: &PaneObservation,
    claude: Option<&ClaudeEvidence>,
    deadline: Instant,
) -> Option<SessionId> {
    let missing = pane.session.is_none();
    let agent = match &pane.session {
        Some(session) => session.agent_label.as_deref()?,
        None => "codex",
    };
    if !matches!(agent, "codex" | "claude-code") {
        return None;
    }
    if agent == "claude-code" && claude.is_none() {
        return None;
    }
    prove_in_current_window(socket, pane, deadline, async {
        let processes = foreground_processes(socket, &pane.target).await.ok()?;
        let [process] = processes.as_slice() else {
            return None;
        };
        if runtime_id(&process.name) != Some(agent) {
            return None;
        }
        let (pid, claude) = (process.pid, claude.cloned());
        let owner =
            tokio::task::spawn_blocking(move || foreground_conversation(pid, claude.as_ref()))
                .await
                .ok()??;
        if missing && foreground_processes(socket, &pane.target).await.ok()? != processes {
            return None;
        }
        Some(owner)
    })
    .await
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
async fn prove_in_current_window(
    socket: &Path,
    pane: &PaneObservation,
    deadline: Instant,
    prove: impl Future<Output = Option<SessionId>>,
) -> Option<SessionId> {
    let window = pane.window_id.as_ref()?;
    if Instant::now() >= deadline {
        return None;
    }
    tokio::time::timeout_at(deadline, async {
        // Each observation includes the socket generation in the window ID.
        if window_id_at(socket, &pane.target).await.ok()?.as_ref() != Some(window) {
            return None;
        }
        let owner = prove.await?;
        (window_id_at(socket, &pane.target).await.ok()?.as_ref() == Some(window)).then_some(owner)
    })
    .await
    .ok()?
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn foreground_conversation(pid: u32, claude: Option<&ClaudeEvidence>) -> Option<SessionId> {
    use azami_plugin::claude_process::{process_arguments, process_stamp, worker_effective_uid};

    let uid = worker_effective_uid()?;
    let (generation, parent) = process_stamp(pid, uid)?;
    let terminal = process_terminal(pid, uid)?;
    if terminal.1 == 0 || terminal.1 != terminal.2 || terminal.3 {
        return None;
    }
    // A tool agent may inherit the same pane variables. Never treat a
    // descendant of another agent on the terminal as its replacement.
    let mut ancestor = parent;
    while ancestor > 1 {
        let Some((_, next)) = process_stamp(ancestor, uid) else {
            break;
        };
        if process_terminal(ancestor, uid).is_some_and(|tty| tty.0 == terminal.0)
            && process_arguments(ancestor)
                .and_then(|args| args.into_iter().next())
                .and_then(|arg| Path::new(&arg).file_name().map(std::ffi::OsStr::to_owned))
                .is_some_and(|name| name == "codex" || name == "claude")
        {
            return None;
        }
        ancestor = next;
    }
    let owner = if let Some(claude) = claude {
        let config = azami_plugin::claude_process::claude_process_config(pid)?;
        (!claude.continuity_only
            && claude.process() == (pid, generation)
            && claude.owner.still_registered(&config, uid))
        .then(|| session_binding("herdr:claude", "claude", &claude.owner.session_id))
    } else {
        codex_rollout_session(pid).map(|id| session_binding("herdr:codex", "codex", &id))
    }?;
    (verified_terminal_without_stopped_jobs(pid)
        && process_terminal(pid, uid) == Some(terminal)
        && process_stamp(pid, uid) == Some((generation, parent)))
    .then_some(owner)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn codex_rollout_session(pid: u32) -> Option<String> {
    use azami_plugin::claude_process::claude_process_environment;

    let sessions = claude_process_environment(pid, |entries| {
        let mut home = None;
        let mut codex_home = None;
        for entry in entries {
            if let Some(value) = entry.strip_prefix(b"CODEX_HOME=") {
                codex_home = Some(Path::new(std::ffi::OsStr::from_bytes(value)).to_owned());
            } else if let Some(value) = entry.strip_prefix(b"HOME=") {
                home = Some(Path::new(std::ffi::OsStr::from_bytes(value)).to_owned());
            }
        }
        codex_home
            .filter(|path| !path.as_os_str().is_empty())
            .or_else(|| home.map(|home| home.join(".codex")))
            .filter(|path| path.is_absolute())
    })??
    .join("sessions")
    .canonicalize()
    .ok()?;
    let paths = codex_append_paths(pid)?;
    if codex_append_paths(pid)? != paths {
        return None;
    }
    let mut ids = paths
        .into_values()
        .filter_map(|path| {
            let name = path.strip_prefix(&sessions).ok()?.file_name()?.to_str()?;
            let stem = name.strip_prefix("rollout-")?.strip_suffix(".jsonl")?;
            let id = stem.get(stem.len().checked_sub(36)?..)?;
            id.bytes()
                .enumerate()
                .all(|(i, byte)| match i {
                    8 | 13 | 18 | 23 => byte == b'-',
                    _ => byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte),
                })
                .then(|| id.to_owned())
        })
        .collect::<BTreeSet<_>>();
    (ids.len() == 1).then(|| ids.pop_first()).flatten()
}

#[cfg(target_os = "linux")]
fn codex_append_paths(pid: u32) -> Option<BTreeMap<i32, PathBuf>> {
    codex_append_paths_in(&Path::new("/proc").join(pid.to_string()))
}

#[cfg(target_os = "linux")]
fn codex_append_paths_in(root: &Path) -> Option<BTreeMap<i32, PathBuf>> {
    let append = rustix::fs::OFlags::APPEND.bits();
    let mut paths = BTreeMap::new();
    for fd in std::fs::read_dir(root.join("fd")).ok()? {
        let fd = fd.ok()?;
        let info = std::fs::read_to_string(root.join("fdinfo").join(fd.file_name())).ok()?;
        let flags = u32::from_str_radix(
            info.lines()
                .find_map(|line| line.strip_prefix("flags:\t"))?,
            8,
        )
        .ok()?;
        if flags & append != 0 && flags & 3 != 0 {
            paths.insert(
                fd.file_name().to_str()?.parse().ok()?,
                std::fs::read_link(fd.path()).ok()?,
            );
        }
    }
    Some(paths)
}

#[cfg(target_os = "macos")]
fn codex_append_paths(pid: u32) -> Option<BTreeMap<i32, PathBuf>> {
    use proc_pidinfo::{
        Pid, ProcFDInfo, ProcFDType, VnodeFdInfoWithPath, proc_pidfdinfo, proc_pidinfo_list,
    };
    // Darwin exposes FWRITE and FAPPEND in the kernel file flags.
    const FWRITE_APPEND: u32 = 0x02 | 0x08;
    let pid = Pid(pid);
    let mut paths = BTreeMap::new();
    for fd in proc_pidinfo_list::<ProcFDInfo>(pid).ok()? {
        if fd.fd_type().ok()? == ProcFDType::VNODE {
            let vnode = proc_pidfdinfo::<VnodeFdInfoWithPath>(pid, fd.proc_fd).ok()??;
            if vnode.pfi.fi_openflags & FWRITE_APPEND == FWRITE_APPEND {
                let path = vnode.path().ok()?;
                if !path.is_absolute() {
                    return None;
                }
                paths.insert(fd.proc_fd.0, path.to_owned());
            }
        }
    }
    Some(paths)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn verified_terminal_without_stopped_jobs(pid: u32) -> bool {
    use azami_plugin::claude_process::{process_ids, process_stamp, worker_effective_uid};

    let Some(uid) = worker_effective_uid() else {
        return false;
    };
    let Some(before) = process_stamp(pid, uid) else {
        return false;
    };
    let Some(terminal) = process_terminal(pid, uid) else {
        return false;
    };
    let (device, group, foreground, stopped) = terminal;
    let processes = process_ids();
    group != 0
        && group == foreground
        && !stopped
        && processes.contains(&pid)
        && !processes
            .into_iter()
            .any(|other| process_terminal(other, uid).is_some_and(|job| job.0 == device && job.3))
        && process_terminal(pid, uid) == Some(terminal)
        && process_stamp(pid, uid) == Some(before)
}

#[cfg(target_os = "macos")]
fn process_terminal(pid: u32, uid: u32) -> Option<(u32, u32, u32, bool)> {
    use proc_pidinfo::{Pid, ProcBSDInfo, proc_pidinfo};
    // Darwin sys/proc.h defines SSTOP as 4.
    const SSTOP: u32 = 4;
    let info = proc_pidinfo::<ProcBSDInfo>(Pid(pid)).ok()??;
    (info.pbi_pid.0 == pid && info.pbi_uid == uid && info.e_tdev != u32::MAX).then_some((
        info.e_tdev,
        info.pbi_pgid,
        info.e_tpgid,
        info.pbi_status == SSTOP,
    ))
}

#[cfg(target_os = "linux")]
fn process_terminal(pid: u32, uid: u32) -> Option<(u32, u32, u32, bool)> {
    let root = PathBuf::from("/proc").join(pid.to_string());
    if root.metadata().ok()?.uid() != uid {
        return None;
    }
    let stat = std::fs::read_to_string(root.join("stat")).ok()?;
    let mut fields = stat.rsplit_once(") ")?.1.split_ascii_whitespace();
    let stopped = matches!(fields.next()?, "T" | "t");
    let group = fields.nth(1)?.parse().ok()?;
    let device = fields.nth(1)?.parse::<i32>().ok()?;
    let foreground = fields.next()?.parse().ok()?;
    (device != 0).then_some((
        u32::from_ne_bytes(device.to_ne_bytes()),
        group,
        foreground,
        stopped,
    ))
}

struct Updates {
    socket: Arc<PathBuf>,
    refresh: Arc<tokio::sync::Notify>,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    observation: Option<ObservationSender>,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    qualifier: Option<Box<dyn PaneQualifier>>,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    codex_thread: Option<CodexThreadProbe>,
    stream: Wire,
    current: Panes,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    claude: ClaudeReconciliation,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    continuity_only: BTreeSet<String>,
    reported_continuity: BTreeSet<String>,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    reported_claude: BTreeMap<String, ClaudeEvidence>,
    owned: Option<tokio::sync::watch::Receiver<PaneLaunches>>,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    reported_owned: PaneLaunches,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pending: VecDeque<ObservationChange>,
    window_layout_changed: bool,
    needs_refresh: bool,
    reconcile_at: Instant,
    ended: Option<ContinuityLost>,
}

impl Updates {
    fn record_observation(&self, _available: bool) {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if let Some(status) = &self.observation {
            publish_observation(status, &self.socket, _available);
        }
    }

    fn into_subscription(self) -> ObservationSubscription {
        ObservationSubscription {
            initial: ObservationSnapshot {
                panes: self.current.values().cloned().collect(),
            },
            updates: Box::new(self),
        }
    }

    async fn refresh(&mut self) -> Result<(), ContinuityLost> {
        self.needs_refresh = true;
        let deadline = Instant::now() + OBSERVATION_SNAPSHOT_BUDGET;
        let result = tokio::time::timeout_at(
            deadline,
            read_stable_snapshot(&self.socket, &mut self.stream),
        )
        .await
        .unwrap_or_else(|_| {
            tracing::warn!("Herdr observation snapshot timed out; continuity lost");
            Err(ContinuityLost::Gap)
        });
        let mut refreshed = match result {
            Ok(refreshed) => refreshed,
            Err(lost) => {
                self.ended = Some(lost);
                self.record_observation(false);
                return Err(lost);
            }
        };
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        {
            if let Some(qualifier) = &mut self.qualifier {
                let evidence = qualifier
                    .reconcile(&mut refreshed, &self.current, deadline.into_std())
                    .await;
                self.claude.evidence = ClaudeEvidence::qualified(&refreshed, evidence);
            } else {
                self.claude
                    .refresh(&self.socket, &mut refreshed, &self.current, deadline)
                    .await;
            }
            let continuity_only = self.claude.continuity_only();
            verify_window_rebinds(
                &self.socket,
                &mut refreshed,
                &self.claude.evidence,
                deadline,
                self.codex_thread,
            )
            .await;
            self.pending = differences(&self.current, &refreshed);
            for id in refreshed.keys() {
                let old = self.reported_claude.get(id);
                let new = self.claude.evidence.get(id);
                if old == new {
                    continue;
                }
                if let Some(pane) = refreshed.get(id)
                    && self.current.get(id) == Some(pane)
                {
                    self.pending
                        .push_back(ObservationChange::PaneUpdated(pane.clone()));
                }
            }
            self.continuity_only = continuity_only;
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        {
            self.pending = differences(&self.current, &refreshed);
        }
        self.window_layout_changed = self.current.len() != refreshed.len()
            || refreshed.iter().any(|(id, pane)| {
                self.current
                    .get(id)
                    .is_none_or(|old| old.window_id != pane.window_id)
            });
        self.current = refreshed;
        self.needs_refresh = false;
        self.reconcile_at = Instant::now() + QUIET_RECONCILIATION_INTERVAL;
        self.record_observation(true);
        Ok(())
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn owned_updates(&mut self) {
        let Some(watch) = &mut self.owned else {
            return;
        };
        let current = watch.borrow_and_update();
        if *current == self.reported_owned {
            return;
        }
        for (id, pane) in &self.current {
            if current.get(id) != self.reported_owned.get(id) {
                self.pending
                    .push_back(ObservationChange::PaneUpdated(pane.clone()));
            }
        }
        self.reported_owned.clone_from(&current);
    }
}

impl ObservationUpdates for Updates {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn owned_launch(&self, target: &TargetId) -> Option<azami_plugin::worker::OwnedLaunch> {
        self.reported_owned.get(&target.0).cloned()
    }

    fn window_layout_changed(&self) -> bool {
        self.window_layout_changed && self.pending.is_empty()
    }

    fn refresh_has_pending_changes(&self) -> bool {
        !self.pending.is_empty()
    }

    fn continuity_only(&self, target: &TargetId) -> bool {
        self.reported_continuity.contains(&target.0)
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn qualified_foreground_process(
        &self,
        target: &TargetId,
    ) -> Option<(u32, std::num::NonZeroU64)> {
        let evidence = self.reported_claude.get(&target.0)?;
        (!evidence.continuity_only).then_some(evidence.process())
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn foreground_claude_conversation(&self, target: &TargetId) -> Option<&str> {
        let evidence = self.reported_claude.get(&target.0)?;
        (!evidence.continuity_only).then_some(evidence.owner.session_id.as_str())
    }

    fn next(&mut self) -> HostFuture<'_, Result<ObservationChange, ContinuityLost>> {
        Box::pin(async {
            if let Some(lost) = self.ended {
                return Err(lost);
            }
            loop {
                #[cfg(any(target_os = "linux", target_os = "macos"))]
                self.owned_updates();
                if let Some(change) = self.pending.pop_front() {
                    #[cfg(any(target_os = "linux", target_os = "macos"))]
                    {
                        let id = match &change {
                            ObservationChange::PaneUpdated(pane) => Some(&pane.target.0),
                            ObservationChange::PaneRemoved(target) => Some(&target.0),
                            _ => None,
                        };
                        if let Some(id) = id {
                            if let Some(evidence) = self.claude.evidence.get(id) {
                                self.reported_claude.insert(id.clone(), evidence.clone());
                            } else {
                                self.reported_claude.remove(id);
                            }
                        }
                    }
                    #[cfg(any(target_os = "linux", target_os = "macos"))]
                    match &change {
                        ObservationChange::PaneUpdated(pane)
                            if self.continuity_only.contains(&pane.target.0) =>
                        {
                            self.reported_continuity.insert(pane.target.0.clone());
                        }
                        ObservationChange::PaneUpdated(pane) => {
                            self.reported_continuity.remove(&pane.target.0);
                        }
                        ObservationChange::PaneRemoved(target) => {
                            self.reported_continuity.remove(&target.0);
                        }
                        _ => {}
                    }
                    return Ok(change);
                }
                if !self.needs_refresh {
                    #[cfg(any(target_os = "linux", target_os = "macos"))]
                    let owned_changed = async {
                        if let Some(watch) = &mut self.owned
                            && watch.changed().await.is_ok()
                        {
                            return;
                        }
                        std::future::pending::<()>().await;
                    };
                    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
                    let owned_changed = std::future::pending::<()>();
                    let native_changed = async {
                        #[cfg(any(target_os = "linux", target_os = "macos"))]
                        if let Some(qualifier) = &self.qualifier {
                            return qualifier.changed().await;
                        }
                        self.refresh.notified().await;
                    };
                    let result = tokio::select! {
                        event = self.stream.event() => event,
                        () = native_changed => Ok(()),
                        () = tokio::time::sleep_until(self.reconcile_at) => Ok(()),
                        () = owned_changed => continue,
                    };
                    if let Err(lost) = result {
                        self.ended = Some(lost);
                        self.record_observation(false);
                        return Err(lost);
                    }
                }
                self.refresh().await?;
            }
        })
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
impl ClaudeReconciliation {
    fn continuity_only(&self) -> BTreeSet<String> {
        self.evidence
            .iter()
            .filter(|(_, evidence)| evidence.continuity_only)
            .map(|(id, _)| id.clone())
            .collect()
    }

    async fn refresh(
        &mut self,
        socket: &Path,
        panes: &mut Panes,
        previous: &Panes,
        deadline: Instant,
    ) {
        self.reconcile(socket, panes, previous, deadline, |socket, pane, prior| {
            Box::pin(resolve_claude_pane(socket, pane, prior))
        })
        .await;
    }

    async fn reconcile(
        &mut self,
        socket: &Path,
        panes: &mut Panes,
        previous: &Panes,
        deadline: Instant,
        mut resolve: impl for<'a> FnMut(
            &'a Path,
            &'a mut PaneObservation,
            Option<&'a SessionId>,
        ) -> HostFuture<'a, Option<ClaudeEvidence>>
        + Send,
    ) {
        const DISCOVERY_BATCH: usize = 8;
        const PANE_BUDGET: Duration = Duration::from_millis(225);
        let provider_sessions: BTreeMap<_, _> = panes
            .iter()
            .filter(|(_, pane)| claude_candidate(pane))
            .map(|(id, pane)| {
                (
                    id.clone(),
                    pane.session.as_ref().map(|session| session.id.clone()),
                )
            })
            .collect();
        let cold = previous.is_empty();
        let earlier = std::mem::take(&mut self.evidence);
        let (mut known, unknown): (Vec<_>, Vec<_>) = provider_sessions.keys().partition(|id| {
            provider_sessions.get(*id).is_some_and(Option::is_some)
                || earlier.contains_key(*id)
                || self
                    .provider_sessions
                    .get(*id)
                    .is_some_and(|prior| Some(prior) != provider_sessions.get(*id))
        });
        // Resume after a budget cutoff. On a fresh pass, check changed provider
        // facts first. Unchecked panes lose their input evidence in either order.
        let resume = self.known_cursor.take();
        if let Some(start) = &resume {
            let first = known.partition_point(|id| **id < start.pane_id);
            known.rotate_left(first);
        } else {
            known.sort_by_key(|id| self.provider_sessions.get(*id) == provider_sessions.get(*id));
        }
        let first = unknown.partition_point(|id| {
            self.discovery_cursor
                .as_ref()
                .is_some_and(|cursor| *id <= cursor)
        });
        let discover = unknown
            .iter()
            .cycle()
            .skip(first)
            .take(DISCOVERY_BATCH.min(unknown.len()))
            .copied();
        let known_deadline = if unknown.is_empty() {
            deadline
        } else {
            deadline - PANE_BUDGET.min(deadline.saturating_duration_since(Instant::now()) / 2)
        };
        let known = known.into_iter().map(|id| (id, known_deadline, false));
        let discover = discover.map(|id| (id, deadline, true));
        for (id, deadline, discovering) in known.chain(discover) {
            let retry_interrupted = resume
                .as_ref()
                .is_some_and(|start| start.retry_interrupted && start.pane_id == *id);
            if Instant::now() >= deadline {
                if discovering {
                    break;
                }
                self.known_cursor.get_or_insert_with(|| KnownPaneStart {
                    pane_id: id.clone(),
                    retry_interrupted,
                });
                continue;
            }
            if discovering {
                self.discovery_cursor = Some(id.clone());
            }
            let pane = panes.get_mut(id).expect("candidate came from panes");
            let prior = previous
                .get(id)
                .and_then(|pane| pane.session.as_ref())
                .map(|session| &session.id);
            let pane_deadline = Instant::now() + PANE_BUDGET;
            let evidence =
                tokio::time::timeout_at(deadline.min(pane_deadline), resolve(socket, pane, prior))
                    .await;
            if !discovering && !retry_interrupted && evidence.is_err() && deadline < pane_deadline {
                self.known_cursor = Some(KnownPaneStart {
                    pane_id: id.clone(),
                    retry_interrupted: true,
                });
            }
            let evidence = evidence.ok().flatten();
            if let Some(evidence) = evidence
                && (!evidence.continuity_only
                    || cold
                    || (earlier
                        .get(id)
                        .is_some_and(|old| old.process() == evidence.process())
                        && pane
                            .session
                            .as_ref()
                            .is_some_and(|session| prior == Some(&session.id))))
            {
                self.evidence.insert(id.clone(), evidence);
            }
        }
        // A reported Claude identity requires fresh evidence in this refresh.
        for id in provider_sessions
            .keys()
            .filter(|id| !self.evidence.contains_key(*id))
        {
            panes
                .get_mut(id)
                .expect("candidate came from panes")
                .session = None;
        }
        self.provider_sessions = provider_sessions;
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn claude_candidate(pane: &PaneObservation) -> bool {
    pane.session.as_ref().is_none_or(|session| {
        session
            .agent_label
            .as_deref()
            .is_none_or(|label| label == "claude-code")
    })
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
async fn resolve_claude_pane(
    socket: &Path,
    pane: &mut PaneObservation,
    prior: Option<&SessionId>,
) -> Option<ClaudeEvidence> {
    if !claude_candidate(pane) {
        return None;
    }
    let mut process = None;
    pane.session = match crate::worker::resolve_claude(socket, &pane.target).await {
        Ok(observed)
            if !observed.continuity_only
                || prior == Some(&observed.identity.binding)
                || pane
                    .session
                    .as_ref()
                    .is_some_and(|session| session.id == observed.identity.binding) =>
        {
            process = Some(ClaudeEvidence {
                owner: observed.conversation,
                continuity_only: observed.continuity_only,
            });
            Some(SessionObservation {
                window_rebind_verified: false,
                id: observed.identity.binding,
                agent_label: Some(observed.identity.agent_label),
                activity: pane
                    .session
                    .as_ref()
                    .and_then(|session| session.activity.clone()),
            })
        }
        _ => None,
    };
    process
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) async fn raw_pane_at(
    socket: &Path,
    target: &TargetId,
) -> Result<Option<PaneObservation>, HostUnavailable> {
    let mut events = subscribe_lifecycle(socket)
        .await
        .map_err(|_| HostUnavailable)?;
    Ok(read_stable_snapshot(socket, &mut events)
        .await
        .map_err(|_| HostUnavailable)?
        .remove(&target.0))
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) async fn session_at(
    socket: &Path,
    target: &TargetId,
    expected: Option<&SessionId>,
) -> Result<Option<PaneObservation>, HostUnavailable> {
    let mut events = subscribe_lifecycle(socket)
        .await
        .map_err(|_| HostUnavailable)?;
    let mut pane = read_stable_snapshot(socket, &mut events)
        .await
        .map_err(|_| HostUnavailable)?
        .remove(&target.0);
    if let Some(pane) = &mut pane {
        resolve_claude_pane(socket, pane, expected).await;
        if pane.session.is_none() {
            reconcile_window_session(
                socket,
                pane,
                None,
                Instant::now() + Duration::from_millis(150),
            )
            .await;
        }
    }
    Ok(pane)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) fn claude_identity(target: &TargetId, session: String) -> NativeSessionIdentity {
    NativeSessionIdentity {
        target: target.clone(),
        binding: claude_binding(&session),
        agent_label: "claude-code".into(),
        id: session,
    }
}

fn differences(previous: &Panes, current: &Panes) -> VecDeque<ObservationChange> {
    let removed = previous
        .iter()
        .filter(|(id, _)| !current.contains_key(*id))
        .map(|(_, pane)| ObservationChange::PaneRemoved(pane.target.clone()));
    let updated = current
        .iter()
        .filter(|(id, pane)| previous.get(*id) != Some(*pane))
        .map(|(_, pane)| ObservationChange::PaneUpdated(pane.clone()));
    updated.chain(removed).collect()
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) async fn wait_for_session(
    socket: &Path,
    target: &TargetId,
    agent: &str,
    expected: &str,
) -> bool {
    const REPORT_BUDGET: Duration = Duration::from_secs(1);
    tokio::time::timeout(REPORT_BUDGET, async {
        for delay_ms in [0, 25, 25, 25, 25, 25, 125, 250, 400] {
            if delay_ms != 0 {
                tokio::time::sleep(Duration::from_millis(delay_ms)).await;
            }
            let Ok(mut wire) = Wire::request(
                socket,
                "pane",
                "pane.get",
                json!({"pane_id": target.0}),
                None,
            )
            .await
            else {
                return false;
            };
            let Ok(mut reply) = wire.response("pane", "pane_info").await else {
                return false;
            };
            let Ok(pane) = serde_json::from_value::<Pane>(reply["pane"].take()) else {
                return false;
            };
            if pane.pane_id != target.0 {
                return false;
            }
            if pane.agent_session.is_some_and(|session| {
                session.kind == "id"
                    && runtime_id(&session.agent) == Some(agent)
                    && session.value == expected
            }) {
                return true;
            }
        }
        false
    })
    .await
    .unwrap_or(false)
}

pub(crate) async fn subscribe_lifecycle(socket: &Path) -> Result<Wire, ContinuityLost> {
    let mut wire = Wire::request(
        socket,
        SUBSCRIPTION_ID,
        "events.subscribe",
        json!({"subscriptions": [
            {"type": "pane.created"},
            {"type": "pane.updated"},
            {"type": "pane.closed"},
            {"type": "pane.moved"},
            {"type": "pane.exited"},
            {"type": "pane.agent_detected"}
        ]}),
        None,
    )
    .await?;
    wire.response(SUBSCRIPTION_ID, "subscription_started")
        .await?;
    Ok(wire)
}
// Herdr has no shared snapshot/event sequence. Only publish a snapshot
// whose request completed without an observed invalidation on the same
// subscription. Discard that subscription on a gap.
async fn read_stable_snapshot(socket: &Path, stream: &mut Wire) -> Result<Panes, ContinuityLost> {
    read_during_continuity(stream, || snapshot(socket)).await
}

pub(crate) async fn read_during_continuity<T, F>(
    stream: &mut Wire,
    mut read: impl FnMut() -> F,
) -> Result<T, ContinuityLost>
where
    F: std::future::Future<Output = Result<T, ContinuityLost>>,
{
    for _ in 0..SNAPSHOT_ATTEMPTS {
        let reading = read();
        tokio::pin!(reading);
        let mut dirty = false;
        loop {
            tokio::select! {
                biased;
                event = stream.event() => {
                    event?;
                    dirty = true;
                }
                result = &mut reading => {
                    let panes = result?;
                    if !dirty {
                        return Ok(panes);
                    }
                    break;
                }
            }
        }
    }
    tracing::warn!("Herdr observation snapshots repeatedly invalidated; continuity lost");
    Err(ContinuityLost::Gap)
}

async fn snapshot(socket: &Path) -> Result<Panes, ContinuityLost> {
    let namespace = window_namespace(socket);
    let snapshot = read_snapshot::<SessionSnapshot>(socket).await?;
    let namespace = namespace.filter(|before| window_namespace(socket).as_ref() == Some(before));
    let mut panes = Panes::new();
    for pane in snapshot.panes {
        let key = pane.pane_id.clone();
        let mut observation = pane.into_observation()?;
        if let Some(namespace) = &namespace
            && let Some(terminal) = observation.window_id.take()
        {
            observation.window_id = Some(window_identity(namespace, &terminal));
        } else {
            observation.window_id = None;
        }
        if panes.insert(key, observation).is_some() {
            return Err(ContinuityLost::Gap);
        }
    }
    Ok(panes)
}

pub(crate) fn window_identity(namespace: &[u8; 32], terminal: &str) -> String {
    let mut digest = Sha256::new();
    digest.update(namespace);
    digest.update(terminal.as_bytes());
    hex::encode(digest.finalize())
}

pub(crate) fn window_namespace(socket: &Path) -> Option<[u8; 32]> {
    let path = socket.canonicalize().ok()?;
    let metadata = path.metadata().ok()?;
    if !metadata.file_type().is_socket() {
        return None;
    }
    let mut digest = Sha256::new();
    digest.update(b"herdr window v1");
    digest.update(metadata.dev().to_be_bytes());
    digest.update(metadata.ino().to_be_bytes());
    digest.update(metadata.ctime().to_be_bytes());
    digest.update(metadata.ctime_nsec().to_be_bytes());
    digest.update(path.as_os_str().as_bytes());
    Some(digest.finalize().into())
}

pub(crate) async fn window_id_at(
    socket: &Path,
    target: &TargetId,
) -> Result<Option<String>, HostUnavailable> {
    Ok(snapshot(socket)
        .await
        .map_err(|_| HostUnavailable)?
        .remove(&target.0)
        .and_then(|pane| pane.window_id))
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) async fn fresh_window_at(
    socket: &Path,
    target: &TargetId,
) -> Result<Option<String>, HostUnavailable> {
    let namespace = window_namespace(socket).ok_or(HostUnavailable)?;
    let snapshot = read_snapshot::<SessionSnapshot>(socket)
        .await
        .map_err(|_| HostUnavailable)?;
    if window_namespace(socket) != Some(namespace) {
        return Err(HostUnavailable);
    }
    let mut panes = snapshot
        .panes
        .into_iter()
        .filter(|pane| pane.pane_id == target.0);
    let Some(pane) = panes.next() else {
        return Ok(None);
    };
    if panes.next().is_some() {
        return Err(HostUnavailable);
    }
    Ok(pane
        .terminal_id
        .filter(|terminal| !terminal.is_empty() && pane.agent_session.is_none())
        .map(|terminal| window_identity(&namespace, &terminal)))
}

pub(crate) async fn read_snapshot<T: serde::de::DeserializeOwned>(
    socket: &Path,
) -> Result<T, ContinuityLost> {
    read_snapshot_from(snapshot_request(socket).await?).await
}

pub(crate) async fn endpoint_responds(socket: &Path) -> bool {
    tokio::time::timeout_at(snapshot_deadline(), async {
        let mut wire = snapshot_request(socket).await?;
        let reply: SnapshotProbeReply = wire.decode_frame().await?;
        Ok::<_, ContinuityLost>(reply.id == SNAPSHOT_ID && reply.result.kind == "session_snapshot")
    })
    .await
    .is_ok_and(|result| matches!(result, Ok(true)))
}

async fn snapshot_request(socket: &Path) -> Result<Wire, FirstRequestError> {
    Wire::request(socket, SNAPSHOT_ID, "session.snapshot", json!({}), None).await
}

async fn read_snapshot_from<T: serde::de::DeserializeOwned>(
    mut wire: Wire,
) -> Result<T, ContinuityLost> {
    let response = wire.response(SNAPSHOT_ID, "session_snapshot").await?;
    let snapshot: SnapshotResponse<T> =
        serde_json::from_value(response).map_err(|_| ContinuityLost::Gap)?;
    Ok(snapshot.snapshot)
}

pub(crate) async fn receipt_snapshot_match(
    socket: &Path,
    id: &str,
    agent: Option<&str>,
) -> Result<ReceiptSessionMatch, HostUnavailable> {
    let wire = match snapshot_request(socket).await {
        Ok(wire) => wire,
        Err(FirstRequestError::Connect(error))
            if matches!(
                error.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
            ) =>
        {
            return Ok(ReceiptSessionMatch::ObserverAbsent);
        }
        Err(_) => return Err(HostUnavailable),
    };
    let snapshot = read_snapshot_from::<SessionSnapshot>(wire)
        .await
        .map_err(|_| HostUnavailable)?;
    Ok(ReceiptSessionMatch::from_count(
        native_identities(snapshot)?
            .iter()
            .filter(|identity| {
                identity.id == id && agent.is_none_or(|agent| identity.agent_label == agent)
            })
            .count(),
    ))
}

pub(crate) async fn native_sessions(
    socket: &Path,
) -> Result<Vec<NativeSessionIdentity>, HostUnavailable> {
    let snapshot = read_snapshot::<SessionSnapshot>(socket)
        .await
        .map_err(|_| HostUnavailable)?;
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let candidates = snapshot
        .panes
        .iter()
        .filter(|pane| {
            pane.agent_session
                .as_ref()
                .is_none_or(|session| session.agent == "claude")
        })
        .map(|pane| TargetId(pane.pane_id.clone()))
        .collect::<Vec<_>>();
    let identities = native_identities(snapshot)?;
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let identities = {
        let mut identities = identities;
        identities.retain(|identity| identity.agent_label != "claude-code");
        for target in candidates {
            if let Ok(observed) = crate::worker::resolve_claude(socket, &target).await
                && !observed.continuity_only
            {
                identities.push(observed.identity);
            }
        }
        identities
    };
    Ok(identities)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) async fn native_sessions_at(
    socket: &Path,
    target: &TargetId,
) -> Result<Vec<NativeSessionIdentity>, HostUnavailable> {
    let mut panes = snapshot(socket).await.map_err(|_| HostUnavailable)?;
    if let Some(mut pane) = panes.remove(&target.0) {
        reconcile_window_session(
            socket,
            &mut pane,
            None,
            Instant::now() + Duration::from_millis(150),
        )
        .await;
        if let Some(session) = pane.session
            && session
                .agent_label
                .as_deref()
                .is_some_and(|agent| agent != "claude-code")
        {
            let binding = session.id;
            let [_, _, id] =
                serde_json::from_str::<[String; 3]>(&binding.0).map_err(|_| HostUnavailable)?;
            return Ok(vec![NativeSessionIdentity {
                target: pane.target,
                binding,
                agent_label: session.agent_label.unwrap_or_default(),
                id,
            }]);
        }
    }
    Ok(crate::worker::resolve_claude(socket, target)
        .await
        .ok()
        .filter(|observed| !observed.continuity_only)
        .map(|observed| observed.identity)
        .into_iter()
        .collect())
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) async fn inventory(
    socket: &Path,
    target: Option<&TargetId>,
    codex_thread: Option<CodexThreadProbe>,
) -> Result<TerminalInventory, HostUnavailable> {
    let namespace = if target.and(codex_thread).is_some() {
        Some(window_namespace(socket).ok_or(HostUnavailable)?)
    } else {
        None
    };
    let mut snapshot: SessionSnapshot = read_snapshot(socket).await.map_err(|_| HostUnavailable)?;
    if let Some(target) = target {
        snapshot.panes.retain(|pane| pane.pane_id == target.0);
    }
    if let (Some(namespace), [raw]) = (namespace, snapshot.panes.as_mut_slice()) {
        if window_namespace(socket) != Some(namespace) {
            return Err(HostUnavailable);
        }
        let mut pane = raw
            .clone()
            .into_observation()
            .map_err(|_| HostUnavailable)?;
        pane.window_id = pane
            .window_id
            .map(|terminal| window_identity(&namespace, &terminal));
        if qualify_dedicated_codex(socket, &mut pane, codex_thread, snapshot_deadline()).await {
            raw.agent_session = pane.session.and_then(|session| {
                let [source, agent, value] =
                    serde_json::from_str::<[String; 3]>(&session.id.0).ok()?;
                Some(AgentSession {
                    source,
                    agent,
                    value,
                    kind: "id".into(),
                })
            });
        }
    }
    let candidates = snapshot
        .panes
        .iter()
        .map(|pane| TerminalPane {
            target: TargetId(pane.pane_id.clone()),
            agent_label: pane
                .agent_session
                .as_ref()
                .map(|session| runtime_id(&session.agent).unwrap_or_default().to_owned()),
        })
        .collect();
    Ok(TerminalInventory {
        candidates,
        sessions: native_identities(snapshot)?,
    })
}

fn native_identities(
    snapshot: SessionSnapshot,
) -> Result<Vec<NativeSessionIdentity>, HostUnavailable> {
    let mut pane_ids = std::collections::BTreeSet::new();
    let mut identities = Vec::new();
    for pane in snapshot.panes {
        if pane.pane_id.is_empty() || !pane_ids.insert(pane.pane_id.clone()) {
            return Err(HostUnavailable);
        }
        if let Some(session) = pane.agent_session
            && let Some(binding) = session.binding_id()
        {
            identities.push(NativeSessionIdentity {
                target: TargetId(pane.pane_id),
                binding,
                agent_label: runtime_id(&session.agent).unwrap_or_default().to_owned(),
                id: session.value,
            });
        }
    }
    Ok(identities)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
use azami_plugin::claude_process::ForegroundProcess;

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) async fn foreground_processes(
    socket: &Path,
    target: &TargetId,
) -> Result<Vec<ForegroundProcess>, NativeRouteRejection> {
    let mut wire = foreground_request(socket, target).await?;
    query_foreground(&mut wire, target).await
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) async fn stamped_foreground(
    socket: &Path,
    target: &TargetId,
    uid: u32,
) -> Result<(Vec<TerminalProcess>, Option<TerminalPeer>), NativeRouteRejection> {
    let mut wire = foreground_request(socket, target).await?;
    let peer = wire.socket.get_ref().peer_cred().ok().and_then(|peer| {
        if peer.uid() != uid {
            return None;
        }
        let pid = u32::try_from(peer.pid()?).ok()?;
        let (start, _) = process_stamp(pid, uid)?;
        Some(TerminalPeer { uid, pid, start })
    });
    let processes = query_foreground(&mut wire, target).await?;
    let peer = peer.filter(|peer| {
        process_stamp(peer.pid, peer.uid).is_some_and(|(current, _)| current == peer.start)
    });
    Ok((
        processes
            .into_iter()
            .map(|process| TerminalProcess {
                pid: process.pid,
                name: process.name,
            })
            .collect(),
        peer,
    ))
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) async fn terminal_foreground(
    socket: &Path,
    target: &TargetId,
) -> Result<TerminalForeground, HostUnavailable> {
    let uid = worker_effective_uid().ok_or(HostUnavailable)?;
    let (processes, peer) = stamped_foreground(socket, target, uid)
        .await
        .map_err(|_| HostUnavailable)?;
    let peer = peer.ok_or(HostUnavailable)?;
    Ok(TerminalForeground {
        instance: (peer.pid, peer.start),
        pids: processes.into_iter().map(|process| process.pid).collect(),
    })
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
async fn foreground_request(
    socket: &Path,
    target: &TargetId,
) -> Result<Wire, NativeRouteRejection> {
    Wire::request(
        socket,
        "process",
        "pane.process_info",
        json!({"pane_id": target.0}),
        None,
    )
    .await
    .map_err(|_| NativeRouteRejection::ObservationUnavailable)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
async fn query_foreground(
    wire: &mut Wire,
    target: &TargetId,
) -> Result<Vec<ForegroundProcess>, NativeRouteRejection> {
    #[derive(Deserialize)]
    struct Response {
        process_info: ProcessInfo,
    }
    #[derive(Deserialize)]
    struct ProcessInfo {
        pane_id: String,
        foreground_processes: Vec<ForegroundProcess>,
    }
    let result = wire
        .response("process", "pane_process_info")
        .await
        .map_err(|_| NativeRouteRejection::ObservationUnavailable)?;
    let response: Response =
        serde_json::from_value(result).map_err(|_| NativeRouteRejection::ObservationUnavailable)?;
    if response.process_info.pane_id != target.0 {
        return Err(NativeRouteRejection::PaneMismatch);
    }
    Ok(response.process_info.foreground_processes)
}

#[derive(Deserialize)]
struct SnapshotResponse<T> {
    snapshot: T,
}

#[derive(Deserialize)]
struct SnapshotProbeReply {
    id: String,
    result: SnapshotProbeResult,
}

#[derive(Deserialize)]
struct SnapshotProbeResult {
    #[serde(rename = "type")]
    kind: String,
    #[serde(rename = "snapshot")]
    _snapshot: SnapshotShape,
}

#[derive(Deserialize)]
struct SnapshotShape {
    #[serde(rename = "panes", deserialize_with = "skip_panes")]
    _panes: (),
}

fn skip_panes<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<(), D::Error> {
    use serde::de::{IgnoredAny, SeqAccess, Visitor};

    struct Panes;

    impl<'de> Visitor<'de> for Panes {
        type Value = ();

        fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("a pane array")
        }

        fn visit_seq<S: SeqAccess<'de>>(self, mut panes: S) -> Result<(), S::Error> {
            while panes.next_element::<IgnoredAny>()?.is_some() {}
            Ok(())
        }
    }

    deserializer.deserialize_seq(Panes)
}

#[derive(Deserialize)]
struct SessionSnapshot {
    panes: Vec<Pane>,
}

#[derive(Clone, Deserialize)]
struct Pane {
    pane_id: String,
    terminal_id: Option<String>,
    workspace_id: Option<String>,
    label: Option<String>,
    agent_status: Option<String>,
    agent_session: Option<AgentSession>,
}

#[derive(Clone, Deserialize)]
pub(crate) struct AgentSession {
    agent: String,
    source: String,
    kind: String,
    value: String,
}

impl AgentSession {
    pub(crate) fn agent(&self) -> &str {
        &self.agent
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub(crate) fn is_claude(&self) -> bool {
        self.agent == "claude"
    }

    pub(crate) fn binding_id(&self) -> Option<SessionId> {
        (self.kind == "id" && !self.value.is_empty())
            .then(|| session_binding(&self.source, &self.agent, &self.value))
    }
}

pub(crate) fn claude_binding(session: &str) -> SessionId {
    session_binding("herdr:claude", "claude", session)
}

pub(crate) fn runtime_id(label: &str) -> Option<&'static str> {
    match label {
        "claude" => Some("claude-code"),
        "codex" => Some("codex"),
        _ => None,
    }
}

fn session_binding(source: &str, agent: &str, session: &str) -> SessionId {
    SessionId(json!([source, agent, session]).to_string())
}

impl Pane {
    fn into_observation(self) -> Result<PaneObservation, ContinuityLost> {
        if self.pane_id.is_empty() {
            return Err(ContinuityLost::Gap);
        }
        // Path references can contain local paths. Only host-issued IDs cross
        // the provider boundary, with the agent and source as their namespace.
        let session = self.agent_session.and_then(|session| {
            Some(SessionObservation {
                window_rebind_verified: false,
                id: session.binding_id()?,
                agent_label: Some(runtime_id(&session.agent).unwrap_or_default().to_owned()),
                activity: self.agent_status,
            })
        });
        Ok(PaneObservation {
            kind: azami_plugin::worker::TargetKind::Adapter,
            target: TargetId(self.pane_id),
            window_id: self.terminal_id.filter(|terminal| !terminal.is_empty()),
            workspace_id: self.workspace_id,
            label: self.label,
            session,
        })
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[derive(Debug, Eq, PartialEq, thiserror::Error)]
pub(crate) enum SeatingNoticeWait {
    #[error("window_or_conversation_changed")]
    WindowOrConversationChanged,
    #[error("screen_unavailable")]
    ScreenUnavailable,
    #[error("draft_visible")]
    DraftVisible,
    #[error("unrecognized_codex_screen")]
    UnrecognizedScreen,
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) async fn check_seating_screen(
    socket: &Path,
    target: &TargetId,
) -> Result<(), SeatingNoticeWait> {
    let unavailable = |_| SeatingNoticeWait::ScreenUnavailable;
    let mut wire = Wire::request(
        socket,
        "seating-screen",
        "pane.read",
        json!({"pane_id": target.0, "source": "visible", "format": "ansi"}),
        None,
    )
    .await
    .map_err(unavailable)?;
    let reply = wire
        .response("seating-screen", "pane_read")
        .await
        .map_err(|_| SeatingNoticeWait::ScreenUnavailable)?;
    let read = &reply["read"];
    if read["pane_id"].as_str() != Some(target.0.as_str())
        || read["source"].as_str() != Some("visible")
        || read["format"].as_str() != Some("ansi")
        || read["truncated"].as_bool() != Some(false)
    {
        return Err(SeatingNoticeWait::ScreenUnavailable);
    }
    check_fresh_codex_screen(
        read["text"]
            .as_str()
            .ok_or(SeatingNoticeWait::ScreenUnavailable)?,
    )
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn check_fresh_codex_screen(screen: &str) -> Result<(), SeatingNoticeWait> {
    use SeatingNoticeWait::{DraftVisible, UnrecognizedScreen};

    let rows: Vec<_> = screen
        .lines()
        .map(|row| sgr_text(row).map(|text| (row, text)))
        .collect::<Option<_>>()
        .ok_or(UnrecognizedScreen)?;
    let mut rows = rows.iter().filter(|(_, text)| !text.trim().is_empty());
    let (_, header) = rows.next().ok_or(UnrecognizedScreen)?;
    let version = header
        .trim()
        .strip_prefix(">_ OpenAI Codex (v")
        .and_then(|rest| rest.strip_suffix(')'))
        .ok_or(UnrecognizedScreen)?;
    let parts: Vec<_> = version.split('.').collect();
    if parts.len() != 3
        || !parts
            .iter()
            .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
    {
        return Err(UnrecognizedScreen);
    }
    let (_, directory) = rows.next().ok_or(UnrecognizedScreen)?;
    let directory = directory.trim();
    if !directory.starts_with(['/', '~']) {
        return Err(UnrecognizedScreen);
    }

    // The startup space contains either artwork or the welcome menu.
    // Require their observed shapes so transcript output is refused.
    let border = |text: &str| text.chars().count() >= 3 && text.chars().all(|ch| ch == '─');
    let mut welcome_menu = false;
    let open = loop {
        let (_, text) = rows.next().ok_or(UnrecognizedScreen)?;
        if border(text) {
            break text;
        }
        let text = text.trim();
        if text == "To get started, describe a task or try one of these commands:" {
            welcome_menu = true;
        } else if welcome_menu {
            let (command, description) = text.split_once(" - ").ok_or(UnrecognizedScreen)?;
            if !command.strip_prefix('/').is_some_and(|name| {
                !name.is_empty()
                    && name
                        .bytes()
                        .all(|byte| byte.is_ascii_lowercase() || byte == b'-')
            }) || description.is_empty()
            {
                return Err(UnrecognizedScreen);
            }
        } else if !text
            .chars()
            .all(|ch| ch == ' ' || ('⠀'..='⣿').contains(&ch))
        {
            return Err(UnrecognizedScreen);
        }
    };
    let (ansi, input) = rows.next().ok_or(UnrecognizedScreen)?;
    let prompt = input.strip_prefix('›').ok_or(UnrecognizedScreen)?;
    let (_, close) = rows.next().ok_or(UnrecognizedScreen)?;
    if close != open {
        return Err(DraftVisible);
    }

    // Herdr's ANSI renderer resets each style run. The placeholder alone is
    // dim; typing the same words yields an ordinary text run.
    if ansi
        .strip_suffix("\x1b[0m")
        .and_then(|row| row.rsplit_once("\x1b[2m"))
        .is_some_and(|(prefix, placeholder)| {
            placeholder == "Ask Codex to do anything"
                && sgr_text(prefix).is_some_and(|text| text == "› ")
        })
    {
        // The shortcut hint can be visible before the model status row.
        let mut shortcuts = rows.next();
        if let Some((ansi_status, status)) = shortcuts
            && shortcut_hint_suffix(status).is_none()
        {
            let (model, cwd) = status.trim().split_once(" · ").ok_or(UnrecognizedScreen)?;
            let (ansi_model, ansi_cwd) = ansi_status.split_once(" · ").ok_or(UnrecognizedScreen)?;
            if !ansi_model.contains("\x1b[38;")
                || !ansi_cwd.contains("\x1b[38;")
                || model.is_empty()
                || !model
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b" ._-".contains(&byte))
            {
                return Err(UnrecognizedScreen);
            }
            if !status_directory_matches(directory, cwd) {
                // A narrow pane can wrap the path into a second row in the same style.
                let mismatch = UnrecognizedScreen;
                let (continuation, _) = rows.next().ok_or(mismatch)?;
                let continuation = status_directory_continuation(ansi_cwd, continuation)
                    .ok_or(UnrecognizedScreen)?;
                if !status_directory_matches(directory, &format!("{cwd}{continuation}")) {
                    return Err(UnrecognizedScreen);
                }
            }
            shortcuts = rows.next();
        }
        if let Some((_, shortcuts)) = shortcuts {
            let invalid = UnrecognizedScreen;
            let rest = shortcut_hint_suffix(shortcuts).ok_or(invalid)?;
            if !rest.is_empty() {
                let (count, label) = rest
                    .strip_prefix("⚠ ")
                    .and_then(|warning| warning.split_once(' '))
                    .ok_or(UnrecognizedScreen)?;
                if count.parse::<u32>().is_err()
                    || !matches!(label, "warning · f2 to view" | "warnings · f2 to view")
                {
                    return Err(UnrecognizedScreen);
                }
            }
        }
        if rows.next().is_some() {
            return Err(UnrecognizedScreen);
        }
        return Ok(());
    }
    if prompt.trim().is_empty() {
        Err(UnrecognizedScreen)
    } else {
        Err(DraftVisible)
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn shortcut_hint_suffix(text: &str) -> Option<&str> {
    let text = text.trim();
    text.strip_prefix("← for agents · ")
        .unwrap_or(text)
        .strip_prefix("? for shortcuts")
        .map(str::trim)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn status_directory_matches(header: &str, status: &str) -> bool {
    if header == status {
        return true;
    }
    // Codex elides whole components in the short header, with the full path
    // still present below the input frame.
    header.split_once("/…/").is_some_and(|(prefix, suffix)| {
        status
            .strip_prefix(prefix)
            .and_then(|path| path.strip_prefix('/'))
            .and_then(|path| path.strip_suffix(suffix))
            .and_then(|path| path.strip_suffix('/'))
            .is_some_and(|omitted| omitted.split('/').all(|component| !component.is_empty()))
    })
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn status_directory_continuation<'a>(styled_path: &str, row: &'a str) -> Option<&'a str> {
    let start = "\x1b[0m\x1b[38;";
    let (color, _) = styled_path
        .trim_start()
        .strip_prefix(start)?
        .split_once('m')?;
    let continuation = row
        .trim_start()
        .strip_prefix(start)?
        .strip_prefix(color)?
        .strip_prefix('m')?
        .strip_suffix("\x1b[0m")?;
    (!continuation.is_empty() && !continuation.contains('\x1b')).then_some(continuation)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn sgr_text(row: &str) -> Option<String> {
    let mut runs = row.split("\x1b[");
    let mut text = runs.next()?.to_owned();
    for run in runs {
        let (style, visible) = run.split_once('m')?;
        if !style
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b';')
        {
            return None;
        }
        text.push_str(visible);
    }
    (!text.chars().any(char::is_control)).then_some(text)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) async fn seating_prompt_before(
    socket: &Path,
    deadline: Instant,
    params: Value,
) -> Result<Value, azami_plugin::SubmissionOutcome> {
    use azami_plugin::{NonSubmissionReason, SubmissionOutcome};

    let method = "agent.prompt";
    let elapsed = SubmissionOutcome::DefinitiveNonSubmission(NonSubmissionReason::DeadlineExpired);
    if Instant::now() >= deadline {
        return Err(elapsed);
    }
    let mut wire = Wire::request(socket, method, method, params, Some(deadline))
        .await
        .map_err(|error| match error {
            FirstRequestError::Connect(_) => SubmissionOutcome::Unavailable,
            FirstRequestError::DeadlineBeforeWrite => elapsed,
            FirstRequestError::Encode | FirstRequestError::Write => SubmissionOutcome::Uncertain,
        })?;
    // Herdr closes the connection after each ordinary request. A lost reply
    // once writing has started cannot prove that no input was sent.
    tokio::time::timeout_at(deadline, async {
        let frame = wire.frame().await.ok()?;
        (frame["id"] == method).then_some(frame)
    })
    .await
    .ok()
    .flatten()
    .ok_or(SubmissionOutcome::Uncertain)
}

pub(crate) struct Wire {
    socket: BufReader<UnixStream>,
    frame: Vec<u8>,
}

impl Wire {
    async fn request(
        path: &Path,
        id: &str,
        method: &str,
        params: Value,
        deadline: Option<Instant>,
    ) -> Result<Self, FirstRequestError> {
        let mut bytes = serde_json::to_vec(&json!({"id": id, "method": method, "params": params}))
            .map_err(|_| FirstRequestError::Encode)?;
        bytes.push(b'\n');
        let socket = connect_and_write(path, &bytes, deadline).await?;
        Ok(Self {
            socket: BufReader::new(socket),
            frame: Vec::new(),
        })
    }

    async fn frame(&mut self) -> Result<Value, ContinuityLost> {
        self.decode_frame().await
    }

    async fn decode_frame<T: serde::de::DeserializeOwned>(&mut self) -> Result<T, ContinuityLost> {
        let remaining = MAX_FRAME_BYTES.saturating_sub(self.frame.len()) as u64;
        // read_until preserves partial bytes when it loses a select race.
        (&mut self.socket)
            .take(remaining)
            .read_until(b'\n', &mut self.frame)
            .await
            .map_err(|_| ContinuityLost::Disconnected)?;
        if self.frame.last() != Some(&b'\n') {
            return Err(if self.frame.len() == MAX_FRAME_BYTES {
                ContinuityLost::Gap
            } else {
                ContinuityLost::Disconnected
            });
        }
        let result = serde_json::from_slice(&self.frame).map_err(|_| ContinuityLost::Gap);
        self.frame.clear();
        result
    }

    async fn response(&mut self, id: &str, kind: &str) -> Result<Value, ContinuityLost> {
        let mut frame = self.frame().await?;
        if frame["id"].as_str() != Some(id) || frame["result"]["type"].as_str() != Some(kind) {
            return Err(ContinuityLost::Gap);
        }
        Ok(frame["result"].take())
    }

    async fn event(&mut self) -> Result<(), ContinuityLost> {
        let frame = self.frame().await?;
        if !frame["event"].is_string() || frame.get("data").is_none() {
            // An events_lost error is an explicit gap. An unexpected frame
            // also breaks continuity because this is a dedicated subscription.
            return Err(ContinuityLost::Gap);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::{io::AsyncWriteExt as _, net::UnixListener, time::timeout};

    use super::*;

    #[test]
    fn terminal_labels_map_to_only_their_exact_runtime_id() {
        assert_eq!(runtime_id("claude"), Some("claude-code"));
        assert_eq!(runtime_id("codex"), Some("codex"));
        for label in ["unknown", "claude-code", "Claude", " claude "] {
            assert_eq!(runtime_id(label), None, "{label}");
        }
    }

    #[test]
    fn native_identities_preserve_the_provider_binding_and_reject_duplicate_panes() {
        let pane = |kind: &str| {
            serde_json::from_value(json!({
                "pane_id": "pane",
                "agent_session": {"agent": "codex", "source": "herdr:codex", "kind": kind, "value": "session"}
            })).unwrap()
        };
        let identities = |panes| native_identities(SessionSnapshot { panes });
        let observed = Pane::into_observation(pane("id")).unwrap().session.unwrap();
        assert_eq!(
            identities(vec![pane("id")]).unwrap(),
            [NativeSessionIdentity {
                target: TargetId("pane".into()),
                binding: observed.id,
                agent_label: "codex".into(),
                id: "session".into(),
            }]
        );
        assert!(identities(vec![pane("path")]).unwrap().is_empty());
        assert!(identities(vec![pane("id"), pane("id")]).is_err());
    }

    async fn accept(listener: &UnixListener) -> Wire {
        let (socket, _) = listener.accept().await.unwrap();
        Wire {
            socket: BufReader::new(socket),
            frame: Vec::new(),
        }
    }

    async fn send(wire: &mut Wire, value: Value) {
        let mut payload = serde_json::to_vec(&value).unwrap();
        payload.push(b'\n');
        wire.socket.get_mut().write_all(&payload).await.unwrap();
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn seating_screen_requires_a_known_header_and_checks_the_entire_footer() {
        let empty = concat!(
            ">_ OpenAI Codex (v0.179.0)\n     ~/project\n────\n",
            "› \x1b[2mAsk Codex to do anything\x1b[0m\n────\n",
            "  \x1b[38;2;246;226;183mGPT-6-Sol default\x1b[0m · \x1b[38;2;171;223;167m~/project\x1b[0m\n",
            "  ← for agents · ? for shortcuts     ⚠ 1 warning · f2 to view\n",
        );
        assert_eq!(check_fresh_codex_screen(empty), Ok(()));
        for unknown in [
            format!("{empty}────\n› A draft in a second box\n────"),
            empty.replace("(v0.179.0)", "(version unavailable)"),
            empty.replace("(v0.179.0)", "(vunknown)"),
            empty.replace("\x1b[2m", ""),
            empty.replace("\x1b[38;2;246;226;183m", ""),
        ] {
            assert!(check_fresh_codex_screen(&unknown).is_err(), "{unknown:?}");
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn seating_screen_accepts_the_stock_codex_shortcut_footer() {
        // Codex 0.179.0 in Herdr 0.9.5, from pane.read (visible, ansi).
        // The working directory is the only redaction.
        let empty: String = serde_json::from_str(include_str!(
            "../tests/fixtures/codex-fresh-shortcut-footer.json"
        ))
        .unwrap();
        assert_eq!(check_fresh_codex_screen(&empty), Ok(()));

        let draft = empty.replace(
            "\x1b[0m\x1b[2mAsk Codex to do anything\x1b[0m",
            "Draft text only",
        );
        assert_ne!(draft, empty);
        assert_eq!(
            check_fresh_codex_screen(&draft),
            Err(SeatingNoticeWait::DraftVisible)
        );
        let transcript = format!("{empty}\nUnexpected transcript");
        assert_eq!(
            check_fresh_codex_screen(&transcript),
            Err(SeatingNoticeWait::UnrecognizedScreen)
        );
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn seating_screen_accepts_the_wrapped_codex_status_directory() {
        // Stock Codex 0.179.0 in a 42-column pane, with the directory redacted.
        let narrow: String = serde_json::from_str(include_str!(
            "../tests/fixtures/codex-fresh-wrapped-status.json"
        ))
        .unwrap();
        assert_eq!(check_fresh_codex_screen(&narrow), Ok(()));
        for mismatch in [
            narrow.replace("screen.sample/project", "screen.sample/other"),
            narrow.replace(
                "\x1b[38;2;171;223;167mscreen.sample",
                "\x1b[38;2;255;255;255mscreen.sample",
            ),
        ] {
            assert_ne!(mismatch, narrow);
            assert_eq!(
                check_fresh_codex_screen(&mismatch),
                Err(SeatingNoticeWait::UnrecognizedScreen)
            );
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test]
    async fn seating_notice_writes_once_only_to_fresh_foreground_codex() {
        use azami_plugin::{SubmissionOutcome, WorkerProvider, worker::ProviderSettings};
        use std::num::NonZeroU64;

        let fresh = ">_ OpenAI Codex (v0.179.0)\n     ~/project\n\n  ⣀⣤⣤⣤⣀\n";
        let prompt = "\x1b[0m\x1b[1m›\x1b[0m ";
        let empty =
            format!("{fresh}────\n{prompt}\x1b[0m\x1b[2mAsk Codex to do anything\x1b[0m\n────");
        let draft = |text| format!("{fresh}────\n{prompt}{text}\n────");
        let menu = empty.replace(
            "  ⣀⣤⣤⣤⣀",
            "  To get started, describe a task or try one of these commands:\n\n  /init - create instructions",
        );
        let one = draft("A draft");
        let multi = draft("first line\n  second line");
        let japanese = draft("日本語の書きかけ");
        let looks_empty = draft("Ask Codex to do anything");
        let established = empty.replacen("  ⣀⣤⣤⣤⣀", "• Earlier reply", 1);
        for (foreground, terminal, has_session, screen, window_after_read, reply, should_submit) in [
            (
                "codex",
                "original",
                false,
                Some(empty.as_str()),
                Some(("original", false)),
                true,
                true,
            ),
            (
                "codex",
                "original",
                false,
                Some(menu.as_str()),
                Some(("original", false)),
                true,
                true,
            ),
            (
                "codex",
                "original",
                false,
                Some(empty.as_str()),
                Some(("original", false)),
                false,
                true,
            ),
            (
                "codex",
                "original",
                false,
                Some(empty.as_str()),
                Some(("replacement", false)),
                true,
                false,
            ),
            (
                "codex",
                "original",
                false,
                Some(empty.as_str()),
                Some(("original", true)),
                true,
                false,
            ),
            ("zsh", "original", false, None, None, true, false),
            ("codex", "replacement", false, None, None, true, false),
            ("codex", "original", true, None, None, true, false),
            ("codex", "original", false, None, None, true, false),
            ("codex", "original", false, Some(&one), None, true, false),
            ("codex", "original", false, Some(&multi), None, true, false),
            (
                "codex",
                "original",
                false,
                Some(&japanese),
                None,
                true,
                false,
            ),
            (
                "codex",
                "original",
                false,
                Some(&looks_empty),
                None,
                true,
                false,
            ),
            (
                "codex",
                "original",
                false,
                Some(&established),
                None,
                true,
                false,
            ),
        ] {
            let directory = tempfile::tempdir_in("/tmp").unwrap();
            let socket = directory.path().join("notice.sock");
            let listener = UnixListener::bind(&socket).unwrap();
            let window = window_identity(&window_namespace(&socket).unwrap(), "original");
            let host = crate::worker::HerdrWorkerProvider::new(socket)
                .activate(ProviderSettings::new(NonZeroU64::new(1_000).unwrap()))
                .unwrap();
            let target = TargetId("pane".into());
            let notice = "azami: You joined team test.";
            let snapshot_response = async |terminal, has_session: bool| {
                let mut wire = accept(&listener).await;
                let request = wire.frame().await.unwrap();
                assert_eq!(request["method"], "session.snapshot");
                let session = has_session.then(|| json!({
                    "agent": "codex", "source": "herdr:codex", "kind": "id", "value": "already-started"
                }));
                send(
                    &mut wire,
                    json!({
                        "id": request["id"],
                        "result": {"type": "session_snapshot", "snapshot": {
                            "panes": [{
                                "pane_id": "pane", "terminal_id": terminal, "agent_session": session
                            }]
                        }}
                    }),
                )
                .await;
            };
            let serve = async {
                let mut wire = accept(&listener).await;
                let request = wire.frame().await.unwrap();
                assert_eq!(request["method"], "pane.process_info");
                send(
                    &mut wire,
                    json!({
                        "id": request["id"],
                        "result": {"type": "pane_process_info", "process_info": {
                            "pane_id": "pane",
                            "foreground_processes": [{"name": foreground, "pid": 123}]
                        }}
                    }),
                )
                .await;
                if foreground == "codex" {
                    snapshot_response(terminal, has_session).await;
                }
                if foreground == "codex" && terminal == "original" && !has_session {
                    let mut wire = accept(&listener).await;
                    let request = wire.frame().await.unwrap();
                    assert_eq!(request["method"], "pane.read");
                    assert_eq!(
                        request["params"],
                        json!({"pane_id": "pane", "source": "visible", "format": "ansi"})
                    );
                    if let Some(screen) = screen {
                        send(
                            &mut wire,
                            json!({
                                "id": request["id"], "result": {"type": "pane_read", "read": {
                                    "pane_id": "pane", "source": "visible", "format": "ansi",
                                    "truncated": false, "text": screen
                                }}
                            }),
                        )
                        .await;
                    }
                }
                if let Some((terminal, has_session)) = window_after_read {
                    snapshot_response(terminal, has_session).await;
                }
                if should_submit {
                    let mut wire = accept(&listener).await;
                    let request = wire.frame().await.unwrap();
                    assert_eq!(request["method"], "agent.prompt");
                    assert_eq!(request["params"], json!({"target": "pane", "text": notice}));
                    if reply {
                        send(
                            &mut wire,
                            json!({
                                "id": request["id"], "result": {"type": "agent_prompted"}
                            }),
                        )
                        .await;
                    }
                }
            };
            let (outcome, ()) = tokio::time::timeout(Duration::from_secs(5), async {
                tokio::join!(
                    host.submit_seating_notice(
                        &target,
                        &window,
                        notice,
                        std::time::Instant::now() + Duration::from_secs(2),
                    ),
                    serve,
                )
            })
            .await
            .unwrap();
            match (should_submit, reply) {
                (true, true) => assert!(matches!(outcome, SubmissionOutcome::ConfirmedHandoff(_))),
                (true, false) => assert_eq!(outcome, SubmissionOutcome::Uncertain),
                (false, _) => assert_eq!(outcome, SubmissionOutcome::Unavailable),
            }
            assert!(
                tokio::time::timeout(Duration::from_millis(10), listener.accept())
                    .await
                    .is_err()
            );
        }
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn macos_observation_preserves_every_foreground_process() {
        let directory = tempfile::tempdir_in("/tmp").unwrap();
        let path = directory.path().join("herdr.sock");
        let listener = UnixListener::bind(&path).unwrap();
        for names in [
            vec!["2.1.346"],
            vec!["claude"],
            vec![],
            vec!["claude", "caffeinate"],
        ] {
            let response = async {
                let mut wire = accept(&listener).await;
                let request = wire.frame().await.unwrap();
                assert_eq!(request["method"], "pane.process_info");
                assert_eq!(request["params"]["pane_id"], "pane");
                let processes: Vec<_> = names
                    .iter()
                    .enumerate()
                    .map(|(index, name)| json!({"name": name, "pid": index + 1}))
                    .collect();
                send(
                    &mut wire,
                    json!({
                        "id": request["id"],
                        "result": {
                            "type": "pane_process_info",
                            "process_info": {"pane_id": "pane", "foreground_processes": processes}
                        }
                    }),
                )
                .await;
            };
            let target = TargetId("pane".into());
            let (observed, ()) = timeout(Duration::from_secs(1), async {
                tokio::join!(
                    stamped_foreground(&path, &target, worker_effective_uid().unwrap()),
                    response
                )
            })
            .await
            .unwrap();
            let (observed, peer) = observed.unwrap();
            let peer = peer.unwrap();
            assert_eq!(peer.pid, std::process::id());
            assert_eq!(process_stamp(peer.pid, peer.uid).unwrap().0, peer.start);
            assert_eq!(
                observed
                    .iter()
                    .map(|process| process.name.as_str())
                    .collect::<Vec<_>>(),
                names
            );
        }
    }

    async fn serve_snapshot(listener: &UnixListener, pane: Value) {
        serve_panes(listener, vec![pane]).await;
    }

    #[tokio::test]
    async fn window_identity_tracks_the_terminal_and_named_session() {
        use azami_plugin::worker::{ProviderSettings, WorkerHost, WorkerProvider};
        use std::num::NonZeroU64;

        async fn observed_window(listener: &UnixListener, path: &Path, session: &str) -> String {
            let host = crate::worker::HerdrWorkerProvider::new(path.to_path_buf())
                .activate(ProviderSettings::new(NonZeroU64::new(1_000).unwrap()))
                .unwrap();
            let host: Arc<dyn WorkerHost> = Arc::from(host);
            let publish = async {
                let (mut wire, request) = accept_snapshot(listener).await;
                reply_snapshot(
                    &mut wire,
                    &request,
                    vec![json!({
                        "pane_id": "w1:p1",
                        "terminal_id": "terminal",
                        "agent_session": {
                            "agent": "codex", "source": "herdr:codex", "kind": "id", "value": session,
                        },
                    })],
                )
                .await;
            };
            let target = TargetId("w1:p1".into());
            let (identity, ()) = tokio::join!(WorkerHost::window_id_at(&host, &target), publish);
            identity.unwrap().unwrap()
        }
        let directory = tempfile::tempdir().unwrap();
        let first_path = directory.path().join("first.sock");
        let second_path = directory.path().join("second.sock");
        let first = UnixListener::bind(&first_path).unwrap();
        let second = UnixListener::bind(&second_path).unwrap();
        let expected = observed_window(&first, &first_path, "original").await;
        assert_eq!(observed_window(&first, &first_path, "new").await, expected);
        assert_ne!(
            observed_window(&second, &second_path, "original").await,
            expected
        );
    }

    async fn serve_panes(listener: &UnixListener, panes: Vec<Value>) {
        let process_probes = panes
            .iter()
            .filter(|pane| {
                let session = &pane["agent_session"];
                session.is_null()
                    || (pane["terminal_id"].is_string()
                        && matches!(session["agent"].as_str(), Some("codex" | "claude")))
            })
            .map(|pane| {
                (
                    pane["pane_id"].clone(),
                    pane["agent_session"]["agent"] == "codex",
                )
            })
            .collect::<Vec<_>>();
        let (mut wire, request) = accept_snapshot(listener).await;
        reply_snapshot(&mut wire, &request, panes.clone()).await;
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        for (id, window_check) in process_probes {
            if window_check {
                let (mut wire, request) = accept_snapshot(listener).await;
                reply_snapshot(&mut wire, &request, panes.clone()).await;
            }
            let mut wire = accept(listener).await;
            let request = wire.frame().await.unwrap();
            assert_eq!(request["method"], "pane.process_info");
            send(
                &mut wire,
                json!({"id": request["id"], "result": {
                    "type": "pane_process_info",
                    "process_info": {"pane_id": id, "foreground_processes": []}
                }}),
            )
            .await;
        }
    }

    async fn accept_snapshot(listener: &UnixListener) -> (Wire, Value) {
        let mut wire = accept(listener).await;
        let request = wire.frame().await.unwrap();
        assert_eq!(request["method"], "session.snapshot");
        (wire, request)
    }

    async fn reply_snapshot(wire: &mut Wire, request: &Value, panes: Vec<Value>) {
        send(
            wire,
            json!({
                "id": request["id"],
                "result": {
                    "type": "session_snapshot",
                    "snapshot": {"panes": panes}
                }
            }),
        )
        .await;
    }

    #[tokio::test]
    async fn endpoint_probe_checks_the_envelope_without_decoding_panes() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("herdr.sock");
        let socket = UnixListener::bind(&path).unwrap();
        for (id, kind, snapshot, expected) in [
            (
                SNAPSHOT_ID,
                "session_snapshot",
                json!({"panes": [null, {"pane_id": 42}]}),
                true,
            ),
            ("unrelated", "session_snapshot", json!({"panes": []}), false),
            (SNAPSHOT_ID, "other", json!({"panes": []}), false),
            (
                SNAPSHOT_ID,
                "session_snapshot",
                json!({"panes": null}),
                false,
            ),
            (SNAPSHOT_ID, "session_snapshot", json!({}), false),
        ] {
            let respond = async {
                let (mut wire, request) = accept_snapshot(&socket).await;
                assert_eq!(request["id"], SNAPSHOT_ID);
                send(
                    &mut wire,
                    json!({"id": id, "result": {"type": kind, "snapshot": snapshot}}),
                )
                .await;
            };
            let (available, ()) = tokio::join!(endpoint_responds(&path), respond);
            assert_eq!(available, expected);
        }
    }

    async fn accept_subscription(listener: &UnixListener) -> Wire {
        let mut subscription = accept(listener).await;
        let frame = subscription.frame().await.unwrap();
        assert_eq!(frame["method"], "events.subscribe");
        assert_eq!(
            frame["params"]["subscriptions"],
            json!([
                {"type": "pane.created"},
                {"type": "pane.updated"},
                {"type": "pane.closed"},
                {"type": "pane.moved"},
                {"type": "pane.exited"},
                {"type": "pane.agent_detected"}
            ])
        );
        send(
            &mut subscription,
            json!({"id": frame["id"], "result": {"type": "subscription_started"}}),
        )
        .await;
        subscription
    }

    async fn subscribe(listener: &UnixListener, label: &str) -> Wire {
        let subscription = accept_subscription(listener).await;
        serve_snapshot(listener, json!({"pane_id": "w1:p1", "label": label})).await;
        subscription
    }

    async fn observe_fixture(
        path: Arc<PathBuf>,
        listener: &UnixListener,
        label: &str,
    ) -> (ObservationSubscription, Wire) {
        let (observed, subscription) = tokio::join!(observe(path), subscribe(listener, label));
        (observed.unwrap(), subscription)
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test]
    async fn health_tracks_empty_snapshots_and_disconnect_without_pane_changes() {
        let directory = tempfile::tempdir().unwrap();
        let path = Arc::new(directory.path().join("herdr.sock"));
        let listener = UnixListener::bind(path.as_ref()).unwrap();
        let refresh = Arc::<tokio::sync::Notify>::default();
        let (status, mut changes) = tokio::sync::watch::channel(None);
        let open = async {
            let stream = accept_subscription(&listener).await;
            let (mut wire, request) = accept_snapshot(&listener).await;
            reply_snapshot(&mut wire, &request, Vec::new()).await;
            stream
        };
        let (subscription, stream) = tokio::join!(
            observe_qualified(path.clone(), refresh.clone(), (None, None, None), status),
            open
        );
        let mut subscription = subscription.unwrap();
        assert!(subscription.initial.panes.is_empty());
        let first = changes.borrow_and_update().clone().unwrap();
        assert_eq!(&first.endpoint, path.as_ref());
        assert!(first.available);
        refresh.notify_one();
        timeout(Duration::from_secs(3), async {
            tokio::select! {
                change = subscription.updates.next() => panic!("unexpected pane change: {change:?}"),
                () = async {
                    let (mut wire, request) = accept_snapshot(&listener).await;
                    reply_snapshot(&mut wire, &request, Vec::new()).await;
                    changes.changed().await.unwrap();
                } => {}
            }
        }).await.unwrap();
        let refreshed = changes.borrow_and_update().clone().unwrap();
        assert!(refreshed.available);
        assert!(refreshed.observed_at_unix_ms >= first.observed_at_unix_ms);
        drop(stream);
        assert!(subscription.updates.next().await.is_err());
        let lost = changes.borrow().clone().unwrap();
        assert!(!lost.available);
        assert!(lost.observed_at_unix_ms >= refreshed.observed_at_unix_ms);
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test]
    async fn rebind_proof_stays_with_the_snapshot_window_and_socket_generation() {
        for (terminal_after, reconnect, verified) in [
            ("initial", false, true),
            ("replacement", false, false),
            ("initial", true, false),
        ] {
            let directory = tempfile::tempdir_in("/tmp").unwrap();
            let socket = directory.path().join("herdr.sock");
            let mut listener = UnixListener::bind(&socket).unwrap();
            let pane = PaneObservation {
                kind: azami_plugin::worker::TargetKind::Adapter,
                target: TargetId("pane".into()),
                workspace_id: None,
                window_id: Some(window_identity(
                    &window_namespace(&socket).unwrap(),
                    "initial",
                )),
                label: None,
                session: None,
            };
            let (observed, ready) = tokio::sync::oneshot::channel();
            let (proving, started) = tokio::sync::oneshot::channel();
            let snapshot = async |listener: &UnixListener, terminal: &str| {
                let (mut wire, request) = accept_snapshot(listener).await;
                reply_snapshot(
                    &mut wire,
                    &request,
                    vec![json!({"pane_id":"pane", "terminal_id":terminal})],
                )
                .await;
            };
            let serve = async {
                snapshot(&listener, "initial").await;
                started.await.unwrap();
                if reconnect {
                    std::fs::remove_file(&socket).unwrap();
                    listener = UnixListener::bind(&socket).unwrap();
                }
                observed.send(()).unwrap();
                snapshot(&listener, terminal_after).await;
            };
            let check = prove_in_current_window(
                &socket,
                &pane,
                Instant::now() + Duration::from_secs(2),
                async {
                    proving.send(()).unwrap();
                    ready.await.unwrap();
                    Some(SessionId("verified-session".into()))
                },
            );
            let (result, ()) =
                timeout(Duration::from_secs(3), async { tokio::join!(check, serve) })
                    .await
                    .unwrap();
            assert_eq!(result.is_some(), verified);
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn rollout_fixture_child() {
        use std::io::Write as _;
        use std::process::{Command, Stdio};

        let Some(path) = std::env::var_os("AZAMI_TEST_HERDR_ROLLOUT") else {
            return;
        };
        let _rollout = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .unwrap();
        if let Some(child_rollout) = std::env::var_os("AZAMI_TEST_HERDR_CHILD_ROLLOUT") {
            assert!(
                Command::new(std::env::current_exe().unwrap())
                    .args([
                        "--exact",
                        "observation::tests::rollout_fixture_child",
                        "--nocapture"
                    ])
                    .env("AZAMI_TEST_HERDR_ROLLOUT", child_rollout)
                    .env_remove("AZAMI_TEST_HERDR_CHILD_ROLLOUT")
                    .env(
                        "HOME",
                        std::env::var_os("AZAMI_TEST_HERDR_CHILD_HOME").unwrap()
                    )
                    .stdin(Stdio::inherit())
                    .stdout(Stdio::inherit())
                    .status()
                    .unwrap()
                    .success()
            );
        } else {
            println!("foreground={}", std::process::id());
            std::io::stdout().flush().unwrap();
            std::io::stdin().read_line(&mut String::new()).unwrap();
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test]
    async fn dedicated_lookup_deadline_withholds_a_previously_reported_session() {
        let fixture = tempfile::tempdir_in("/tmp").unwrap();
        let window = hex::encode(Sha256::digest(
            fixture.path().as_os_str().as_encoded_bytes(),
        ));
        let directory = codex_launch_directory(&window).unwrap();
        std::fs::create_dir(&directory).unwrap();
        let mut pane = PaneObservation {
            kind: azami_plugin::worker::TargetKind::Adapter,
            target: TargetId("pane".into()),
            window_id: Some(window),
            workspace_id: None,
            label: None,
            session: Some(SessionObservation {
                window_rebind_verified: false,
                id: session_binding("herdr:codex", "codex", "previous"),
                agent_label: Some("codex".into()),
                activity: None,
            }),
        };
        let qualified = qualify_dedicated_codex(
            &fixture.path().join("herdr.sock"),
            &mut pane,
            Some(|_| Box::pin(std::future::pending())),
            Instant::now(),
        )
        .await;
        std::fs::remove_dir(directory).unwrap();
        assert!(qualified);
        assert!(pane.session.is_none());
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test]
    async fn observed_seat_and_native_delivery_select_the_same_foreground_conversation() {
        use std::process::Stdio;

        let directory = tempfile::tempdir_in("/tmp").unwrap();
        let sessions = directory.path().join("sessions");
        std::fs::create_dir(&sessions).unwrap();
        let foreground = "00000000-0000-0000-0000-000000000001";
        let child = "00000000-0000-0000-0000-000000000002";
        let rollout = sessions.join(format!("rollout-fixture-{foreground}.jsonl"));
        let mut terminal = tokio::process::Command::new("/usr/bin/script");
        // The PTY wrapper execs the test binary: SIP can hide a system shell's environment.
        let launch = r#"exec "$AZAMI_TEST_HERDR_TEST_EXECUTABLE" --exact observation::tests::rollout_fixture_child --nocapture"#;
        #[cfg(target_os = "macos")]
        terminal.args(["-q", "/dev/null", "/bin/sh", "-c", launch]);
        #[cfg(target_os = "linux")]
        terminal.args(["-q", "-c", launch, "/dev/null"]);
        let mut terminal = terminal
            .env("SHELL", "/bin/sh")
            .env("CODEX_HOME", directory.path())
            .env("AZAMI_TEST_HERDR_ROLLOUT", rollout)
            .env(
                "AZAMI_TEST_HERDR_TEST_EXECUTABLE",
                std::env::current_exe().unwrap(),
            )
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let mut output = BufReader::new(terminal.stdout.take().unwrap()).lines();
        let pid = timeout(Duration::from_secs(3), async {
            while let Some(line) = output.next_line().await.unwrap() {
                if let Some(pid) = line.trim().strip_prefix("foreground=") {
                    return pid.parse::<u32>().unwrap();
                }
            }
            panic!("the foreground process did not start");
        })
        .await
        .unwrap();

        let socket = directory.path().join("herdr.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        let target = TargetId("pane".into());
        let reported = std::sync::atomic::AtomicBool::new(true);
        use std::sync::atomic::Ordering;
        let serve = async {
            loop {
                let mut wire = accept(&listener).await;
                let request = wire.frame().await.unwrap();
                match request["method"].as_str() {
                    Some("session.snapshot") => reply_snapshot(
                        &mut wire,
                        &request,
                        vec![json!({
                            "pane_id":"pane", "terminal_id":"terminal",
                            "agent_session":reported.load(Ordering::Relaxed).then(|| json!({"agent":"codex", "source":"herdr:codex", "kind":"id", "value":child}))
                        })],
                    ).await,
                    Some("pane.process_info") => send(&mut wire, json!({
                        "id": request["id"],
                        "result": {"type":"pane_process_info", "process_info":{
                            "pane_id":"pane", "foreground_processes":[{"name":"codex", "pid":pid}]
                        }}
                    })).await,
                    _ => panic!("unexpected request: {request}"),
                }
            }
        };
        let check = async {
            for has_report in [true, false] {
                reported.store(has_report, Ordering::Relaxed);
                let mut panes = snapshot(&socket).await.unwrap();
                verify_window_rebinds(
                    &socket,
                    &mut panes,
                    &BTreeMap::new(),
                    Instant::now() + Duration::from_secs(2),
                    None,
                )
                .await;
                let observed = panes.remove(&target.0).unwrap().session.unwrap();
                assert_eq!(
                    observed.id,
                    session_binding("herdr:codex", "codex", foreground)
                );
                assert_eq!(observed.window_rebind_verified, !has_report);
                let native = native_sessions_at(&socket, &target).await.unwrap();
                assert_eq!(native.len(), 1);
                assert_eq!(native[0].id, foreground);
                assert_eq!(native[0].binding, observed.id);
            }
        };
        tokio::select! {
            check = timeout(Duration::from_secs(3), check) => check.unwrap(),
            () = serve => unreachable!(),
        }
        let mut input = terminal.stdin.take().unwrap();
        input.write_all(b"done\n").await.unwrap();
        assert!(
            timeout(Duration::from_secs(3), terminal.wait())
                .await
                .unwrap()
                .unwrap()
                .success()
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn an_incomplete_fd_scan_cannot_prove_the_rollout() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        std::fs::create_dir(root.join("fd")).unwrap();
        std::fs::create_dir(root.join("fdinfo")).unwrap();
        std::os::unix::fs::symlink("/sessions/rollout.jsonl", root.join("fd/3")).unwrap();
        std::fs::write(root.join("fdinfo/3"), "flags:\t02001\n").unwrap();
        assert_eq!(codex_append_paths_in(root).unwrap().len(), 1);

        // One remaining candidate cannot stand in for a descriptor whose
        // flags or path disappeared during the scan.
        std::fs::File::create(root.join("fd/4")).unwrap();
        assert!(codex_append_paths_in(root).is_none());
        std::fs::write(root.join("fdinfo/4"), "flags:\t02001\n").unwrap();
        assert!(codex_append_paths_in(root).is_none());
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test]
    async fn a_child_rollout_cannot_identify_the_foreground_codex() {
        use std::process::Stdio;

        let directory = tempfile::tempdir().unwrap();
        let parent = directory.path().join("parent");
        let child = directory.path().join("child");
        let outer_id = "00000000-0000-0000-0000-000000000001";
        let inner_id = "00000000-0000-0000-0000-000000000002";
        let rollout = |profile: &Path, id| {
            let sessions = profile.join(".codex/sessions");
            std::fs::create_dir_all(&sessions).unwrap();
            sessions.join(format!("rollout-2026-12-21T00-00-00-{id}.jsonl"))
        };
        let outer_rollout = rollout(&parent, outer_id);
        let inner_rollout = rollout(&child, inner_id);
        let mut outer = tokio::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "observation::tests::rollout_fixture_child",
                "--nocapture",
            ])
            .env_remove("CODEX_HOME")
            .env("HOME", &parent)
            .env("AZAMI_TEST_HERDR_ROLLOUT", outer_rollout)
            .env("AZAMI_TEST_HERDR_CHILD_HOME", child)
            .env("AZAMI_TEST_HERDR_CHILD_ROLLOUT", inner_rollout)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut output = BufReader::new(outer.stdout.take().unwrap()).lines();
        let pid = tokio::time::timeout_at(deadline, async {
            while let Some(line) = output.next_line().await.unwrap() {
                if let Some(pid) = line.trim().strip_prefix("foreground=") {
                    return pid.parse::<u32>().unwrap();
                }
            }
            panic!("the inner fixture exited before reporting its PID");
        })
        .await
        .expect("the inner fixture did not report its PID before the deadline");
        let outer_session = codex_rollout_session(outer.id().unwrap());
        let inner_session = codex_rollout_session(pid);
        drop(outer.stdin.take());
        assert!(
            tokio::time::timeout_at(deadline, outer.wait())
                .await
                .expect("the rollout fixture did not exit before the deadline")
                .unwrap()
                .success()
        );
        assert_eq!(outer_session.as_deref(), Some(outer_id));
        assert_eq!(inner_session.as_deref(), Some(inner_id));
    }

    #[tokio::test]
    async fn keeps_one_lifecycle_subscription_across_pane_additions_and_removals() {
        timeout(Duration::from_secs(5), async {
            let directory = tempfile::tempdir_in("/tmp").unwrap();
            let path = Arc::new(directory.path().join("herdr.sock"));
            let listener = UnixListener::bind(path.as_ref()).unwrap();
            let pane = |id, status| {
                json!({
                    "pane_id": id,
                    "terminal_id": id,
                    "agent_status": status,
                    "agent_session": {
                        "kind": "id", "source": "herdr:codex", "agent": "codex", "value": id
                    }
                })
            };
            let fixture = async {
                let bootstrap = accept_subscription(&listener).await;
                serve_panes(&listener, vec![pane("first", "idle")]).await;
                bootstrap
            };
            let (observed, mut host) = tokio::join!(observe(path), fixture);
            let mut observed = observed.unwrap();

            send(&mut host, json!({"event": "pane_created", "data": {}})).await;
            let (change, ()) = tokio::join!(
                observed.updates.next(),
                serve_panes(
                    &listener,
                    vec![pane("first", "idle"), pane("second", "idle")]
                )
            );
            let ObservationChange::PaneUpdated(added) = change.unwrap() else {
                panic!("expected an added pane");
            };
            assert_eq!(added.target.0, "second");
            let window_id = added.window_id.expect("the original pane has a window ID");

            send(&mut host, json!({"event": "pane_closed", "data": {}})).await;
            let (change, ()) = tokio::join!(
                observed.updates.next(),
                serve_panes(&listener, vec![pane("second", "idle")])
            );
            assert_eq!(
                change.unwrap(),
                ObservationChange::PaneRemoved(TargetId("first".into()))
            );

            let mut moved = pane("moved", "idle");
            moved["terminal_id"] = json!("second");
            send(&mut host, json!({"event": "pane_created", "data": {}})).await;
            let (change, ()) =
                tokio::join!(observed.updates.next(), serve_panes(&listener, vec![moved]));
            let ObservationChange::PaneUpdated(added) = change.unwrap() else {
                panic!("the new pane must arrive before the old one is removed");
            };
            assert_eq!(added.target.0, "moved");
            assert_eq!(added.window_id.as_deref(), Some(window_id.as_str()));
            assert!(!observed.updates.window_layout_changed());
            assert!(observed.updates.refresh_has_pending_changes());
            assert_eq!(
                observed.updates.next().await.unwrap(),
                ObservationChange::PaneRemoved(TargetId("second".into()))
            );
            assert!(observed.updates.window_layout_changed());
            assert!(!observed.updates.refresh_has_pending_changes());
        })
        .await
        .expect("provider must apply lifecycle changes without resubscribing");
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test(start_paused = true)]
    async fn stale_seating_notices_coalesce_into_one_immediate_observation() {
        use azami_plugin::{SubmissionOutcome, WorkerHost};

        async fn reply_empty_foreground(wire: &mut Wire, request: Value) {
            send(
                wire,
                json!({"id": request["id"], "result": {
                    "type": "pane_process_info", "process_info": {"pane_id": "pane",
                    "foreground_processes": []}
                }}),
            )
            .await;
        }

        async fn serve_proof_requests(listener: &UnixListener, pane: &Value) {
            loop {
                let mut wire = accept(listener).await;
                let request = wire.frame().await.unwrap();
                match request["method"].as_str() {
                    Some("session.snapshot") => {
                        reply_snapshot(&mut wire, &request, vec![pane.clone()]).await;
                    }
                    Some("pane.process_info") => reply_empty_foreground(&mut wire, request).await,
                    method => panic!("unexpected observation request {method:?}"),
                }
            }
        }

        let directory = tempfile::tempdir_in("/tmp").unwrap();
        let path = directory.path().join("herdr.sock");
        let listener = UnixListener::bind(&path).unwrap();
        let host = crate::worker::HerdrWorkerProvider::new(path.clone())
            .host(None)
            .unwrap();
        let initial = json!({"pane_id":"pane", "terminal_id":"terminal"});
        let mut subscription = None;
        let mut observation = tokio::select! {
            result = host.observe() => result.unwrap(),
            () = async {
                subscription = Some(accept_subscription(&listener).await);
                serve_proof_requests(&listener, &initial).await;
            } => unreachable!(),
        };
        let _subscription = subscription.unwrap();
        let pane = &observation.initial.panes[0];
        let after = json!({
            "pane_id":"pane", "terminal_id":"terminal",
            "agent_session":{"agent":"codex", "source":"herdr:codex", "kind":"id", "value":"session"}
        });

        timeout(Duration::from_secs(1), async {
            let provider = async {
                for _ in 0..3 {
                    let mut wire = accept(&listener).await;
                    let request = wire.frame().await.unwrap();
                    assert_eq!(request["method"], "pane.process_info");
                    send(
                        &mut wire,
                        json!({"id": request["id"], "result": {
                            "type": "pane_process_info", "process_info": {"pane_id": "pane",
                            "foreground_processes": [{"name":"codex","pid":123}]}
                        }}),
                    )
                    .await;
                    let (mut wire, request) = accept_snapshot(&listener).await;
                    reply_snapshot(&mut wire, &request, vec![after.clone()]).await;
                }
                serve_snapshot(&listener, after.clone()).await;
                serve_proof_requests(&listener, &after).await;
            };
            let worker = async {
                for _ in 0..3 {
                    assert_eq!(
                        host.submit_seating_notice(
                            &pane.target,
                            pane.window_id.as_deref().unwrap(),
                            "You joined the Team.",
                            std::time::Instant::now() + Duration::from_secs(1),
                        )
                        .await,
                        SubmissionOutcome::Unavailable
                    );
                }
                let ObservationChange::PaneUpdated(observed) =
                    observation.updates.next().await.unwrap()
                else {
                    panic!("expected the original pane with its current session");
                };
                assert_eq!(observed.target, pane.target);
                assert_eq!(observed.window_id, pane.window_id);
                assert!(observed.session.is_some());
            };
            tokio::select! {
                () = worker => {},
                () = provider => unreachable!(),
            }
        })
        .await
        .expect("seating must wake the existing observation stream before its quiet refresh");

        tokio::select! {
            _ = observation.updates.next() => panic!("duplicate observation update"),
            _ = listener.accept() => panic!("duplicate observation snapshot"),
            () = tokio::time::sleep(Duration::from_secs(1)) => {}
        }
    }

    #[tokio::test(start_paused = true)]
    async fn quiet_reconciliation_reports_only_differences() {
        let directory = tempfile::tempdir_in("/tmp").unwrap();
        let path = Arc::new(directory.path().join("herdr.sock"));
        let listener = UnixListener::bind(path.as_ref()).unwrap();
        let pane = |activity| {
            json!({
                "pane_id": "w1:p1",
                "agent_status": activity,
                "agent_session": {
                    "kind": "id", "source": "herdr:codex", "agent": "codex", "value": "session"
                }
            })
        };
        let (observed, _host) = tokio::join!(observe(path), async {
            let host = accept_subscription(&listener).await;
            serve_snapshot(&listener, pane("idle")).await;
            host
        });
        let mut observed = observed.unwrap();
        let mut change = observed.updates.next();

        // A second request proves the first response was consumed without
        // emitting a change. No lifecycle event is sent on the subscription.
        let (mut wire, request) = tokio::select! {
            result = &mut change => panic!("unchanged snapshot emitted {result:?}"),
            next = async {
                serve_snapshot(&listener, pane("idle")).await;
                accept_snapshot(&listener).await
            } => next,
        };

        let (result, ()) = tokio::join!(
            change,
            reply_snapshot(&mut wire, &request, vec![pane("working")]),
        );
        let ObservationChange::PaneUpdated(updated) = result.unwrap() else {
            panic!("expected the quiet change");
        };
        assert_eq!(
            updated.session.unwrap().activity.as_deref(),
            Some("working")
        );
    }

    #[tokio::test]
    async fn refreshes_in_order_and_requires_a_new_snapshot_after_continuity_loss() {
        timeout(Duration::from_secs(5), async {
            let directory = tempfile::tempdir_in("/tmp").unwrap();
            let path = Arc::new(directory.path().join("herdr.sock"));
            let listener = UnixListener::bind(path.as_ref()).unwrap();
            let (mut observed, mut host) =
                observe_fixture(Arc::clone(&path), &listener, "initial").await;
            assert_eq!(observed.initial.panes[0].label.as_deref(), Some("initial"));

            for label in ["updated", "updated again"] {
                send(&mut host, json!({"event": "pane_updated", "data": {}})).await;
                let (change, ()) = tokio::join!(
                    observed.updates.next(),
                    serve_snapshot(&listener, json!({"pane_id": "w1:p1", "label": label}))
                );
                let Ok(ObservationChange::PaneUpdated(pane)) = change else {
                    panic!("expected a pane update");
                };
                assert_eq!(pane.label.as_deref(), Some(label));
            }

            send(
                &mut host,
                json!({"id": SUBSCRIPTION_ID, "error": {"code": "events_lost"}}),
            )
            .await;
            assert_eq!(observed.updates.next().await, Err(ContinuityLost::Gap));
            assert_eq!(observed.updates.next().await, Err(ContinuityLost::Gap));
            drop(host);

            let (mut observed, host) = observe_fixture(path, &listener, "fresh").await;
            assert_eq!(observed.initial.panes[0].label.as_deref(), Some("fresh"));
            drop(host);
            assert_eq!(
                observed.updates.next().await,
                Err(ContinuityLost::Disconnected)
            );
        })
        .await
        .expect("fake host should complete without waiting for another request");
    }

    #[tokio::test]
    async fn reconnects_to_a_recreated_socket_and_discards_the_invalidated_snapshot() {
        timeout(Duration::from_secs(5), async {
            let directory = tempfile::tempdir_in("/tmp").unwrap();
            let path = Arc::new(directory.path().join("herdr.sock"));
            let listener = UnixListener::bind(path.as_ref()).unwrap();
            let (mut observed, host) = observe_fixture(Arc::clone(&path), &listener, "old").await;

            drop(host);
            drop(listener);
            std::fs::remove_file(path.as_ref()).unwrap();
            assert_eq!(
                observed.updates.next().await,
                Err(ContinuityLost::Disconnected)
            );
            assert!(observe(Arc::clone(&path)).await.is_err());

            let replacement = UnixListener::bind(path.as_ref()).unwrap();
            let fixture = async {
                let mut host = accept_subscription(&replacement).await;
                let (mut first, request) = accept_snapshot(&replacement).await;
                // Change the pane set after subscribing and before the in-flight
                // snapshot can be published.
                send(&mut host, json!({"event": "pane_closed", "data": {}})).await;
                send(&mut host, json!({"event": "pane_created", "data": {}})).await;
                reply_snapshot(
                    &mut first,
                    &request,
                    vec![json!({"pane_id": "w1:p1", "label": "stale"})],
                )
                .await;
                serve_snapshot(&replacement, json!({"pane_id": "w2:p2", "label": "fresh"})).await;
                host
            };
            let (observed, _host) = tokio::join!(observe(path), fixture);
            let observed = observed.unwrap();
            assert_eq!(observed.initial.panes.len(), 1);
            let pane = &observed.initial.panes[0];
            assert_eq!(pane.target.0, "w2:p2");
            assert_eq!(pane.label.as_deref(), Some("fresh"));
        })
        .await
        .expect("replacement socket must restore observations after an invalidation");
    }

    #[tokio::test]
    async fn continuous_invalidation_reports_a_gap_instead_of_retrying_forever() {
        timeout(Duration::from_secs(5), async {
            let directory = tempfile::tempdir_in("/tmp").unwrap();
            let path = Arc::new(directory.path().join("herdr.sock"));
            let listener = UnixListener::bind(path.as_ref()).unwrap();
            let (mut observed, mut host) = observe_fixture(path, &listener, "initial").await;
            let event = json!({"event": "pane_updated", "data": {}});
            send(&mut host, event.clone()).await;

            let attempts = std::cell::Cell::new(0);
            let result = tokio::select! {
                result = observed.updates.next() => result,
                () = async {
                    for _ in 0..SNAPSHOT_ATTEMPTS {
                        let (mut wire, request) = accept_snapshot(&listener).await;
                        attempts.set(attempts.get() + 1);
                        send(&mut host, event.clone()).await;
                        reply_snapshot(
                            &mut wire,
                            &request,
                            vec![json!({"pane_id": "w1:p1", "label": "changed"})],
                        ).await;
                    }
                    let _ = accept_snapshot(&listener).await;
                } => panic!("a busy stream exceeded the snapshot attempt cap"),
            };
            assert_eq!(result, Err(ContinuityLost::Gap));
            assert_eq!(attempts.get(), SNAPSHOT_ATTEMPTS);
            assert_eq!(observed.updates.next().await, Err(ContinuityLost::Gap));
        })
        .await
        .expect("the observation refresh must have a bounded recovery path");
    }

    #[tokio::test]
    async fn reports_the_codex_session_when_herdr_publishes_its_id() {
        timeout(Duration::from_secs(5), async {
            let directory = tempfile::tempdir_in("/tmp").unwrap();
            let path = Arc::new(directory.path().join("herdr.sock"));
            let listener = UnixListener::bind(path.as_ref()).unwrap();
            let (mut observed, mut host) = observe_fixture(path, &listener, "Codex").await;
            let initial = &observed.initial.panes[0];
            assert!(initial.session.is_none());

            send(&mut host, json!({"event": "pane_updated", "data": {}})).await;
            let (change, ()) = tokio::join!(
                observed.updates.next(),
                serve_snapshot(
                    &listener,
                    json!({
                        "pane_id": "w1:p1",
                        "label": "Codex",
                        "agent_status": "idle",
                        "agent_session": {
                            "kind": "id",
                            "source": "herdr:codex",
                            "agent": "codex",
                            "value": "native-session"
                        }
                    })
                )
            );
            let ObservationChange::PaneUpdated(updated) = change.unwrap() else {
                panic!("expected the existing pane to be updated");
            };
            assert_eq!(updated.target, initial.target);
            let session = updated.session.unwrap();
            assert_eq!(
                session.id,
                SessionId(json!(["herdr:codex", "codex", "native-session"]).to_string())
            );
            assert_eq!(session.agent_label.as_deref(), Some("codex"));
        })
        .await
        .expect("the provider should refresh after Herdr announces the pane change");
    }

    #[tokio::test]
    #[ignore = "manual latency reference with a fixed socket fixture"]
    async fn measure_provider_snapshot() {
        timeout(Duration::from_secs(30), async {
            let directory = tempfile::tempdir_in("/tmp").unwrap();
            let path = Arc::new(directory.path().join("herdr.sock"));
            let listener = UnixListener::bind(path.as_ref()).unwrap();
            let mut samples = Vec::with_capacity(200);
            for iteration in 0..220 {
                let started = std::time::Instant::now();
                let (observed, host) =
                    tokio::join!(observe(Arc::clone(&path)), subscribe(&listener, "fixture"));
                let elapsed = started.elapsed();
                let observed = observed.unwrap();
                assert_eq!(observed.initial.panes[0].label.as_deref(), Some("fixture"));
                drop(host);
                if iteration >= 20 {
                    samples.push(elapsed.as_nanos());
                }
            }
            crate::report_latency("provider snapshot", samples);
        })
        .await
        .expect("snapshot fixture must finish before the measurement deadline");
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    fn claude_panes(total: u32) -> Panes {
        (0..total)
            .map(|index| {
                let name = format!("pane-{index}");
                (
                    name.clone(),
                    PaneObservation {
                        kind: azami_plugin::worker::TargetKind::Adapter,
                        target: TargetId(name),
                        window_id: None,
                        workspace_id: None,
                        label: None,
                        session: Some(SessionObservation {
                            window_rebind_verified: false,
                            id: SessionId("A".into()),
                            agent_label: Some("claude-code".into()),
                            activity: None,
                        }),
                    },
                )
            })
            .collect()
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[tokio::test(start_paused = true)]
    async fn snapshot_keeps_finished_checks_and_resumes_at_the_first_unchecked_pane() {
        let raw = claude_panes(9);
        let mut previous = Panes::new();
        let mut state = ClaudeReconciliation::default();
        let proof = ClaudeEvidence {
            owner: ProcessConversation {
                pid: 1,
                generation: std::num::NonZeroU64::MIN,
                session_id: "A".into(),
            },
            continuity_only: false,
        };

        for expected in [
            Some("pane-1"),
            Some("pane-3"),
            Some("pane-5"),
            None,
            Some("pane-8"),
        ] {
            let mut refreshed = raw.clone();
            let deadline = Instant::now() + OBSERVATION_SNAPSHOT_BUDGET;
            // Charge snapshot collection to the same clock as the pane checks.
            tokio::time::sleep(Duration::from_millis(1725)).await;
            state
                .reconcile(
                    Path::new("unused"),
                    &mut refreshed,
                    &previous,
                    deadline,
                    |_, pane, _| {
                        let fast = matches!(
                            pane.target.0.as_str(),
                            "pane-1" | "pane-3" | "pane-5" | "pane-8"
                        );
                        let proof = proof.clone();
                        Box::pin(async move {
                            if !fast {
                                tokio::time::sleep(Duration::from_secs(1)).await;
                            }
                            Some(proof)
                        })
                    },
                )
                .await;
            assert_eq!(Instant::now(), deadline);
            assert!(refreshed["pane-0"].session.is_none());
            let observed: Vec<_> = refreshed
                .iter()
                .filter(|(_, pane)| pane.session.is_some())
                .map(|(id, _)| id.as_str())
                .collect();
            assert_eq!(observed, expected.into_iter().collect::<Vec<_>>());
            previous = refreshed;
        }
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[tokio::test(start_paused = true)]
    async fn the_last_pane_interrupted_by_the_refresh_deadline_starts_next() {
        let raw = claude_panes(2);
        let mut previous = Panes::new();
        let mut state = ClaudeReconciliation::default();
        for expected in ["pane-0", "pane-1"] {
            let mut refreshed = raw.clone();
            state
                .reconcile(
                    Path::new("unused"),
                    &mut refreshed,
                    &previous,
                    Instant::now() + Duration::from_millis(250),
                    |_, pane, _| {
                        let delay = if pane.target.0 == "pane-0" { 100 } else { 200 };
                        Box::pin(async move {
                            tokio::time::sleep(Duration::from_millis(delay)).await;
                            Some(ClaudeEvidence {
                                owner: ProcessConversation {
                                    pid: 1,
                                    generation: std::num::NonZeroU64::MIN,
                                    session_id: "A".into(),
                                },
                                continuity_only: false,
                            })
                        })
                    },
                )
                .await;
            assert!(refreshed[expected].session.is_some());
            previous = refreshed;
        }
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[tokio::test(start_paused = true)]
    async fn a_pane_interrupted_twice_yields_to_the_next_pane() {
        let raw = claude_panes(2);
        let mut previous = Panes::new();
        let mut state = ClaudeReconciliation::default();
        for fast_is_seen in [false, false, true] {
            let mut refreshed = raw.clone();
            state
                .reconcile(
                    Path::new("unused"),
                    &mut refreshed,
                    &previous,
                    Instant::now() + Duration::from_millis(100),
                    |_, pane, _| {
                        let delay = if pane.target.0 == "pane-0" { 150 } else { 10 };
                        Box::pin(async move {
                            tokio::time::sleep(Duration::from_millis(delay)).await;
                            Some(ClaudeEvidence {
                                owner: ProcessConversation {
                                    pid: 1,
                                    generation: std::num::NonZeroU64::MIN,
                                    session_id: "A".into(),
                                },
                                continuity_only: false,
                            })
                        })
                    },
                )
                .await;
            assert!(refreshed["pane-0"].session.is_none());
            assert_eq!(refreshed["pane-1"].session.is_some(), fast_is_seen);
            previous = refreshed;
        }
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[tokio::test(start_paused = true)]
    async fn changed_ninth_pane_is_checked_first_and_its_old_identity_is_withdrawn() {
        let raw = claude_panes(9);
        let mut previous = raw.clone();
        let mut state = ClaudeReconciliation::default();
        let proof = ClaudeEvidence {
            owner: ProcessConversation {
                pid: 1,
                generation: std::num::NonZeroU64::MIN,
                session_id: "A".into(),
            },
            continuity_only: false,
        };
        state
            .reconcile(
                Path::new("unused"),
                &mut previous,
                &Panes::new(),
                Instant::now() + OBSERVATION_SNAPSHOT_BUDGET,
                |_, _, _| Box::pin(std::future::ready(Some(proof.clone()))),
            )
            .await;
        assert_eq!(state.evidence.len(), 9);

        for replacement in [Some(SessionId("B".into())), None] {
            let mut refreshed = raw.clone();
            refreshed.get_mut("pane-8").unwrap().session =
                replacement.map(|id| SessionObservation {
                    window_rebind_verified: false,
                    id,
                    agent_label: Some("claude-code".into()),
                    activity: None,
                });
            let mut checked = Vec::new();
            state
                .reconcile(
                    Path::new("unused"),
                    &mut refreshed,
                    &previous,
                    Instant::now() + OBSERVATION_SNAPSHOT_BUDGET,
                    |_, pane, _| {
                        checked.push(pane.target.clone());
                        let changed = pane.target.0 == "pane-8";
                        let proof = proof.clone();
                        Box::pin(async move {
                            if changed {
                                tokio::time::sleep(OBSERVATION_SNAPSHOT_BUDGET).await;
                            }
                            Some(proof)
                        })
                    },
                )
                .await;
            assert_eq!(checked[0].0, "pane-8");
            assert!(refreshed["pane-8"].session.is_none());
            assert!(differences(&previous, &refreshed).iter().any(
                |change| matches!(change, ObservationChange::PaneUpdated(pane)
                    if pane.target.0 == "pane-8" && pane.session.is_none())
            ));
        }
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[tokio::test]
    async fn cold_snapshot_reports_a_corroborated_seat_without_a_listening_socket() {
        let mut panes = claude_panes(1);
        let mut state = ClaudeReconciliation::default();
        state
            .reconcile(
                Path::new("unused"),
                &mut panes,
                &Panes::new(),
                Instant::now() + OBSERVATION_SNAPSHOT_BUDGET,
                |_, pane, prior| {
                    assert!(prior.is_none());
                    assert_eq!(pane.session.as_ref().unwrap().id.0, "A");
                    Box::pin(std::future::ready(Some(ClaudeEvidence {
                        owner: ProcessConversation {
                            pid: 1,
                            generation: std::num::NonZeroU64::MIN,
                            session_id: "A".into(),
                        },
                        continuity_only: true,
                    })))
                },
            )
            .await;
        assert_eq!(panes["pane-0"].session.as_ref().unwrap().id.0, "A");
        assert_eq!(state.continuity_only(), BTreeSet::from(["pane-0".into()]));
    }
    #[tokio::test]
    async fn receipt_checks_only_snapshot_identity_when_another_pane_cannot_answer() {
        let fixture = tempfile::tempdir_in("/tmp").unwrap();
        let socket = fixture.path().join("herdr.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        let (matched, ()) = tokio::join!(
            receipt_snapshot_match(&socket, "received-session", None),
            async {
                let (mut wire, request) = accept_snapshot(&listener).await;
                reply_snapshot(&mut wire, &request, vec![
                    json!({"pane_id": "blocked-peer",
                        "agent_session": {"agent": "claude", "source": "herdr:claude", "kind": "id", "value": "blocked"}}),
                    json!({"pane_id": "recipient",
                        "agent_session": {"agent": "claude", "source": "herdr:claude", "kind": "id", "value": "received-session"}}),
                ]).await;
                // Further lookups must not reach this fixture, even if a
                // child process inherited the listener descriptor.
                std::fs::remove_file(&socket).unwrap();
            }
        );
        assert_eq!(matched, Ok(ReceiptSessionMatch::Match));
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test]
    async fn session_start_gives_up_when_the_target_never_reports_the_session() {
        let directory = tempfile::tempdir_in("/tmp").unwrap();
        let socket = directory.path().join("herdr.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        let target = TargetId("target".into());
        let serve_old_session = async {
            loop {
                let mut wire = accept(&listener).await;
                let request = wire.frame().await.unwrap();
                assert_eq!(request["method"], "pane.get");
                assert_eq!(request["params"], json!({"pane_id": "target"}));
                send(&mut wire, json!({"id": request["id"], "result": {
                    "type": "pane_info",
                    "pane": {"pane_id": "target", "agent_session": {
                        "agent": "claude", "source": "herdr:claude", "kind": "id", "value": "old"
                    }}
                }})).await;
            }
        };
        tokio::time::timeout(Duration::from_secs(3), async {
            tokio::select! {
                result = wait_for_session(&socket, &target, "claude-code", "expected") => assert!(!result),
                () = serve_old_session => unreachable!(),
            }
        }).await.expect("the hint must end even while the provider reports the old session");
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test]
    async fn session_start_reads_only_its_pane_until_the_expected_session_appears() {
        let directory = tempfile::tempdir_in("/tmp").unwrap();
        let path = directory.path().join("herdr.sock");
        let listener = UnixListener::bind(&path).unwrap();
        let provider =
            async {
                for id in ["previous", "expected"] {
                    let mut wire = accept(&listener).await;
                    let request = wire.frame().await.unwrap();
                    assert_eq!(request["method"], "pane.get");
                    assert_eq!(request["params"], json!({"pane_id": "target"}));
                    send(&mut wire, json!({"id": request["id"], "result": {
                    "type": "pane_info",
                    "pane": {"pane_id": "target", "agent_session": {
                        "agent": "claude", "source": "herdr:claude", "kind": "id", "value": id
                    }}
                }})).await;
                }
            };
        let target = TargetId("target".into());
        let (observed, ()) = tokio::time::timeout(Duration::from_secs(3), async {
            tokio::join!(
                wait_for_session(&path, &target, "claude-code", "expected"),
                provider
            )
        })
        .await
        .expect("targeted probe and listener did not finish");

        assert!(observed);
    }
}
