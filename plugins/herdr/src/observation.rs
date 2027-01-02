use std::{
    collections::{BTreeMap, BTreeSet, HashMap, VecDeque},
    os::unix::{
        ffi::OsStrExt,
        fs::{FileTypeExt, MetadataExt},
    },
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::{collections::btree_map::Entry, num::NonZeroU64};

use crate::connection::{FirstRequestError, connect_and_write};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use crate::worker::{
    ClaudeSessionProbe, CodexThreadProbe, ForegroundSessionProbe, codex_launch_directory,
    dedicated_codex_may_be_present, dedicated_codex_socket,
};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use azami_plugin::claude_process::ProcessConversation;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use azami_plugin::unix_process::{
    ManagedForeground, process_info, process_stamp, worker_effective_uid,
};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use azami_plugin::worker::{
    EndedWindow, NativeRouteRejection, PaneQualifier, TerminalForeground, TerminalInventory,
    TerminalPane, TerminalPeer, TerminalProcess, WindowFollow, follow_window,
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
                let session = parse_claude_binding(session)?;
                Some((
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
        (
            None,
            None,
            None,
            Some(|_, _, _| None),
            Some(|read| {
                Box::pin(async move {
                    read().await?;
                    Err(NativeRouteRejection::ForegroundIdentityMismatch)
                })
            }),
        ),
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        None,
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        WindowHistory::default(),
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
    Option<ForegroundSessionProbe>,
    Option<ClaudeSessionProbe>,
);

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) async fn observe_qualified(
    socket: Arc<PathBuf>,
    refresh: Arc<tokio::sync::Notify>,
    sources: ObservationSources,
    history: WindowHistory,
    observation: ObservationSender,
) -> Result<ObservationSubscription, HostUnavailable> {
    let updates = subscribe(
        socket.clone(),
        refresh,
        sources,
        Some(observation.clone()),
        history,
    )
    .await;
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
    (mut qualifier, mut owned, codex_thread, foreground_session, claude_session): ObservationSources,
    #[cfg(any(target_os = "linux", target_os = "macos"))] observation: Option<ObservationSender>,
    #[cfg(any(target_os = "linux", target_os = "macos"))] history: WindowHistory,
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
    let mut claude = {
        let mut claude = ClaudeReconciliation::default();
        if let Some(qualifier) = &mut qualifier {
            claude.provider_sessions = reported_claude_sessions(&current);
            let evidence = qualifier
                .reconcile(&mut current, &Panes::new(), deadline.into_std())
                .await;
            claude.evidence = ClaudeEvidence::qualified(&current, evidence);
        } else {
            claude
                .refresh(
                    &socket,
                    &mut current,
                    &Panes::new(),
                    deadline,
                    claude_session,
                )
                .await;
        }
        claude
    };
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let mut dedicated_codex = DedicatedSessions {
        history,
        ..Default::default()
    };
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let continuity_only = verify_window_rebinds(
        WindowRead::live(&socket),
        &mut current,
        &mut claude,
        deadline,
        codex_thread,
        foreground_session,
        &mut dedicated_codex,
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
        foreground_session,
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        claude_session,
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
        reported_codex: dedicated_codex.processes.clone(),
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        claude,
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        dedicated_codex,
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        reported_continuity: BTreeSet::new(),
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        continuity_only,
        stream,
        current,
        pending: VecDeque::new(),
        window_layout_changed: false,
        retry_until: None,
        reconcile_at: Instant::now() + QUIET_RECONCILIATION_INTERVAL,
        ended: None,
    })
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[derive(Clone, Copy)]
struct WindowRead<'a> {
    socket: &'a Path,
    recheck: bool,
    processes: Option<&'a Arc<azami_plugin::claude_process::SweepProcessIds>>,
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[derive(Debug, thiserror::Error)]
enum WindowProofFailure {
    #[error("window changed during observation")]
    Changed,
    #[error("window proof unavailable")]
    Unavailable,
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
impl<'a> WindowRead<'a> {
    fn live(socket: &'a Path) -> Self {
        Self {
            socket,
            recheck: true,
            processes: None,
        }
    }

    async fn require_current(
        self,
        target: &TargetId,
        window: &str,
    ) -> Result<(), WindowProofFailure> {
        if !self.recheck {
            return Ok(());
        }
        match window_id_at(self.socket, target).await {
            Ok(Some(current)) if current == window => Ok(()),
            Ok(Some(_)) => Err(WindowProofFailure::Changed),
            Ok(None) | Err(_) => Err(WindowProofFailure::Unavailable),
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) async fn observe_selection(
    socket: &Path,
    sources: Vec<String>,
    mut qualifier: Box<dyn PaneQualifier>,
    codex_thread: Option<CodexThreadProbe>,
    foreground_session: Option<ForegroundSessionProbe>,
) -> Result<Vec<PaneObservation>, HostUnavailable> {
    let deadline = snapshot_deadline();
    let mut stream = subscribe_lifecycle(socket)
        .await
        .map_err(|_| HostUnavailable)?;
    let mut qualify = async || {
        let mut panes = snapshot(socket).await?;
        panes.retain(|id, _| sources.contains(id));
        let evidence = qualifier
            .reconcile(&mut panes, &Panes::new(), deadline.into_std())
            .await;
        let mut claude = ClaudeReconciliation {
            evidence: ClaudeEvidence::qualified(&panes, evidence),
            ..Default::default()
        };
        let continuity_only = verify_window_rebinds(
            WindowRead {
                socket,
                recheck: false,
                processes: None,
            },
            &mut panes,
            &mut claude,
            deadline,
            codex_thread,
            foreground_session,
            &mut DedicatedSessions::default(),
        )
        .await;
        panes.retain(|id, _| !continuity_only.contains(id));
        Ok::<_, ContinuityLost>(panes.into_values().collect())
    };
    // One subscription covers the snapshot and the provider checks.
    loop {
        tokio::select! {
            biased;
            () = tokio::time::sleep_until(deadline) => return Ok(Vec::new()),
            updated = async {
                let mut event = stream.selection_event(&sources).await?;
                while !event.0 { event = stream.selection_event(&sources).await?; }
                Ok::<_, ContinuityLost>(event.1)
            } => if !updated.map_err(|_| HostUnavailable)? { return Ok(Vec::new()); },
            panes = qualify() => return panes.map_err(|_| HostUnavailable),
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
async fn verify_window_rebinds(
    read: WindowRead<'_>,
    current: &mut Panes,
    claude: &mut ClaudeReconciliation,
    deadline: Instant,
    codex_thread: Option<CodexThreadProbe>,
    foreground_session: Option<ForegroundSessionProbe>,
    dedicated_codex: &mut DedicatedSessions,
) -> BTreeSet<String> {
    let processes = (read.recheck && current.len() > 1).then(Arc::default);
    let read = WindowRead {
        processes: processes.as_ref(),
        ..read
    };
    let mut continuity_only = claude.continuity_only();
    dedicated_codex.foregrounds.clear();
    let sessions = &mut dedicated_codex.sessions;
    sessions.retain(|id, _| current.contains_key(id));
    dedicated_codex.waits.retain(|id, (window, _, _)| {
        current.get(id).and_then(|pane| pane.window_id.as_ref()) == Some(window)
    });
    // Explicit selections are already fenced by a lifecycle subscription.
    let single_selection = !read.recheck && current.len() == 1;
    let rotate = read.recheck && codex_thread.is_some() && current.len() > 1;
    if read.recheck && !rotate {
        dedicated_codex.next_probe = None;
    }
    let mut panes: Vec<_> = current.iter_mut().collect();
    let resumed = rotate.then(|| dedicated_codex.next_probe.take()).flatten();
    if let Some(start) = &resumed {
        let index = panes.partition_point(|(id, _)| *id < start);
        if index < panes.len() {
            panes.rotate_left(index);
        }
    }
    for (id, pane) in panes {
        if pane.kind.is_shared_terminal() {
            continue;
        }
        let now = Instant::now();
        let limit = if single_selection {
            deadline
        } else {
            deadline.min(now + Duration::from_millis(150))
        };
        let mut clipped = limit < now + Duration::from_millis(150);
        if !qualify_observed_dedicated_codex(
            read,
            pane,
            codex_thread,
            limit,
            Some((dedicated_codex, &mut continuity_only, &mut clipped)),
        )
        .await
        {
            dedicated_codex.waits.remove(id);
            dedicated_codex.sessions.remove(id);
            if let Err(WindowProofFailure::Changed) = reconcile_window_session(
                read,
                pane,
                claude.evidence.get(id),
                limit,
                foreground_session,
            )
            .await
            {
                pane.session = None;
                pane.kind = azami_plugin::worker::TargetKind::Adapter;
                claude.evidence.remove(id);
                continuity_only.remove(id);
            }
        } else if rotate
            && clipped
            && resumed.as_ref() != Some(id)
            && dedicated_codex.next_probe.is_none()
        {
            // Give a shared-deadline cutoff one retry at the front of the sweep.
            dedicated_codex.next_probe = Some(id.clone());
        }
    }
    let mut seen = BTreeSet::new();
    let duplicates: BTreeSet<_> = current
        .iter()
        .filter_map(|(id, pane)| {
            pane.session
                .as_ref()
                .map(|session| session.id.0.clone())
                .or_else(|| {
                    let foreground = &dedicated_codex.foregrounds.get(id)?.foreground;
                    let resume = foreground.resume.as_deref()?;
                    Some(session_binding("herdr:codex", "codex", resume).0)
                })
                // An unfinished Claude probe can still veto a competing move.
                .or_else(|| Some(claude.provider_sessions.get(id)?.as_ref()?.0.clone()))
        })
        .filter(|id| !seen.insert(id.clone()))
        .collect();
    let foregrounds = std::mem::take(&mut dedicated_codex.foregrounds);
    dedicated_codex.processes = foregrounds
        .iter()
        .filter(|(id, probe)| {
            probe.verified
                && current[*id]
                    .session
                    .as_ref()
                    .is_some_and(|session| !duplicates.contains(&session.id.0))
        })
        .map(|(id, probe)| (id.clone(), probe.foreground.process))
        .collect();
    let codex = foregrounds
        .iter()
        .filter(|(_, probe)| probe.verified)
        .map(|(id, probe)| {
            let resume = probe
                .foreground
                .resume
                .as_deref()
                .map(|id| session_binding("herdr:codex", "codex", id));
            (id, probe.foreground.process, resume, false)
        });
    let claude_foregrounds = claude.evidence.iter().filter_map(|(id, evidence)| {
        let binding = claude_binding(&evidence.owner.session_id);
        (!evidence.continuity_only).then_some((id, evidence.process(), Some(binding), true))
    });
    if let Some(uid) = worker_effective_uid() {
        for (target, process, resume, requires_verified_window) in codex.chain(claude_foregrounds) {
            let pane = &current[target];
            let (Some(session), Some(window)) = (&pane.session, &pane.window_id) else {
                continue;
            };
            let matches = resume.as_ref() == Some(&session.id);
            let duplicate = duplicates.contains(&session.id.0);
            let can_follow =
                matches && (!requires_verified_window || session.window_rebind_verified);
            let old = dedicated_codex
                .history
                .lock()
                .expect("window history")
                .get(&session.id.0)
                .and_then(|history| history.source(process))
                .filter(|old| can_follow && !duplicate && old.window_id != *window)
                .cloned();
            let blocked = if let Some(old) = &old {
                !old_window_is_clear(
                    read,
                    current,
                    &claude.evidence,
                    &continuity_only,
                    old,
                    deadline,
                    (codex_thread, foreground_session),
                )
                .await
            } else {
                false
            };
            if duplicate || blocked {
                current
                    .get_mut(target)
                    .and_then(|pane| pane.session.as_mut())
                    .unwrap()
                    .window_rebind_verified &= !duplicate && !requires_verified_window;
                continue;
            }
            if requires_verified_window && !matches {
                continue;
            }
            let ended = follow_window(
                &mut dedicated_codex.history.lock().expect("window history"),
                session.id.0.clone(),
                process,
                || EndedWindow {
                    destination_alias: None,
                    pane_id: target.clone(),
                    session_id: session.id.0.clone(),
                    window_id: window.clone(),
                },
                can_follow,
                uid,
            );
            let session = current.get_mut(target).unwrap().session.as_mut().unwrap();
            session.ended_predecessor = ended.filter(|_| !requires_verified_window || can_follow);
            session.window_rebind_verified |= session.ended_predecessor.is_some();
        }
    }
    continuity_only
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
async fn old_window_is_clear(
    read: WindowRead<'_>,
    panes: &Panes,
    claude: &BTreeMap<String, ClaudeEvidence>,
    continuity_only: &BTreeSet<String>,
    old: &EndedWindow,
    deadline: Instant,
    (codex_thread, foreground_session): (Option<CodexThreadProbe>, Option<ForegroundSessionProbe>),
) -> bool {
    let Some(pane) = panes.values().find(|pane| {
        pane.window_id.as_ref() == Some(&old.window_id)
            || (pane.target.0 == old.pane_id && pane.window_id.is_none())
    }) else {
        return true;
    };
    if continuity_only.contains(&pane.target.0) || pane.window_id.is_none() {
        return false;
    }
    let deadline = deadline.min(Instant::now() + Duration::from_millis(150));
    tokio::time::timeout_at(deadline, async {
        let mut stream = subscribe_lifecycle(read.socket).await.ok()?;
        let target = std::slice::from_ref(&pane.target.0);
        let changed = async {
            while !stream.selection_event(target).await.ok()?.0 {}
            Some(())
        };
        let confirm = async {
            if pane.session.is_some() {
                let mut fresh = pane.clone();
                if !qualify_observed_dedicated_codex(read, &mut fresh, codex_thread, deadline, None)
                    .await
                {
                    reconcile_window_session(
                        read,
                        &mut fresh,
                        claude.get(&pane.target.0),
                        deadline,
                        foreground_session,
                    )
                    .await
                    .ok()?;
                }
                return fresh
                    .session
                    .filter(|session| session.id.0 != old.session_id)
                    .map(|_| ());
            }

            // An unreadable foreground is not an empty pane.
            let directory = codex_launch_directory(&old.window_id)?;
            if !std::fs::symlink_metadata(directory)
                .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
            {
                return None;
            }
            let mut wire = foreground_request(read.socket, &pane.target).await.ok()?;
            let reply = wire.response("process", "pane_process_info").await.ok()?;
            let info = &reply["process_info"];
            let shell = info["shell_pid"].as_u64().filter(|pid| *pid != 0)?;
            let [process] = info["foreground_processes"].as_array()?.as_slice() else {
                return None;
            };
            (info["pane_id"] == pane.target.0
                && info["foreground_process_group_id"].as_u64() == Some(shell)
                && process["pid"].as_u64() == Some(shell)
                && read
                    .require_current(&pane.target, &old.window_id)
                    .await
                    .is_ok())
            .then_some(())
        };
        tokio::select! {
            biased;
            _ = changed => None,
            proof = confirm => proof,
        }
    })
    .await
    .is_ok_and(|proof| proof.is_some())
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
    qualify_observed_dedicated_codex(WindowRead::live(socket), pane, probe, deadline, None).await
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
type SocketProcess = (u32, NonZeroU64);

#[cfg(any(target_os = "linux", target_os = "macos"))]
enum DedicatedProbeFailure {
    Unavailable(Option<(SocketProcess, SessionId)>),
    Changed,
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
struct DedicatedCodexSession {
    window: String,
    id: SessionId,
    process: SocketProcess,
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
impl DedicatedCodexSession {
    fn matches_live_window(&self, window: &str, reported: Option<&SessionId>) -> bool {
        self.window == window
            && reported.is_none_or(|id| id == &self.id)
            && process_info(self.process.0).is_some_and(|process| {
                let same_user = worker_effective_uid() == Some(process.uid);
                !process.exited && process.generation == self.process.1 && same_user
            })
    }
}

/// Last window of each conversation, kept by the host while it subscribes again.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) type WindowHistory = Arc<std::sync::Mutex<HashMap<String, WindowFollow>>>;

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[derive(Default)]
struct DedicatedSessions {
    next_probe: Option<String>,
    foregrounds: HashMap<String, ForegroundProbe>,
    /// Verified owners of the conversations in the latest view.
    processes: HashMap<String, (u32, std::num::NonZeroU64)>,
    history: WindowHistory,
    sessions: BTreeMap<String, DedicatedCodexSession>,
    waits: BTreeMap<String, (String, SocketProcess, HostFuture<'static, Option<()>>)>,
}

struct ForegroundProbe {
    foreground: ManagedForeground,
    verified: bool,
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
impl DedicatedSessions {
    fn needs_watch(&mut self, target: &str, process: SocketProcess) -> bool {
        if self
            .waits
            .get(target)
            .is_some_and(|(_, previous, _)| *previous == process)
        {
            return false;
        }
        self.waits.remove(target);
        true
    }

    fn observe_probe(
        &mut self,
        target: &str,
        window: &str,
        reported: Option<&SessionId>,
        probe: Result<Option<(SocketProcess, SessionId)>, DedicatedProbeFailure>,
        readiness: Option<(SocketProcess, HostFuture<'static, Option<()>>)>,
        continuity_only: &mut BTreeSet<String>,
    ) -> Option<SessionId> {
        let id = update_dedicated_session(
            self.sessions.entry(target.to_owned()),
            window,
            reported,
            probe,
            continuity_only,
        );
        if id.is_some() {
            self.waits.remove(target);
        } else if let Some((process, readiness)) = readiness {
            self.waits
                .insert(target.to_owned(), (window.to_owned(), process, readiness));
        }
        id
    }

    async fn ready(&mut self) {
        use std::task::Poll;
        std::future::poll_fn(|cx| {
            let mut ready = false;
            self.waits
                .retain(|_, (_, _, wait)| match wait.as_mut().poll(cx) {
                    Poll::Pending => true,
                    Poll::Ready(verified) => {
                        ready |= verified.is_some();
                        false
                    }
                });
            ready.then_some(()).map_or(Poll::Pending, Poll::Ready)
        })
        .await
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[cfg(test)]
tokio::task_local! {
    static DEDICATED_TEST_DISCOVERY: std::cell::RefCell<VecDeque<Option<(azami_plugin::worker::NativeSocket, Option<ManagedForeground>)>>>;
    static DEDICATED_TEST_WINDOW_DISCOVERY: std::cell::RefCell<BTreeMap<String, VecDeque<Option<(azami_plugin::worker::NativeSocket, Option<ManagedForeground>)>>>>;
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
async fn qualify_observed_dedicated_codex(
    read: WindowRead<'_>,
    pane: &mut PaneObservation,
    probe: Option<CodexThreadProbe>,
    deadline: Instant,
    mut observations: Option<(&mut DedicatedSessions, &mut BTreeSet<String>, &mut bool)>,
) -> bool {
    use WindowProofFailure::{Changed, Unavailable};

    let (Some(probe), Some(window)) = (probe, pane.window_id.as_deref()) else {
        return false;
    };
    if pane
        .session
        .as_ref()
        .is_some_and(|session| session.agent_label.as_deref() != Some("codex"))
        || !dedicated_codex_may_be_present(window)
    {
        return false;
    }
    // A dedicated launch receives input through its verified conversation.
    pane.kind = azami_plugin::worker::TargetKind::Adapter;

    let discover = || async {
        Ok::<_, NativeRouteRejection>(
            dedicated_codex_socket(read.socket, &pane.target, window)
                .await?
                .map(|(socket, foreground)| (socket, Some(foreground))),
        )
    };
    #[cfg(test)]
    let discover = || async {
        if let Ok(endpoint) = DEDICATED_TEST_WINDOW_DISCOVERY
            .try_with(|replies| {
                replies
                    .borrow_mut()
                    .get_mut(&pane.target.0)
                    .unwrap()
                    .pop_front()
                    .unwrap()
            })
            .or_else(|_| {
                DEDICATED_TEST_DISCOVERY
                    .try_with(|replies| replies.borrow_mut().pop_front().unwrap())
            })
        {
            return Ok(endpoint);
        }
        discover().await
    };
    let mut readiness = None;
    let mut watched_process = None;
    let mut answer = None;
    let mut foreground_probe = None;
    let result = if Instant::now() < deadline {
        tokio::time::timeout_at(deadline, async {
            let (endpoint, foreground) = discover().await.unwrap_or_default().ok_or(Unavailable)?;
            foreground_probe = foreground.clone().map(|foreground| ForegroundProbe {
                foreground,
                verified: false,
            });
            let process = (endpoint.process_id, endpoint.process_generation);
            let watch = observations
                .as_mut()
                .is_some_and(|(sessions, ..)| sessions.needs_watch(&pane.target.0, process));
            watched_process = Some(process);
            let Some(id) = probe(&endpoint, watch.then_some(&mut readiness)).await else {
                return Ok(None);
            };
            let identity = answer.insert((process, session_binding("herdr:codex", "codex", &id)));
            read.require_current(&pane.target, window).await?;
            let current = discover().await.unwrap_or_default().ok_or(Unavailable)?;
            if current != (endpoint, foreground.clone()) {
                return Err(Changed);
            }
            if let Some(probe) = &mut foreground_probe {
                probe.verified = true;
            }
            Ok(Some(identity.clone()))
        })
        .await
        .inspect(|_| {
            if let Some((_, _, clipped)) = &mut observations {
                **clipped = false;
            }
        })
        .unwrap_or(Err(Unavailable))
    } else {
        Err(Unavailable)
    };
    let result = result.map_err(|failure| match failure {
        Unavailable => DedicatedProbeFailure::Unavailable(answer),
        Changed => DedicatedProbeFailure::Changed,
    });

    let reported = pane.session.take();
    let id = if let Some((sessions, continuity_only, _)) = observations {
        if let Some(probe) = foreground_probe {
            sessions.foregrounds.insert(pane.target.0.clone(), probe);
        }
        sessions.observe_probe(
            &pane.target.0,
            window,
            reported.as_ref().map(|session| &session.id),
            result,
            watched_process.zip(readiness),
            continuity_only,
        )
    } else {
        result.ok().flatten().map(|(_, id)| id)
    };
    pane.session = id.map(|id| SessionObservation {
        ended_predecessor: None,
        window_rebind_verified: false,
        id,
        agent_label: Some("codex".into()),
        activity: reported.and_then(|session| session.activity),
    });
    true
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn update_dedicated_session(
    entry: Entry<'_, String, DedicatedCodexSession>,
    window: &str,
    reported: Option<&SessionId>,
    probe: Result<Option<(SocketProcess, SessionId)>, DedicatedProbeFailure>,
    continuity_only: &mut BTreeSet<String>,
) -> Option<SessionId> {
    if let Ok(Some((process, id))) = probe {
        entry.insert_entry(DedicatedCodexSession {
            window: window.to_owned(),
            id: id.clone(),
            process,
        });
        return Some(id);
    }
    let Entry::Occupied(old) = entry else {
        return None;
    };
    let proof = old.get();
    // The same live App Server preserves continuity without authorizing delivery.
    if let Err(DedicatedProbeFailure::Unavailable(answer)) = probe
        && answer.is_none_or(|(process, id)| process == proof.process && id == proof.id)
        && proof.matches_live_window(window, reported)
    {
        continuity_only.insert(old.key().clone());
        return Some(proof.id.clone());
    }
    old.remove();
    None
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
async fn reconcile_window_session(
    read: WindowRead<'_>,
    pane: &mut PaneObservation,
    claude: Option<&ClaudeEvidence>,
    deadline: Instant,
    foreground_session: Option<ForegroundSessionProbe>,
) -> Result<(), WindowProofFailure> {
    use WindowProofFailure::Unavailable;

    let foreground_session = foreground_session.ok_or(Unavailable)?;
    let missing = pane.session.is_none();
    let agent = match &pane.session {
        Some(session) => session.agent_label.as_deref().ok_or(Unavailable)?,
        None => "codex",
    };
    let claude = match agent {
        "claude-code" => {
            let evidence = claude
                .filter(|evidence| !evidence.continuity_only)
                .ok_or(Unavailable)?;
            // The selected pane already has a live Claude proof under the
            // same lifecycle subscription. Background rebinds need their check.
            if !read.recheck {
                return Ok(());
            }
            Some(&evidence.owner)
        }
        "codex" => None,
        _ => return Err(Unavailable),
    };
    let owner = prove_in_current_window(read, pane, deadline, async {
        let socket = read.socket;
        let processes = foreground_processes(socket, &pane.target).await.ok()?;
        // A qualified owner can share its foreground group with helpers.
        // Keep every recognized agent in the candidate set to reject conflicts.
        let mut candidates = processes.iter().filter(|process| {
            claude
                .is_none_or(|owner| process.pid == owner.pid || runtime_id(&process.name).is_some())
        });
        let process = candidates.next()?;
        if candidates.next().is_some()
            || claude.is_some_and(|owner| process.pid != owner.pid)
            || runtime_id(&process.name) != Some(agent)
        {
            return None;
        }
        let (pid, claude) = (process.pid, claude.cloned());
        let sweep = read.processes.cloned();
        let native_id = tokio::task::spawn_blocking(move || {
            foreground_session(pid, claude.as_ref(), sweep.as_deref())
        })
        .await
        .ok()??;
        let owner = if agent == "claude-code" {
            claude_binding(&native_id)
        } else {
            session_binding("herdr:codex", "codex", &native_id)
        };
        if missing && foreground_processes(socket, &pane.target).await.ok()? != processes {
            return None;
        }
        Some(owner)
    })
    .await?;
    if let Some(session) = &mut pane.session {
        session.window_rebind_verified = owner == session.id;
        session.id = owner;
    } else {
        pane.session = Some(SessionObservation {
            ended_predecessor: None,
            id: owner,
            agent_label: Some("codex".into()),
            activity: None,
            window_rebind_verified: true,
        });
    }
    Ok(())
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
async fn prove_in_current_window(
    read: WindowRead<'_>,
    pane: &PaneObservation,
    deadline: Instant,
    prove: impl Future<Output = Option<SessionId>>,
) -> Result<SessionId, WindowProofFailure> {
    use WindowProofFailure::Unavailable;

    let window = pane.window_id.as_ref().ok_or(Unavailable)?;
    if Instant::now() >= deadline {
        return Err(Unavailable);
    }
    tokio::time::timeout_at(deadline, async {
        // Each observation includes the socket generation in the window ID.
        read.require_current(&pane.target, window).await?;
        let owner = prove.await.ok_or(Unavailable)?;
        read.require_current(&pane.target, window).await?;
        Ok(owner)
    })
    .await
    .unwrap_or(Err(Unavailable))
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
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    foreground_session: Option<ForegroundSessionProbe>,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    claude_session: Option<ClaudeSessionProbe>,
    stream: Wire,
    current: Panes,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    claude: ClaudeReconciliation,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    dedicated_codex: DedicatedSessions,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    continuity_only: BTreeSet<String>,
    reported_continuity: BTreeSet<String>,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    reported_claude: BTreeMap<String, ClaudeEvidence>,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    reported_codex: HashMap<String, (u32, std::num::NonZeroU64)>,
    owned: Option<tokio::sync::watch::Receiver<PaneLaunches>>,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    reported_owned: PaneLaunches,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pending: VecDeque<ObservationChange>,
    window_layout_changed: bool,
    retry_until: Option<Instant>,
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
        let deadline = Instant::now() + OBSERVATION_SNAPSHOT_BUDGET;
        let result = tokio::time::timeout_at(
            self.retry_until.unwrap_or(deadline).min(deadline),
            read_stable_snapshot(&self.socket, &mut self.stream),
        )
        .await;
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        {
            use ObservationChange::PaneUpdated;
            let now = Instant::now();
            let end = self.retry_until.unwrap_or(now + Duration::from_secs(600));
            if result.is_err()
                && !self.stream.snapshot_invalidated
                && self.stream.frame.is_empty()
                && now < end
            {
                self.reconcile_at = end.min(now + QUIET_RECONCILIATION_INTERVAL);
                let (claude, owned) = (&self.reported_claude, &self.reported_owned);
                let dedicated = &self.dedicated_codex.sessions;
                let first_timeout = self.retry_until.is_none();
                self.window_layout_changed = false;
                if first_timeout && !self.current.is_empty() {
                    tracing::warn!(
                        "Herdr snapshot timed out; withholding unverified window evidence"
                    );
                }
                let mut held = Vec::new();
                for (id, pane) in &mut self.current {
                    let verified = !owned.contains_key(id)
                        && pane
                            .window_id
                            .as_deref()
                            .zip(pane.session.as_ref())
                            .is_some_and(|(window, session)| {
                                claude.get(id).is_some_and(|seen| !seen.continuity_only)
                                    || dedicated.get(id).is_some_and(|proof| {
                                        proof.matches_live_window(window, Some(&session.id))
                                    })
                            });
                    if !verified {
                        // A target with no window identity makes the layout incomplete.
                        let unconfirmed = PaneObservation {
                            target: pane.target.clone(),
                            kind: azami_plugin::worker::TargetKind::Adapter,
                            alternate_target_id: None,
                            window_id: None,
                            workspace_id: None,
                            label: None,
                            session: None,
                        };
                        self.continuity_only.remove(id);
                        if *pane != unconfirmed {
                            *pane = unconfirmed;
                            self.window_layout_changed = true;
                            self.pending.push_back(PaneUpdated(pane.clone()));
                        }
                    } else if first_timeout {
                        pane.kind = azami_plugin::worker::TargetKind::Adapter;
                        let session = pane.session.as_mut().expect("retained session");
                        session.window_rebind_verified = false;
                        session.ended_predecessor = None;
                        self.continuity_only.insert(id.clone());
                        held.push(PaneUpdated(pane.clone()));
                    }
                }
                // Withdraw unverified destinations before refreshing held continuity.
                self.pending.extend(held);
                self.retry_until = Some(end);
                return Ok(());
            }
        }
        let mut refreshed = match result.unwrap_or_else(|_| {
            tracing::warn!("Herdr observation snapshot timed out; continuity lost");
            Err(ContinuityLost::Gap)
        }) {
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
                self.claude.provider_sessions = reported_claude_sessions(&refreshed);
                let evidence = qualifier
                    .reconcile(&mut refreshed, &self.current, deadline.into_std())
                    .await;
                self.claude.evidence = ClaudeEvidence::qualified(&refreshed, evidence);
            } else {
                self.claude
                    .refresh(
                        &self.socket,
                        &mut refreshed,
                        &self.current,
                        deadline,
                        self.claude_session,
                    )
                    .await;
            }
            let continuity_only = verify_window_rebinds(
                WindowRead::live(&self.socket),
                &mut refreshed,
                &mut self.claude,
                deadline,
                self.codex_thread,
                self.foreground_session,
                &mut self.dedicated_codex,
            )
            .await;
            self.pending = differences(&self.current, &refreshed);
            for id in refreshed.keys() {
                let old = self.reported_claude.get(id);
                let new = self.claude.evidence.get(id);
                if old == new
                    && self.reported_codex.get(id) == self.dedicated_codex.processes.get(id)
                    && self.reported_continuity.contains(id) == continuity_only.contains(id)
                {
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
        self.retry_until = None;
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
        if self.retry_until.is_some() {
            self.ended = Some(ContinuityLost::Gap);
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
        if self.retry_until.is_some() {
            return None;
        }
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
    fn conversation_process(&self, target: &TargetId) -> Option<(u32, std::num::NonZeroU64)> {
        self.qualified_foreground_process(target)
            .or_else(|| self.reported_codex.get(&target.0).copied())
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn foreground_claude_conversation(&self, target: &TargetId) -> Option<&str> {
        let evidence = self.reported_claude.get(&target.0)?;
        (!evidence.continuity_only).then_some(evidence.owner.session_id.as_str())
    }

    fn next(&mut self) -> HostFuture<'_, Result<ObservationChange, ContinuityLost>> {
        Box::pin(async {
            loop {
                #[cfg(any(target_os = "linux", target_os = "macos"))]
                self.owned_updates();
                if let Some(lost) = self.ended {
                    self.record_observation(false);
                    return Err(lost);
                }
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
                            if let Some(process) = self.dedicated_codex.processes.get(id) {
                                self.reported_codex.insert(id.clone(), *process);
                            } else {
                                self.reported_codex.remove(id);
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
                {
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
                    #[cfg(any(target_os = "linux", target_os = "macos"))]
                    let conversation_ready = self.dedicated_codex.ready();
                    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
                    let conversation_ready = std::future::pending::<()>();
                    self.stream.snapshot_invalidated = true;
                    let result = tokio::select! {
                        event = self.stream.event() => event,
                        () = native_changed => Ok(()),
                        () = conversation_ready => Ok(()),
                        () = tokio::time::sleep_until(self.reconcile_at) => { self.stream.snapshot_invalidated = false; Ok(()) }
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
        claude_session: Option<ClaudeSessionProbe>,
    ) {
        self.reconcile(socket, panes, previous, deadline, |socket, pane, prior| {
            Box::pin(resolve_claude_pane(socket, pane, prior, claude_session))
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
        let provider_sessions = reported_claude_sessions(panes);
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
fn reported_claude_sessions(panes: &Panes) -> BTreeMap<String, Option<SessionId>> {
    panes
        .iter()
        .filter(|(_, pane)| claude_candidate(pane))
        .map(|(id, pane)| {
            (
                id.clone(),
                pane.session.as_ref().map(|session| session.id.clone()),
            )
        })
        .collect()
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
    claude_session: Option<ClaudeSessionProbe>,
) -> Option<ClaudeEvidence> {
    if !claude_candidate(pane) {
        return None;
    }
    let mut process = None;
    pane.session = match crate::worker::resolve_claude(socket, &pane.target, claude_session).await {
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
                ended_predecessor: None,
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
    foreground_session: Option<ForegroundSessionProbe>,
    claude_session: Option<ClaudeSessionProbe>,
) -> Result<Option<PaneObservation>, HostUnavailable> {
    let mut events = subscribe_lifecycle(socket)
        .await
        .map_err(|_| HostUnavailable)?;
    let mut pane = read_stable_snapshot(socket, &mut events)
        .await
        .map_err(|_| HostUnavailable)?
        .remove(&target.0);
    if let Some(pane) = &mut pane {
        resolve_claude_pane(socket, pane, expected, claude_session).await;
        if pane.session.is_none() {
            let _ = reconcile_window_session(
                WindowRead::live(socket),
                pane,
                None,
                Instant::now() + Duration::from_millis(150),
                foreground_session,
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
                    stream.snapshot_invalidated = true;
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
    #[cfg(any(target_os = "linux", target_os = "macos"))] claude_session: Option<
        ClaudeSessionProbe,
    >,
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
            if let Ok(observed) =
                crate::worker::resolve_claude(socket, &target, claude_session).await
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
    codex_thread: Option<CodexThreadProbe>,
    foreground_session: Option<ForegroundSessionProbe>,
    claude_session: Option<ClaudeSessionProbe>,
) -> Result<Vec<NativeSessionIdentity>, HostUnavailable> {
    let other_agent = |pane: &PaneObservation| {
        let session = pane.session.as_ref()?;
        let agent_label = session
            .agent_label
            .clone()
            .filter(|agent| agent != "claude-code")?;
        Some(
            serde_json::from_str::<[String; 3]>(&session.id.0)
                .map(|[_, _, id]| {
                    vec![NativeSessionIdentity {
                        target: pane.target.clone(),
                        binding: session.id.clone(),
                        agent_label,
                        id,
                    }]
                })
                .map_err(|_| HostUnavailable),
        )
    };
    let mut pane = snapshot(socket)
        .await
        .map_err(|_| HostUnavailable)?
        .remove(&target.0);
    if let Some(pane) = &mut pane {
        if let Err(WindowProofFailure::Changed) = reconcile_window_session(
            WindowRead::live(socket),
            pane,
            None,
            Instant::now() + Duration::from_millis(150),
            foreground_session,
        )
        .await
        {
            return Ok(Vec::new());
        }
        if let Some(found) = other_agent(pane) {
            return found;
        }
    }
    if let Ok(observed) = crate::worker::resolve_claude(socket, target, claude_session).await {
        return Ok((!observed.continuity_only)
            .then_some(observed.identity)
            .into_iter()
            .collect());
    }
    let Some(mut pane) = pane else {
        return Ok(Vec::new());
    };
    // Herdr can still report the Claude Code that ended in this window. Look for the
    // agent in front of it in the same order as the published observation.
    pane.session = None;
    let deadline = Instant::now() + Duration::from_millis(150);
    if !qualify_dedicated_codex(socket, &mut pane, codex_thread, deadline).await {
        // Without this proof the pane stays unidentified.
        let _ = reconcile_window_session(
            WindowRead::live(socket),
            &mut pane,
            None,
            deadline,
            foreground_session,
        )
        .await;
    }
    other_agent(&pane).unwrap_or_else(|| Ok(Vec::new()))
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
    title: Option<String>,
    agent_status: Option<String>,
    agent: Option<String>,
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

    pub(crate) fn binding_id(&self) -> Option<SessionId> {
        (self.kind == "id" && !self.value.is_empty())
            .then(|| session_binding(&self.source, &self.agent, &self.value))
    }
}

const CLAUDE_SOURCE: &str = "herdr:claude";
const CLAUDE_AGENT: &str = "claude";

/// Encode a Claude conversation using the binding stored for Herdr seats.
pub fn claude_binding(session: &str) -> SessionId {
    session_binding(CLAUDE_SOURCE, CLAUDE_AGENT, session)
}

/// Recover the native conversation ID from a Herdr Claude binding.
pub fn parse_claude_binding(binding: &SessionId) -> Option<String> {
    let [source, agent, session] = serde_json::from_str::<[String; 3]>(&binding.0).ok()?;
    (source == CLAUDE_SOURCE && agent == CLAUDE_AGENT).then_some(session)
}

/// Recover the native conversation ID from a Herdr Codex binding.
pub fn parse_codex_binding(binding: &SessionId) -> Option<String> {
    let [source, agent, session] = serde_json::from_str::<[String; 3]>(&binding.0).ok()?;
    (source == "herdr:codex" && agent == "codex").then_some(session)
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
        use azami_plugin::worker::TargetKind;
        let kind = if self.agent.as_deref() == Some("codex") {
            TargetKind::AdapterWithWindowSeating
        } else {
            TargetKind::Adapter
        };
        let session = self.agent_session.and_then(|session| {
            Some(SessionObservation {
                ended_predecessor: None,
                window_rebind_verified: false,
                id: session.binding_id()?,
                agent_label: Some(runtime_id(&session.agent).unwrap_or_default().to_owned()),
                activity: self.agent_status,
            })
        });
        Ok(PaneObservation {
            alternate_target_id: None,
            kind,
            target: TargetId(self.pane_id),
            window_id: self.terminal_id.filter(|terminal| !terminal.is_empty()),
            workspace_id: self.workspace_id,
            label: self.label.filter(|label| !label.is_empty()).or(self.title),
            session,
        })
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) async fn first_input_is_ready(socket: &Path, target: &TargetId) -> bool {
    let method = "agent.explain";
    let Ok(mut wire) =
        Wire::request(socket, method, method, json!({"target": target.0}), None).await
    else {
        return false;
    };
    wire.response(method, "agent_explain")
        .await
        .is_ok_and(|reply| reply["explain"]["visible_idle"] == true)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) async fn prompt_before(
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
    snapshot_invalidated: bool,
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
            snapshot_invalidated: false,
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

    pub(crate) async fn event(&mut self) -> Result<(), ContinuityLost> {
        self.lifecycle_frame().await.map(|_| ())
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    async fn selection_event(
        &mut self,
        sources: &[String],
    ) -> Result<(bool, bool), ContinuityLost> {
        let frame = self.lifecycle_frame().await?;
        let data = &frame["data"];
        let includes = |id: &Value| {
            let id = id
                .as_str()
                .filter(|id| !id.is_empty())
                .ok_or(ContinuityLost::Gap)?;
            Ok(sources.iter().any(|source| source == id))
        };
        let affected = match frame["event"].as_str() {
            Some("pane_created" | "pane_updated") => includes(&data["pane"]["pane_id"]),
            Some("pane_moved") => {
                let previous = includes(&data["previous_pane_id"])?;
                let current = includes(&data["pane"]["pane_id"])?;
                Ok(previous || current)
            }
            Some("pane_closed" | "pane_exited" | "pane_agent_detected") => {
                includes(&data["pane_id"])
            }
            _ => Err(ContinuityLost::Gap),
        }?;
        Ok((affected, frame["event"] == "pane_updated"))
    }

    async fn lifecycle_frame(&mut self) -> Result<Value, ContinuityLost> {
        let frame = self.frame().await?;
        if !frame["event"].is_string() || frame.get("data").is_none() {
            // An events_lost error is an explicit gap. An unexpected frame
            // also breaks continuity because this is a dedicated subscription.
            return Err(ContinuityLost::Gap);
        }
        Ok(frame)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::{io::AsyncWriteExt as _, net::UnixListener, time::timeout};

    use super::*;

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    tokio::task_local! {
        static SOURCE_PROOF_EVENT: Arc<tokio::sync::Notify>;
    }

    #[test]
    fn only_an_identified_window_agent_supports_window_seating() {
        use azami_plugin::worker::TargetKind;

        for (agent, kind) in [
            (Some("codex"), TargetKind::AdapterWithWindowSeating),
            (Some("claude"), TargetKind::Adapter),
            (None, TargetKind::Adapter),
        ] {
            let pane: Pane = serde_json::from_value(json!({
                "pane_id": "pane",
                "terminal_id": "window",
                "agent": agent,
            }))
            .unwrap();
            let observation = pane.into_observation().unwrap();
            assert_eq!(observation.kind, kind);
            assert!(observation.session.is_none());
        }
    }

    #[test]
    fn window_seating_does_not_use_only_the_reported_session_agent() {
        let pane: Pane = serde_json::from_value(json!({
            "pane_id": "pane",
            "terminal_id": "window",
            "agent_session": {
                "agent": "codex", "source": "herdr:codex", "kind": "id", "value": "conversation"
            }
        }))
        .unwrap();
        let observation = pane.into_observation().unwrap();
        assert_eq!(observation.kind, azami_plugin::worker::TargetKind::Adapter);
        assert_eq!(
            observation.session.unwrap().id,
            session_binding("herdr:codex", "codex", "conversation")
        );
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test(start_paused = true)]
    async fn window_seating_is_withheld_after_observing_a_replacement_window() {
        use azami_plugin::worker::TargetKind;

        let directory = tempfile::tempdir_in("/tmp").unwrap();
        let socket = directory.path().join("herdr.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        let pane = PaneObservation {
            alternate_target_id: None,
            kind: TargetKind::AdapterWithWindowSeating,
            target: TargetId("pane".into()),
            window_id: Some(window_identity(
                &window_namespace(&socket).unwrap(),
                "original",
            )),
            workspace_id: None,
            label: None,
            session: None,
        };
        let mut panes = BTreeMap::from([("pane".into(), pane)]);
        let mut claude = ClaudeReconciliation::default();
        let mut dedicated = DedicatedSessions::default();
        let reconcile = verify_window_rebinds(
            WindowRead::live(&socket),
            &mut panes,
            &mut claude,
            Instant::now() + Duration::from_secs(2),
            None,
            Some(|_, _, _| None),
            &mut dedicated,
        );
        let serve = async {
            let (mut wire, request) = accept_snapshot(&listener).await;
            reply_snapshot(
                &mut wire,
                &request,
                vec![json!({
                    "pane_id": "pane", "terminal_id": "replacement", "agent": "codex"
                })],
            )
            .await;
        };
        timeout(Duration::from_secs(3), async {
            tokio::join!(reconcile, serve)
        })
        .await
        .unwrap();
        assert_eq!(panes["pane"].kind, TargetKind::Adapter);
    }

    #[test]
    fn reads_and_preserves_the_stored_claude_binding() {
        let stored = SessionId(r#"["herdr:claude","claude","legacy-session"]"#.into());
        assert_eq!(
            parse_claude_binding(&stored).as_deref(),
            Some("legacy-session")
        );
        assert_eq!(claude_binding("legacy-session"), stored);
        assert_ne!(claude_binding("replacement-session"), stored);
        let pane: Pane = serde_json::from_value(json!({
            "pane_id": "pane",
            "agent_session": {
                "agent": "claude", "source": CLAUDE_SOURCE, "kind": "id", "value": "legacy-session"
            }
        }))
        .unwrap();
        let observed = pane.into_observation().unwrap().session.unwrap();
        assert_eq!(observed.id, stored);
        assert_eq!(observed.agent_label.as_deref(), Some("claude-code"));
        assert_eq!(
            parse_claude_binding(&session_binding("herdr:codex", "codex", "legacy-session")),
            None
        );
        assert_eq!(parse_codex_binding(&stored), None);
        assert_eq!(
            parse_codex_binding(&session_binding("herdr:codex", "codex", "shown")).as_deref(),
            Some("shown")
        );
    }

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
            snapshot_invalidated: false,
        }
    }

    async fn send(wire: &mut Wire, value: Value) {
        let mut payload = serde_json::to_vec(&value).unwrap();
        payload.push(b'\n');
        wire.socket.get_mut().write_all(&payload).await.unwrap();
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test]
    async fn first_input_requires_the_original_cold_foreground_and_visible_idle() {
        use azami_plugin::{SubmissionOutcome, WorkerProvider, worker::ProviderSettings};
        use std::num::NonZeroU64;

        for (foreground, terminal, has_session, visible_idle, reply, should_submit, dedicated) in [
            ("codex", "original", false, Some(true), true, true, false),
            ("codex", "original", false, Some(true), false, true, false),
            ("codex", "original", false, Some(false), true, false, false),
            ("codex", "original", false, None, true, false, false),
            ("zsh", "original", false, None, true, false, false),
            ("codex", "replacement", false, None, true, false, false),
            ("codex", "original", true, None, true, false, false),
            ("codex", "original", false, Some(true), true, false, true),
        ] {
            let directory = tempfile::tempdir_in("/tmp").unwrap();
            let socket = directory.path().join("notice.sock");
            let listener = UnixListener::bind(&socket).unwrap();
            let window = window_identity(&window_namespace(&socket).unwrap(), "original");
            let launch_directory = codex_launch_directory(&window).unwrap();
            let (completed, mut finished) = tokio::sync::oneshot::channel();
            let host = crate::worker::HerdrWorkerProvider::new(socket)
                .activate(ProviderSettings::new(NonZeroU64::new(1_000).unwrap()))
                .unwrap();
            let target = TargetId("pane".into());
            let body = "First Task.\n\n[azami-delivery:v3 1234abcd]";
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
                    assert_eq!(request["method"], "agent.explain");
                    assert_eq!(request["params"], json!({"target": "pane"}));
                    if let Some(visible_idle) = visible_idle {
                        send(
                                &mut wire,
                                json!({
                                    "id": request["id"],
                                    "result": {"type": "agent_explain", "explain": {"visible_idle": visible_idle}}
                                }),
                            )
                            .await;
                    }
                }
                if should_submit || dedicated {
                    let mut wire = tokio::select! {
                        biased;
                        wire = accept(&listener) => wire,
                        _ = &mut finished => return,
                    };
                    let request = wire.frame().await.unwrap();
                    assert_eq!(request["method"], "agent.prompt");
                    assert_eq!(request["params"], json!({"target": "pane", "text": body}));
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
                    async {
                        if dedicated {
                            std::fs::create_dir(&launch_directory).unwrap();
                        }
                        let outcome = host
                            .submit_first_input(
                                &target,
                                &window,
                                body,
                                std::time::Instant::now() + Duration::from_secs(2),
                            )
                            .await;
                        let _ = completed.send(());
                        if dedicated {
                            std::fs::remove_dir(&launch_directory).unwrap();
                        }
                        outcome
                    },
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
            observe_qualified(
                path.clone(),
                refresh.clone(),
                (None, None, None, None, None),
                WindowHistory::default(),
                status
            ),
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
    async fn a_foreground_recheck_cannot_publish_the_replacement_conversation_in_the_old_window() {
        use azami_plugin::worker::PaneQualification;

        struct RecheckingClaude(PathBuf);

        impl PaneQualifier for RecheckingClaude {
            fn reconcile<'a>(
                &'a mut self,
                panes: &'a mut Panes,
                _: &'a Panes,
                _: std::time::Instant,
            ) -> HostFuture<'a, BTreeMap<String, PaneQualification>> {
                Box::pin(async move {
                    let pane = panes.get_mut("pane").unwrap();
                    assert_eq!(
                        foreground_processes(&self.0, &pane.target)
                            .await
                            .unwrap()
                            .len(),
                        2
                    );
                    let processes = foreground_processes(&self.0, &pane.target).await.unwrap();
                    assert_eq!(
                        processes
                            .iter()
                            .map(|process| process.pid)
                            .collect::<Vec<_>>(),
                        [22]
                    );
                    pane.session = Some(SessionObservation {
                        ended_predecessor: None,
                        id: claude_binding("replacement-conversation"),
                        agent_label: Some("claude-code".into()),
                        window_rebind_verified: false,
                        activity: None,
                    });
                    BTreeMap::from([(
                        "pane".into(),
                        PaneQualification {
                            process: (22, std::num::NonZeroU64::MIN),
                            continuity_only: false,
                        },
                    )])
                })
            }

            fn changed(&self) -> HostFuture<'_, ()> {
                Box::pin(std::future::pending())
            }
        }

        let directory = tempfile::tempdir_in("/tmp").unwrap();
        let socket = Arc::new(directory.path().join("herdr.sock"));
        let listener = UnixListener::bind(socket.as_ref()).unwrap();
        let original = window_identity(&window_namespace(&socket).unwrap(), "A");
        let fixture = async {
            let events = accept_subscription(&listener).await;
            let (mut wire, request) = accept_snapshot(&listener).await;
            reply_snapshot(
                &mut wire,
                &request,
                vec![json!({"pane_id":"pane","terminal_id":"A"})],
            )
            .await;
            // The first foreground response is the cue to replace A with B.
            for pids in [&[11, 12][..], &[22][..]] {
                let mut wire = accept(&listener).await;
                let request = wire.frame().await.unwrap();
                assert_eq!(request["method"], "pane.process_info");
                send(&mut wire, json!({"id":request["id"], "result":{
                    "type":"pane_process_info", "process_info":{
                        "pane_id":"pane", "foreground_processes":pids.iter().map(|pid| json!({"pid":pid,"name":"claude"})).collect::<Vec<_>>()
                    }
                }})).await;
            }
            let (mut wire, request) = accept_snapshot(&listener).await;
            reply_snapshot(
                &mut wire,
                &request,
                vec![json!({"pane_id":"pane","terminal_id":"B"})],
            )
            .await;
            events
        };
        let subscribe = super::subscribe(
            socket.clone(),
            Arc::default(),
            (
                Some(Box::new(RecheckingClaude(socket.as_ref().clone()))),
                None,
                None,
                Some(|_, _, _| panic!("the replaced window cannot be proved")),
                None,
            ),
            None,
            WindowHistory::default(),
        );
        let (observed, _events) = timeout(Duration::from_secs(2), async {
            tokio::join!(subscribe, fixture)
        })
        .await
        .unwrap();
        let observed = observed.unwrap().into_subscription();
        let pane = &observed.initial.panes[0];
        assert_eq!(pane.window_id.as_ref(), Some(&original));
        assert_eq!(pane.session.as_ref().map(|session| &session.id), None);
        assert_eq!(
            observed
                .updates
                .foreground_claude_conversation(&pane.target),
            None
        );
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
                alternate_target_id: None,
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
                WindowRead::live(&socket),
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
            assert_eq!(result.is_ok(), verified);
            assert_eq!(
                matches!(result, Err(WindowProofFailure::Changed)),
                !verified
            );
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
            alternate_target_id: None,
            kind: azami_plugin::worker::TargetKind::Adapter,
            target: TargetId("pane".into()),
            window_id: Some(window),
            workspace_id: None,
            label: None,
            session: Some(SessionObservation {
                ended_predecessor: None,
                window_rebind_verified: false,
                id: session_binding("herdr:codex", "codex", "previous"),
                agent_label: Some("codex".into()),
                activity: None,
            }),
        };
        let qualified = qualify_dedicated_codex(
            &fixture.path().join("herdr.sock"),
            &mut pane,
            Some(|_, _| Box::pin(std::future::pending())),
            Instant::now(),
        )
        .await;
        std::fs::remove_dir(directory).unwrap();
        assert!(qualified);
        assert!(pane.session.is_none());
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test]
    async fn ambiguous_dedicated_probe_does_not_advertise_a_first_input_target() {
        let fixture = tempfile::tempdir_in("/tmp").unwrap();
        let window = hex::encode(Sha256::digest(
            fixture.path().as_os_str().as_encoded_bytes(),
        ));
        let directory = codex_launch_directory(&window).unwrap();
        std::fs::create_dir(&directory).unwrap();
        let target = TargetId("pane".into());
        let endpoint = azami_plugin::worker::NativeSocket {
            path: directory.join("app.sock"),
            process_id: std::process::id(),
            process_generation: NonZeroU64::MIN,
            #[cfg(target_os = "macos")]
            identity: NativeSessionIdentity {
                target: target.clone(),
                agent_label: "codex".into(),
                id: String::new(),
                binding: SessionId(String::new()),
            },
        };
        let mut pane = PaneObservation {
            alternate_target_id: None,
            kind: azami_plugin::worker::TargetKind::AdapterWithWindowSeating,
            target,
            window_id: Some(window),
            workspace_id: None,
            label: None,
            session: None,
        };
        let mut sessions = DedicatedSessions::default();
        let mut continuity = BTreeSet::new();
        let mut clipped = false;
        let qualified = DEDICATED_TEST_DISCOVERY
            .scope(
                std::cell::RefCell::new(VecDeque::from([Some((endpoint, None))])),
                qualify_observed_dedicated_codex(
                    WindowRead::live(&fixture.path().join("herdr.sock")),
                    &mut pane,
                    Some(|_, readiness| {
                        *readiness.unwrap() = Some(Box::pin(std::future::pending()));
                        Box::pin(async { None })
                    }),
                    Instant::now() + Duration::from_secs(2),
                    Some((&mut sessions, &mut continuity, &mut clipped)),
                ),
            )
            .await;
        std::fs::remove_dir(directory).unwrap();
        assert!(qualified && pane.session.is_none());
        assert_eq!(sessions.waits.len(), 1);
        assert!(pane.window_id.is_some());
        assert_eq!(
            pane.kind,
            azami_plugin::worker::TargetKind::Adapter,
            "the ambiguous dedicated listener advertised window-only seating",
        );
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test]
    async fn dedicated_probe_keeps_only_the_same_reply_after_recheck_is_unavailable() {
        let fixture = tempfile::tempdir_in("/tmp").unwrap();
        let window = hex::encode(Sha256::digest(
            fixture.path().as_os_str().as_encoded_bytes(),
        ));
        let directory = codex_launch_directory(&window).unwrap();
        std::fs::create_dir(&directory).unwrap();
        let socket = fixture.path().join("herdr.sock");
        let target = TargetId("pane".into());
        let pid = std::process::id();
        let (generation, _) = process_stamp(pid, worker_effective_uid().unwrap()).unwrap();
        let previous = session_binding("herdr:codex", "codex", "previous");
        let mut outcomes = Vec::new();
        for (reply, changed_endpoint) in [
            ("previous", false),
            ("replacement", false),
            ("previous", true),
        ] {
            let endpoint = azami_plugin::worker::NativeSocket {
                path: reply.into(),
                process_id: pid,
                process_generation: generation,
                #[cfg(target_os = "macos")]
                identity: NativeSessionIdentity {
                    target: target.clone(),
                    binding: previous.clone(),
                    agent_label: "codex".into(),
                    id: "previous".into(),
                },
            };
            let rechecked = changed_endpoint.then(|| azami_plugin::worker::NativeSocket {
                path: "other-socket".into(),
                ..endpoint.clone()
            });
            let mut sessions = DedicatedSessions::default();
            let mut continuity = BTreeSet::new();
            sessions.sessions.insert(
                target.0.clone(),
                DedicatedCodexSession {
                    window: window.clone(),
                    id: previous.clone(),
                    process: (pid, generation),
                },
            );
            let mut pane = PaneObservation {
                alternate_target_id: None,
                kind: azami_plugin::worker::TargetKind::Adapter,
                target: target.clone(),
                window_id: Some(window.clone()),
                workspace_id: None,
                label: None,
                session: None,
            };
            let qualified = DEDICATED_TEST_DISCOVERY
                .scope(
                    std::cell::RefCell::new(VecDeque::from([
                        Some((endpoint, None)),
                        rechecked.map(|socket| (socket, None)),
                    ])),
                    qualify_observed_dedicated_codex(
                        WindowRead {
                            socket: &socket,
                            recheck: false,
                            processes: None,
                        },
                        &mut pane,
                        Some(|endpoint, _| {
                            Box::pin(async { Some(endpoint.path.to_str().unwrap().into()) })
                        }),
                        Instant::now() + Duration::from_secs(2),
                        Some((&mut sessions, &mut continuity, &mut false)),
                    ),
                )
                .await;
            outcomes.push((
                qualified,
                pane.session.map(|session| session.id),
                sessions.sessions.contains_key(&target.0),
                continuity.contains(&target.0),
            ));
        }
        std::fs::remove_dir(directory).unwrap();
        assert_eq!(
            outcomes,
            [
                (true, Some(previous), true, true),
                (true, None, false, false),
                (true, None, false, false)
            ]
        );
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test]
    async fn dedicated_follow_waits_for_a_reopened_source_with_an_unreadable_conversation() {
        assert_dedicated_follow(false, false, None).await;
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test]
    async fn dedicated_follow_rereads_the_source_after_probing_a_destination() {
        assert_dedicated_follow(true, false, None).await;
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test]
    async fn dedicated_follow_discards_source_proof_invalidated_by_a_lifecycle_event() {
        assert_dedicated_follow(true, true, None).await;
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test]
    async fn dedicated_follow_reaches_destination_after_an_earlier_stalled_window() {
        assert_dedicated_follow(true, false, Some(FollowContrast::EarlierStall)).await;
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test]
    async fn dedicated_observation_keeps_the_budget_without_a_follow_candidate() {
        assert_dedicated_follow(true, false, Some(FollowContrast::NoCandidate)).await;
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test]
    async fn dedicated_follow_waits_when_an_earlier_window_exhausts_the_budget() {
        assert_dedicated_follow(true, false, Some(FollowContrast::Exhausted)).await;
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test]
    async fn dedicated_follow_moves_when_the_source_keeps_its_other_conversation() {
        assert_dedicated_follow(true, false, Some(FollowContrast::Immediate)).await;
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test]
    async fn claude_follows_only_the_proved_conversation_after_its_old_launch_ends() {
        let uid = worker_effective_uid().unwrap();
        let pid = std::process::id();
        let (generation, _) = process_stamp(pid, uid).unwrap();
        let original = claude_binding("original");
        let other = claude_binding("unrelated");
        let directory = tempfile::tempdir_in("/tmp").unwrap();
        let socket = directory.path().join("herdr.sock");
        let pane = |id: &str, binding: &SessionId, verified| PaneObservation {
            alternate_target_id: None,
            kind: azami_plugin::worker::TargetKind::Adapter,
            target: TargetId(id.into()),
            window_id: Some(format!("window-{id}")),
            workspace_id: None,
            label: None,
            session: Some(SessionObservation {
                ended_predecessor: None,
                window_rebind_verified: verified,
                id: binding.clone(),
                agent_label: Some("claude-code".into()),
                activity: None,
            }),
        };
        let observe = async |panes: &mut Panes,
                             claude: &mut ClaudeReconciliation,
                             sessions: &mut DedicatedSessions| {
            verify_window_rebinds(
                WindowRead {
                    socket: &socket,
                    recheck: false,
                    processes: None,
                },
                panes,
                claude,
                Instant::now() + Duration::from_secs(1),
                None,
                Some(|_, _, _| None),
                sessions,
            )
            .await;
        };
        let evidence = |id: &str, binding: &SessionId, generation| ClaudeReconciliation {
            evidence: BTreeMap::from([(
                id.into(),
                ClaudeEvidence {
                    owner: ProcessConversation {
                        pid,
                        generation,
                        session_id: parse_claude_binding(binding).unwrap(),
                    },
                    continuity_only: false,
                },
            )]),
            ..Default::default()
        };
        for (ended, verified, duplicate, matches, source_unreadable, expected) in [
            (false, true, false, true, false, false),
            (true, false, false, true, false, false),
            (true, true, true, true, false, false),
            (true, true, false, false, false, false),
            (true, true, false, true, false, true),
            (true, true, false, true, true, false),
        ] {
            let old_generation = if ended {
                NonZeroU64::new(generation.get() - 1).unwrap()
            } else {
                generation
            };
            let mut sessions = DedicatedSessions::default();
            let mut old = Panes::from([("A".into(), pane("A", &original, false))]);
            let mut claude = evidence("A", &original, old_generation);
            observe(&mut old, &mut claude, &mut sessions).await;
            assert!(
                old["A"]
                    .session
                    .as_ref()
                    .unwrap()
                    .ended_predecessor
                    .is_none()
            );

            let binding = if matches { &original } else { &other };
            let mut panes = Panes::from([("B".into(), pane("B", binding, verified))]);
            if duplicate {
                panes.insert("C".into(), pane("C", &original, false));
            }
            if source_unreadable {
                panes.insert("A".into(), pane("A", &other, false));
            }
            let gate = source_unreadable.then(|| UnixListener::bind(&socket).unwrap());
            let mut claude = evidence("B", binding, generation);
            if let Some(gate) = gate {
                let ((), ()) =
                    tokio::join!(observe(&mut panes, &mut claude, &mut sessions), async {
                        let (mut stream, _) = timeout(Duration::from_secs(1), gate.accept())
                            .await
                            .unwrap()
                            .unwrap();
                        // Keep A's final read unanswered until the existing deadline closes the connection.
                        let mut request = Vec::new();
                        tokio::io::AsyncReadExt::read_to_end(&mut stream, &mut request)
                            .await
                            .unwrap();
                        assert!(!request.is_empty());
                    });
            } else {
                observe(&mut panes, &mut claude, &mut sessions).await;
            }
            let source = panes["B"]
                .session
                .as_ref()
                .unwrap()
                .ended_predecessor
                .as_deref();
            assert_eq!(
                source.map(|old| old.pane_id.as_str()),
                expected.then_some("A")
            );
            if source_unreadable {
                assert!(!panes["B"].session.as_ref().unwrap().window_rebind_verified);
            }
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum FollowContrast {
        Immediate,
        EarlierStall,
        NoCandidate,
        Exhausted,
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    async fn assert_dedicated_follow(
        source_readable: bool,
        invalidated: bool,
        contrast: Option<FollowContrast>,
    ) {
        use azami_plugin::worker::{NativeSocket, TargetKind};
        let fixture = tempfile::tempdir_in("/tmp").unwrap();
        let window = |target: &str| {
            hex::encode(Sha256::digest(
                fixture.path().join(target).as_os_str().as_encoded_bytes(),
            ))
        };
        let old_window = window("A");
        let new_window = window("B");
        let unrelated = window("C");
        let directories =
            [&old_window, &new_window, &unrelated].map(|id| codex_launch_directory(id).unwrap());
        for directory in &directories {
            std::fs::create_dir(directory).unwrap();
        }
        let uid = worker_effective_uid().unwrap();
        let pid = std::process::id();
        let (generation, _) = process_stamp(pid, uid).unwrap();
        let conversation = session_binding("herdr:codex", "codex", "original");
        let mut sessions = DedicatedSessions::default();
        follow_window(
            &mut sessions.history.lock().unwrap(),
            conversation.0.clone(),
            (pid, NonZeroU64::new(generation.get() - 1).unwrap()),
            || EndedWindow {
                destination_alias: None,
                pane_id: "A".into(),
                session_id: conversation.0.clone(),
                window_id: old_window.clone(),
            },
            true,
            uid,
        );
        let make_pane = |target: &str, window_id: &str| PaneObservation {
            alternate_target_id: None,
            kind: TargetKind::Adapter,
            target: TargetId(target.into()),
            window_id: Some(window_id.into()),
            workspace_id: None,
            label: None,
            session: None,
        };
        let endpoint = |target: &str| NativeSocket {
            path: target.into(),
            process_id: pid,
            process_generation: generation,
            #[cfg(target_os = "macos")]
            identity: NativeSessionIdentity {
                target: TargetId(target.into()),
                binding: conversation.clone(),
                agent_label: "codex".into(),
                id: "original".into(),
            },
        };
        let foreground = ManagedForeground {
            process: (pid, generation),
            resume: Some("original".into()),
        };
        let b = || {
            let mut foreground = foreground.clone();
            if contrast == Some(FollowContrast::NoCandidate) {
                foreground.resume = None;
            }
            Some((endpoint("B"), Some(foreground)))
        };
        let mut current = BTreeMap::from([
            ("A".into(), make_pane("A", &old_window)),
            ("B".into(), make_pane("B", &new_window)),
        ]);
        let stalled = matches!(
            contrast,
            Some(
                FollowContrast::EarlierStall
                    | FollowContrast::NoCandidate
                    | FollowContrast::Exhausted
            )
        );
        if stalled {
            // Same priority as B before the fix, and ordered before it by ID.
            current.insert("A0".into(), make_pane("A0", &unrelated));
        }
        let scope = fixture.path().join("herdr.sock");
        let a = |label| {
            Some((
                endpoint(label),
                Some(ManagedForeground {
                    process: (pid, generation),
                    resume: None,
                }),
            ))
        };
        let mut replies = VecDeque::from([a("A")]);
        let mut server = None;
        let event = Arc::new(tokio::sync::Notify::new());
        if source_readable {
            let later = if contrast.is_some() {
                "A-stable"
            } else if invalidated {
                "A-changed"
            } else {
                "A-resumed"
            };
            replies.push_back(a("A"));
            if stalled {
                replies.push_back(a("C"));
            }
            replies.extend([b(), b()]);
            replies.extend([a(later), a(later)]);
            let listener = UnixListener::bind(&scope).unwrap();
            let event = event.clone();
            server = Some(tokio::spawn(async move {
                let mut subscription = accept_subscription(&listener).await;
                if invalidated {
                    send(
                        &mut subscription,
                        json!({"event": "pane_updated", "data": {"pane": {"pane_id": "A"}}}),
                    )
                    .await;
                    event.notify_one();
                }
                std::future::pending::<()>().await;
            }));
        } else {
            replies.extend([b(), b()]);
        }
        SOURCE_PROOF_EVENT
            .scope(
                event,
                DEDICATED_TEST_DISCOVERY.scope(
                    std::cell::RefCell::new(replies),
                    verify_window_rebinds(
                        WindowRead {
                            socket: &scope,
                            recheck: false,
                            processes: None,
                        },
                        &mut current,
                        &mut ClaudeReconciliation::default(),
                        Instant::now()
                            + match contrast {
                                Some(
                                    FollowContrast::EarlierStall | FollowContrast::NoCandidate,
                                ) => Duration::from_millis(250),
                                Some(FollowContrast::Exhausted) => Duration::from_millis(125),
                                _ => Duration::from_secs(2),
                            },
                        Some(if source_readable {
                            |endpoint, _| {
                                Box::pin(async move {
                                    if endpoint.path == Path::new("C") {
                                        std::future::pending::<()>().await;
                                    }
                                    if endpoint.path == Path::new("A-changed") {
                                        SOURCE_PROOF_EVENT.with(Arc::clone).notified().await;
                                    }
                                    Some(
                                        match endpoint.path.to_str().unwrap() {
                                            "A" | "A-changed" | "A-stable" => "different",
                                            _ => "original",
                                        }
                                        .into(),
                                    )
                                })
                            }
                        } else {
                            |endpoint, _| {
                                Box::pin(async move {
                                    if endpoint.path == Path::new("A") {
                                        std::future::pending::<()>().await;
                                    }
                                    Some("original".into())
                                })
                            }
                        }),
                        None,
                        &mut sessions,
                    ),
                ),
            )
            .await;
        for directory in &directories {
            std::fs::remove_dir(directory).unwrap();
        }
        if let Some(server) = server {
            server.abort();
        }
        assert_eq!(
            current["A"].session.as_ref().map(|session| &session.id),
            source_readable
                .then(|| session_binding("herdr:codex", "codex", "different"))
                .as_ref(),
        );
        if contrast == Some(FollowContrast::Exhausted) {
            assert!(current["B"].session.is_none());
            return;
        }
        let b = current["B"]
            .session
            .as_ref()
            .expect("B is published within the original deadline");
        assert_eq!(b.id, conversation);
        if matches!(
            contrast,
            Some(FollowContrast::Immediate | FollowContrast::EarlierStall)
        ) {
            assert_eq!(
                b.ended_predecessor
                    .as_ref()
                    .map(|source| source.pane_id.as_str()),
                Some("A"),
                "B must follow once A is verified in its other conversation"
            );
        } else {
            assert!(
                b.ended_predecessor.is_none(),
                "B cannot take the seat on an unreadable or stale source"
            );
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn dedicated_discovery_gap_preserves_only_conversation_continuity() {
        let pid = std::process::id();
        let (generation, _) = process_stamp(pid, worker_effective_uid().unwrap()).unwrap();
        let process = (pid, generation);
        let previous = session_binding("herdr:codex", "codex", "previous");
        let replacement = session_binding("herdr:codex", "codex", "replacement");
        let mut ended = std::process::Command::new("/bin/sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let ended_pid = ended.id();
        let (ended_generation, _) =
            process_stamp(ended_pid, worker_effective_uid().unwrap()).unwrap();
        ended.kill().unwrap();
        ended.wait().unwrap();

        for (known_process, window, reported, keep) in [
            (process, "window", None, true),
            (process, "window", Some(&previous), true),
            ((ended_pid, ended_generation), "window", None, false),
            (
                (pid, generation.checked_add(1).unwrap()),
                "window",
                None,
                false,
            ),
            (process, "other-window", None, false),
            (process, "window", Some(&replacement), false),
        ] {
            let mut sessions = BTreeMap::new();
            let mut continuity = BTreeSet::new();
            update_dedicated_session(
                sessions.entry("pane".into()),
                "window",
                None,
                Ok(Some((known_process, previous.clone()))),
                &mut continuity,
            );
            assert!(!continuity.contains("pane"));

            // A failed discovery reaches this boundary without a verified endpoint
            // or a pending App Server reply.
            let observed = update_dedicated_session(
                sessions.entry("pane".into()),
                window,
                reported,
                Err(DedicatedProbeFailure::Unavailable(None)),
                &mut continuity,
            );
            assert_eq!(observed.as_ref(), keep.then_some(&previous));
            assert_eq!(sessions.contains_key("pane"), keep);
            assert_eq!(continuity.contains("pane"), keep);
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    struct RotationSweep {
        ready: Vec<String>,
        next_probe: Option<String>,
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    async fn dedicated_rotation_fixture(
        delays_ms: impl IntoIterator<Item = u64>,
        sweeps: usize,
        remove_after_first: Option<&str>,
        remaining_ms: Option<u64>,
    ) -> Vec<RotationSweep> {
        struct LeaveProbeBudget(Duration);

        impl PaneQualifier for LeaveProbeBudget {
            fn reconcile<'a>(
                &'a mut self,
                _: &'a mut Panes,
                _: &'a Panes,
                deadline: std::time::Instant,
            ) -> HostFuture<'a, BTreeMap<String, azami_plugin::worker::PaneQualification>>
            {
                Box::pin(async move {
                    tokio::time::sleep_until(Instant::from_std(deadline) - self.0).await;
                    BTreeMap::new()
                })
            }

            fn changed(&self) -> HostFuture<'_, ()> {
                Box::pin(std::future::pending())
            }
        }

        struct LaunchDirectories(Vec<PathBuf>);
        impl Drop for LaunchDirectories {
            fn drop(&mut self) {
                for path in &self.0 {
                    let _ = std::fs::remove_dir(path);
                }
            }
        }

        let fixture = tempfile::tempdir_in("/tmp").unwrap();
        let socket = Arc::new(fixture.path().join("herdr.sock"));
        let listener = UnixListener::bind(&*socket).unwrap();
        let namespace = window_namespace(&socket).unwrap();
        let pid = std::process::id();
        let (generation, _) = process_stamp(pid, worker_effective_uid().unwrap()).unwrap();
        let mut directories = LaunchDirectories(Vec::new());
        let mut endpoints = BTreeMap::new();
        let mut rows = Vec::new();
        for (index, delay) in delays_ms.into_iter().enumerate() {
            let pane = format!("p{:02}", index + 1);
            let path = codex_launch_directory(&window_identity(&namespace, &pane)).unwrap();
            std::fs::create_dir(&path).unwrap();
            directories.0.push(path);
            let endpoint = azami_plugin::worker::NativeSocket {
                path: format!("{delay}/{pane}").into(),
                process_id: pid,
                process_generation: generation,
                #[cfg(target_os = "macos")]
                identity: NativeSessionIdentity {
                    target: TargetId(pane.clone()),
                    binding: session_binding("herdr:codex", "codex", &pane),
                    id: pane.clone(),
                    agent_label: "codex".into(),
                },
            };
            endpoints.insert(
                pane.clone(),
                VecDeque::from([Some((endpoint.clone(), None)), Some((endpoint, None))]),
            );
            rows.push(json!({"pane_id": pane, "terminal_id": pane, "agent": "codex"}));
        }
        let rows = Arc::new(std::sync::Mutex::new(rows));
        let observed_rows = Arc::clone(&rows);
        let host = tokio::spawn(async move {
            let _subscription = accept_subscription(&listener).await;
            loop {
                let mut wire = accept(&listener).await;
                let request = wire.frame().await.unwrap();
                assert_eq!(request["method"], "session.snapshot");
                let rows = observed_rows.lock().unwrap().clone();
                reply_snapshot(&mut wire, &request, rows).await;
            }
        });
        let mut updates = super::subscribe(
            socket,
            Arc::default(),
            (None, None, None, None, None),
            None,
            WindowHistory::default(),
        )
        .await
        .unwrap();
        updates.qualifier = remaining_ms.map(|remaining| {
            Box::new(LeaveProbeBudget(Duration::from_millis(remaining))) as Box<dyn PaneQualifier>
        });
        updates.codex_thread = Some(|endpoint, _| {
            Box::pin(async move {
                let delay = endpoint
                    .path
                    .parent()
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .parse()
                    .unwrap();
                tokio::time::sleep(Duration::from_millis(delay)).await;
                Some(endpoint.path.file_name().unwrap().to_str().unwrap().into())
            })
        });
        let mut observations = Vec::new();
        for sweep in 0..sweeps {
            DEDICATED_TEST_WINDOW_DISCOVERY
                .scope(
                    std::cell::RefCell::new(endpoints.clone()),
                    updates.refresh(),
                )
                .await
                .unwrap();
            while updates.refresh_has_pending_changes() {
                updates.next().await.unwrap();
            }
            observations.push(RotationSweep {
                ready: updates
                    .current
                    .iter()
                    .filter_map(|(id, pane)| {
                        let session = pane.session.as_ref()?;
                        assert_eq!(session.id, session_binding("herdr:codex", "codex", id));
                        (!updates.continuity_only(&pane.target)).then(|| id.clone())
                    })
                    .collect(),
                next_probe: updates.dedicated_codex.next_probe.clone(),
            });
            if sweep == 0
                && let Some(target) = remove_after_first
            {
                rows.lock().unwrap().retain(|row| row["pane_id"] != target);
            }
        }
        host.abort();
        observations
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test(start_paused = true)]
    async fn dedicated_refresh_recovers_an_unstarted_window_next_sweep() {
        // The readiness bound below applies to this fixture with the full 2 s
        // available at the start of each dedicated sweep.
        let delays = [210; 14].into_iter().chain([15; 2]);
        let sweeps = dedicated_rotation_fixture(delays, 16, None, None).await;
        for (index, sweep) in sweeps.iter().enumerate() {
            println!(
                "MIXED_READY,{},{:?},{:?}",
                index + 1,
                sweep.ready,
                sweep.next_probe
            );
        }
        assert!(sweeps[0].ready.is_empty());
        assert_eq!(sweeps[1].ready, ["p15", "p16"]);
        for (index, pair) in sweeps[1..].windows(2).enumerate() {
            for pane in ["p15", "p16"] {
                assert!(
                    pair.iter()
                        .any(|sweep| sweep.ready.iter().any(|id| id == pane)),
                    "{pane} missed consecutive sweeps {} and {}",
                    index + 2,
                    index + 3,
                );
            }
        }
        assert_eq!(sweeps[15].ready, ["p15", "p16"]);
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test(start_paused = true)]
    async fn dedicated_refresh_resumes_after_a_removed_cursor_window() {
        let delays = [210; 14].into_iter().chain([15; 2]);
        let sweeps = dedicated_rotation_fixture(delays, 2, Some("p14"), None).await;
        assert!(sweeps[0].ready.is_empty());
        assert_eq!(sweeps[1].ready, ["p15", "p16"]);
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test(start_paused = true)]
    async fn dedicated_refresh_retries_a_tail_probe_with_a_partial_budget() {
        let delays = [210; 13].into_iter().chain([135]);
        let sweeps = dedicated_rotation_fixture(delays, 4, None, None).await;
        assert!(sweeps[0].ready.is_empty());
        println!(
            "PARTIAL,{:?}",
            sweeps.iter().map(|sweep| &sweep.ready).collect::<Vec<_>>()
        );
        assert_eq!(sweeps[1].ready, ["p14"]);
        assert_eq!(sweeps[0].next_probe.as_deref(), Some("p14"));
        assert!(sweeps[2..].iter().all(|sweep| sweep.ready == ["p14"]));
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test(start_paused = true)]
    async fn dedicated_refresh_does_not_save_a_completed_tail_probe_with_a_partial_budget() {
        let delays = [210; 13].into_iter().chain([15]);
        let sweeps = dedicated_rotation_fixture(delays, 2, None, None).await;
        assert_eq!(sweeps[0].ready, ["p14"]);
        assert!(sweeps[0].next_probe.is_none());
        assert_eq!(sweeps[1].ready, ["p14"]);
        assert!(sweeps[1].next_probe.is_none());
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test(start_paused = true)]
    async fn dedicated_refresh_leaves_no_cursor_when_every_probe_gets_its_budget() {
        let sweeps = dedicated_rotation_fixture([135; 14], 2, None, None).await;
        for sweep in sweeps {
            assert_eq!(sweep.ready.len(), 14);
            assert!(sweep.next_probe.is_none());
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test(start_paused = true)]
    async fn dedicated_refresh_advances_past_a_completed_short_probe() {
        let sweeps = dedicated_rotation_fixture([60, 60], 4, None, Some(100)).await;
        let ready: Vec<_> = sweeps.into_iter().map(|sweep| sweep.ready).collect();
        assert_eq!(ready, [["p01"], ["p02"], ["p01"], ["p02"]]);
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test(start_paused = true)]
    async fn dedicated_refresh_advances_after_retrying_a_probe_that_still_times_out() {
        let sweeps = dedicated_rotation_fixture([210, 60], 4, None, Some(100)).await;
        let ready: Vec<_> = sweeps.into_iter().map(|sweep| sweep.ready).collect();
        assert!(ready[0].is_empty());
        assert!(ready[1].is_empty());
        assert_eq!(ready[2], ["p02"]);
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test(start_paused = true)]
    async fn dedicated_refresh_cannot_qualify_a_window_without_shared_time() {
        let sweeps = dedicated_rotation_fixture([60, 60], 4, None, Some(0)).await;
        assert!(sweeps.iter().all(|sweep| sweep.ready.is_empty()));
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test(start_paused = true)]
    async fn count_dedicated_refreshes_to_cover_windows() {
        for windows in [16, 25] {
            for delay in [45, 70, 200] {
                let delays = (0..windows).map(|index| match delay {
                    200 if index < 14 => 210,
                    200 => 15,
                    _ => 3 * delay,
                });
                let sweeps = dedicated_rotation_fixture(delays, 6, None, None).await;
                let mut seen = BTreeSet::new();
                let cumulative: Vec<_> = sweeps
                    .iter()
                    .map(|sweep| {
                        seen.extend(&sweep.ready);
                        seen.len()
                    })
                    .collect();
                println!("COVERAGE,{windows},{delay},{cumulative:?}");
                let full = cumulative.iter().position(|&count| count == windows);
                assert_eq!(full.map(|index| index + 1), (delay == 45).then_some(2));
                if delay == 70 {
                    assert!(seen.is_empty());
                } else if delay == 200 {
                    assert_eq!(cumulative[1], windows - 14);
                    assert_eq!(seen.len(), windows - 14);
                }
            }
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test(start_paused = true)]
    async fn dedicated_probe_deadline_keeps_the_verified_conversation() {
        let pid = std::process::id();
        let (generation, _) = process_stamp(pid, worker_effective_uid().unwrap()).unwrap();
        let process = (pid, generation);
        let target = "pane";
        let previous = session_binding("herdr:codex", "codex", "previous");
        let replacement = session_binding("herdr:codex", "codex", "replacement");
        let mut sessions = BTreeMap::new();
        let mut continuity = BTreeSet::new();
        let budget = Duration::from_millis(150);
        let deadline = Instant::now() + budget;
        let request_seen = tokio::sync::Notify::new();
        let (result, ()) = tokio::join!(
            tokio::time::timeout_at(deadline, async {
                request_seen.notify_one();
                std::future::pending::<()>().await
            }),
            async {
                request_seen.notified().await;
                tokio::time::advance(budget).await;
            }
        );
        assert!(result.is_err());
        assert_eq!(Instant::now(), deadline);

        for (known, window, reported, observed_process, kept) in [
            (true, "window", &previous, process, true),
            (false, "window", &previous, process, false),
            (true, "new-window", &previous, process, false),
            (true, "window", &replacement, process, false),
            (
                true,
                "window",
                &previous,
                (pid, generation.checked_add(1).unwrap()),
                false,
            ),
        ] {
            sessions.clear();
            continuity.clear();
            if known {
                assert_eq!(
                    update_dedicated_session(
                        sessions.entry(target.into()),
                        "window",
                        None,
                        Ok(Some((observed_process, previous.clone()))),
                        &mut continuity,
                    ),
                    Some(previous.clone())
                );
                assert!(!continuity.contains(target));
            }
            let observed = update_dedicated_session(
                sessions.entry(target.into()),
                window,
                Some(reported),
                Err(DedicatedProbeFailure::Unavailable(None)),
                &mut continuity,
            );
            assert_eq!(observed.as_ref(), kept.then_some(&previous));
            assert_eq!(sessions.contains_key(target), kept);
            assert_eq!(continuity.contains(target), kept);
        }

        assert_eq!(
            update_dedicated_session(
                sessions.entry(target.into()),
                "window",
                Some(&previous),
                Ok(Some((process, replacement.clone()))),
                &mut continuity,
            ),
            Some(replacement)
        );
        assert!(!continuity.contains(target));
        assert_eq!(
            update_dedicated_session(
                sessions.entry(target.into()),
                "window",
                None,
                Ok(None),
                &mut continuity,
            ),
            None
        );
        assert!(sessions.is_empty());
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test]
    async fn background_claude_rebind_checks_the_owner_with_persistent_helpers() {
        const SESSION: &str = "00000000-0000-0000-0000-000000000001";
        let helpers = [
            (201, "caffeinate"),
            (202, "node"),
            (203, "rust-analyzer"),
            (204, "watchman"),
            (205, "git"),
        ];
        for (case, agents, same_generation, stopped, terminal_after, verified) in [
            (
                "helpers",
                &[(123, "claude")][..],
                true,
                false,
                "original",
                true,
            ),
            (
                "other agent",
                &[(123, "claude"), (124, "codex")],
                true,
                false,
                "original",
                false,
            ),
            (
                "missing PID",
                &[(124, "claude")],
                true,
                false,
                "original",
                false,
            ),
            (
                "duplicate PID",
                &[(123, "claude"), (123, "claude")],
                true,
                false,
                "original",
                false,
            ),
            (
                "new generation",
                &[(123, "claude")],
                false,
                false,
                "original",
                false,
            ),
            (
                "stopped job",
                &[(123, "claude")],
                true,
                true,
                "original",
                false,
            ),
            (
                "changed window",
                &[(123, "claude")],
                true,
                false,
                "replacement",
                false,
            ),
        ] {
            let directory = tempfile::tempdir_in("/tmp").unwrap();
            let socket = directory.path().join("herdr.sock");
            let listener = UnixListener::bind(&socket).unwrap();
            let mut pane = PaneObservation {
                alternate_target_id: None,
                kind: azami_plugin::worker::TargetKind::Adapter,
                target: TargetId("pane".into()),
                window_id: Some(window_identity(
                    &window_namespace(&socket).unwrap(),
                    "original",
                )),
                workspace_id: None,
                label: None,
                session: Some(SessionObservation {
                    ended_predecessor: None,
                    id: claude_binding(SESSION),
                    agent_label: Some("claude-code".into()),
                    activity: None,
                    window_rebind_verified: false,
                }),
            };
            let evidence = ClaudeEvidence {
                owner: ProcessConversation {
                    pid: 123,
                    generation: std::num::NonZeroU64::new(if same_generation { 1 } else { 2 })
                        .unwrap(),
                    session_id: SESSION.into(),
                },
                continuity_only: false,
            };
            let rows = agents
                .iter()
                .chain(&helpers)
                .map(|(pid, name)| json!({"pid":pid,"name":name}))
                .collect::<Vec<_>>();
            let mock = async {
                let mut snapshots = 0;
                loop {
                    let mut wire = accept(&listener).await;
                    let request = wire.frame().await.unwrap();
                    match request["method"].as_str().unwrap() {
                        "session.snapshot" => {
                            let terminal = if snapshots == 0 {
                                "original"
                            } else {
                                terminal_after
                            };
                            snapshots += 1;
                            reply_snapshot(
                                &mut wire,
                                &request,
                                vec![json!({"pane_id":"pane","terminal_id":terminal})],
                            )
                            .await;
                        }
                        "pane.process_info" => {
                            send(&mut wire, json!({"id":request["id"], "result":{"type":"pane_process_info","process_info":{
                                "pane_id":"pane","foreground_processes":rows
                            }}})).await;
                        }
                        other => panic!("unexpected Herdr request {other}"),
                    }
                }
            };
            let probe: ForegroundSessionProbe = if stopped {
                |_, _, _| None
            } else {
                |pid, evidence, _| {
                    let evidence = evidence?;
                    (pid == 123 && evidence.pid == pid && evidence.generation.get() == 1)
                        .then(|| evidence.session_id.clone())
                }
            };
            let check = reconcile_window_session(
                WindowRead::live(&socket),
                &mut pane,
                Some(&evidence),
                snapshot_deadline(),
                Some(probe),
            );
            let result = tokio::select! { result = check => result, () = mock => unreachable!() };
            assert_eq!(result.is_ok(), verified, "{case}: {result:?}");
            assert_eq!(
                pane.session.unwrap().window_rebind_verified,
                verified,
                "{case}"
            );
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test]
    async fn selected_claude_uses_the_qualified_foreground_without_reading_it_again() {
        let directory = tempfile::tempdir_in("/tmp").unwrap();
        let socket = directory.path().join("herdr.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        let session = "00000000-0000-0000-0000-000000000001";
        let mut pane = PaneObservation {
            alternate_target_id: None,
            kind: azami_plugin::worker::TargetKind::Adapter,
            target: TargetId("picked".into()),
            window_id: Some("window".into()),
            workspace_id: None,
            label: None,
            session: Some(SessionObservation {
                ended_predecessor: None,
                id: claude_binding(session),
                agent_label: Some("claude-code".into()),
                activity: None,
                window_rebind_verified: false,
            }),
        };
        let evidence = ClaudeEvidence {
            owner: ProcessConversation {
                pid: 123,
                generation: std::num::NonZeroU64::MIN,
                session_id: session.into(),
            },
            continuity_only: false,
        };
        let mut check = std::pin::pin!(reconcile_window_session(
            WindowRead {
                socket: &socket,
                recheck: false,
                processes: None,
            },
            &mut pane,
            Some(&evidence),
            snapshot_deadline(),
            Some(|pid, evidence, _| {
                assert_eq!(pid, 123);
                Some(evidence.unwrap().session_id.clone())
            }),
        ));
        let mut reads = 0;
        timeout(Duration::from_secs(2), async {
            loop {
                tokio::select! {
                    result = &mut check => break result.unwrap(),
                    mut wire = accept(&listener) => {
                        let request = wire.frame().await.unwrap();
                        assert_eq!(request["method"], "pane.process_info");
                        reads += 1;
                        send(&mut wire, json!({
                            "id": request["id"],
                            "result": {"type":"pane_process_info", "process_info":{
                                "pane_id":"picked",
                                "foreground_processes":[{"name":"claude", "pid":123}]
                            }}
                        })).await;
                    }
                }
            }
        })
        .await
        .expect("selected Claude proof completed");
        assert_eq!(reads, 0, "extra Herdr foreground reads after qualification");
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test]
    async fn selected_codex_window_reads_past_the_background_pane_budget() {
        const PID: u32 = i32::MAX as u32 + 1;
        const SESSION: &str = "00000000-0000-0000-0000-000000000001";
        fn probe(
            pid: u32,
            owner: Option<&ProcessConversation>,
            sweep: Option<&azami_plugin::claude_process::SweepProcessIds>,
        ) -> Option<String> {
            assert!(sweep.is_none());
            assert_eq!(pid, PID);
            assert!(owner.is_none());
            Some(SESSION.into())
        }

        let directory = tempfile::tempdir_in("/tmp").unwrap();
        let socket = directory.path().join("herdr.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        let mut panes = Panes::from([(
            "pane".into(),
            PaneObservation {
                alternate_target_id: None,
                kind: azami_plugin::worker::TargetKind::Adapter,
                target: TargetId("pane".into()),
                window_id: Some("window".into()),
                workspace_id: None,
                label: None,
                session: None,
            },
        )]);
        let mut claude = ClaudeReconciliation::default();
        let mut sessions = DedicatedSessions::default();
        let deadline = snapshot_deadline();
        let observe = verify_window_rebinds(
            WindowRead {
                socket: &socket,
                recheck: false,
                processes: None,
            },
            &mut panes,
            &mut claude,
            deadline,
            None,
            Some(probe),
            &mut sessions,
        );
        let serve =
            async {
                let mut wire = accept(&listener).await;
                let request = wire.frame().await.unwrap();
                assert_eq!(request["method"], "pane.process_info");
                tokio::time::sleep(Duration::from_millis(250)).await;
                let response = json!({
                    "id": request["id"],
                    "result":{"type":"pane_process_info", "process_info":{
                        "pane_id":"pane", "foreground_processes":[{"name":"codex", "pid":PID}]
                    }}
                });
                let _ = wire
                    .socket
                    .get_mut()
                    .write_all(format!("{response}\n").as_bytes())
                    .await;
                if let Ok(mut wire) = timeout(Duration::from_millis(100), accept(&listener)).await {
                    let request = wire.frame().await.unwrap();
                    assert_eq!(request["method"], "pane.process_info");
                    send(&mut wire, json!({
                    "id": request["id"],
                    "result":{"type":"pane_process_info", "process_info":{
                        "pane_id":"pane", "foreground_processes":[{"name":"codex", "pid":PID}]
                    }}
                })).await;
                }
            };
        timeout(Duration::from_secs(3), async {
            tokio::join!(observe, serve)
        })
        .await
        .unwrap();
        assert_eq!(
            panes["pane"]
                .session
                .as_ref()
                .map(|session| session.id.clone()),
            Some(session_binding("herdr:codex", "codex", SESSION)),
        );
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test]
    async fn observed_seat_and_native_delivery_select_the_same_foreground_conversation() {
        const PID: u32 = i32::MAX as u32 + 1;
        const FOREGROUND: &str = "00000000-0000-0000-0000-000000000001";
        fn probe(
            pid: u32,
            expected: Option<&ProcessConversation>,
            sweep: Option<&azami_plugin::claude_process::SweepProcessIds>,
        ) -> Option<String> {
            assert!(sweep.is_none());
            assert_eq!(pid, PID);
            assert!(expected.is_none());
            Some(FOREGROUND.to_owned())
        }
        let directory = tempfile::tempdir_in("/tmp").unwrap();
        let child = "00000000-0000-0000-0000-000000000002";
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
                            "pane_id":"pane", "foreground_processes":[{"name":"codex", "pid":PID}]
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
                    WindowRead::live(&socket),
                    &mut panes,
                    &mut ClaudeReconciliation::default(),
                    Instant::now() + Duration::from_secs(2),
                    None,
                    Some(probe),
                    &mut DedicatedSessions::default(),
                )
                .await;
                let observed = panes.remove(&target.0).unwrap().session.unwrap();
                assert_eq!(
                    observed.id,
                    session_binding("herdr:codex", "codex", FOREGROUND)
                );
                assert_eq!(observed.window_rebind_verified, !has_report);
                let native = native_sessions_at(&socket, &target, None, Some(probe), None)
                    .await
                    .unwrap();
                assert_eq!(native.len(), 1);
                assert_eq!(native[0].id, FOREGROUND);
                assert_eq!(native[0].binding, observed.id);
            }
        };
        tokio::select! {
            check = timeout(Duration::from_secs(3), check) => check.unwrap(),
            () = serve => unreachable!(),
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test]
    async fn native_delivery_finds_the_codex_that_follows_an_ended_claude_conversation() {
        const PID: u32 = i32::MAX as u32 + 1;
        const FOREGROUND: &str = "00000000-0000-0000-0000-000000000001";
        let directory = tempfile::tempdir_in("/tmp").unwrap();
        let socket = directory.path().join("herdr.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        let window = window_identity(&window_namespace(&socket).unwrap(), "terminal");
        let launch = codex_launch_directory(&window).unwrap();
        let target = TargetId("pane".into());
        let endpoint = azami_plugin::worker::NativeSocket {
            path: launch.join("app.sock"),
            process_id: std::process::id(),
            process_generation: NonZeroU64::MIN,
            #[cfg(target_os = "macos")]
            identity: NativeSessionIdentity {
                target: target.clone(),
                binding: SessionId(String::new()),
                agent_label: "codex".into(),
                id: String::new(),
            },
        };
        let serve = async {
            loop {
                let mut wire = accept(&listener).await;
                let request = wire.frame().await.unwrap();
                match request["method"].as_str() {
                    // Herdr keeps the ended Claude Code until the new agent reports itself.
                    Some("session.snapshot") => reply_snapshot(
                        &mut wire,
                        &request,
                        vec![json!({
                            "pane_id":"pane", "terminal_id":"terminal",
                            "agent_session":{"agent":"claude", "source":"herdr:claude", "kind":"id", "value":"ended"}
                        })],
                    ).await,
                    Some("pane.process_info") => send(&mut wire, json!({
                        "id": request["id"],
                        "result": {"type":"pane_process_info", "process_info":{
                            "pane_id":"pane", "foreground_processes":[{"name":"codex", "pid":PID}]
                        }}
                    })).await,
                    _ => panic!("unexpected request: {request}"),
                }
            }
        };
        let check = async {
            for dedicated in [false, true] {
                if dedicated {
                    std::fs::create_dir(&launch).unwrap();
                }
                let found = native_sessions_at(
                    &socket,
                    &target,
                    Some(|_, _| Box::pin(async { Some(FOREGROUND.to_owned()) })),
                    // A dedicated launch answers only through its own App Server.
                    Some(if dedicated {
                        |_, _, _| None
                    } else {
                        |_, _, _| Some(FOREGROUND.to_owned())
                    }),
                    Some(|read| {
                        Box::pin(async move {
                            read().await?;
                            Err(NativeRouteRejection::ForegroundIdentityMismatch)
                        })
                    }),
                );
                let found = DEDICATED_TEST_DISCOVERY
                    .scope(
                        std::cell::RefCell::new(VecDeque::from([
                            Some((endpoint.clone(), None)),
                            Some((endpoint.clone(), None)),
                        ])),
                        found,
                    )
                    .await
                    .unwrap();
                let _ = std::fs::remove_dir(&launch);
                assert_eq!(
                    found.iter().map(|found| &found.binding).collect::<Vec<_>>(),
                    [&session_binding("herdr:codex", "codex", FOREGROUND)],
                    "dedicated={dedicated}"
                );
            }
        };
        tokio::select! {
            check = timeout(Duration::from_secs(3), check) => check.unwrap(),
            () = serve => unreachable!(),
        }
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
    async fn closed_subscription_requires_a_new_snapshot_for_eight_codex_windows() {
        let directory = tempfile::tempdir_in("/tmp").unwrap();
        let socket = Arc::new(directory.path().join("herdr.sock"));
        let listener = UnixListener::bind(socket.as_ref()).unwrap();
        let panes: Vec<_> = (0..8)
            .map(|index| {
                let id = format!("codex-{index}");
                json!({
                    "pane_id": id, "terminal_id": id, "agent": "codex",
                    "agent_session": {
                        "agent": "codex", "source": "herdr:codex", "kind": "id", "value": id
                    }
                })
            })
            .collect();
        let server = async {
            let source = accept_subscription(&listener).await;
            serve_panes(&listener, panes).await;
            source
        };
        let (observed, source) = tokio::join!(observe(Arc::clone(&socket)), server);
        let mut observed = observed.unwrap();
        assert_eq!(observed.initial.panes.len(), 8);
        drop(source);
        assert_eq!(
            observed.updates.next().await,
            Err(ContinuityLost::Disconnected)
        );
        let fresh = async {
            let source = accept_subscription(&listener).await;
            serve_panes(&listener, Vec::new()).await;
            source
        };
        let (resubscribed, _source) = tokio::join!(observe(socket), fresh);
        assert!(resubscribed.unwrap().initial.panes.is_empty());
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test(start_paused = true)]
    async fn quiet_snapshot_timeout_does_not_report_eight_codex_windows_missing() {
        let directory = tempfile::tempdir_in("/tmp").unwrap();
        let socket = Arc::new(directory.path().join("herdr.sock"));
        let listener = UnixListener::bind(socket.as_ref()).unwrap();
        let panes: Vec<_> = (0..8)
            .map(|index| {
                let id = format!("codex-{index}");
                json!({
                    "pane_id": id, "terminal_id": id, "agent": "codex", "agent_status": "working",
                    "agent_session": {
                        "agent": "codex", "source": "herdr:codex", "kind": "id", "value": id
                    }
                })
            })
            .collect();
        let server = tokio::spawn(async move {
            let _subscription = accept_subscription(&listener).await;
            let (mut initial, request) = accept_snapshot(&listener).await;
            reply_snapshot(&mut initial, &request, panes.clone()).await;
            let (_slow, _) = accept_snapshot(&listener).await;
            let (mut next, request) = accept_snapshot(&listener).await;
            reply_snapshot(&mut next, &request, panes[..7].to_vec()).await;
            std::future::pending::<()>().await;
        });
        let mut observation = super::subscribe(
            socket,
            Arc::default(),
            (None, None, None, None, None),
            None,
            WindowHistory::default(),
        )
        .await
        .unwrap();
        assert_eq!(observation.current.len(), 8);
        let mut removed = Vec::new();
        let mut unconfirmed = BTreeSet::new();
        loop {
            match observation.next().await.unwrap() {
                ObservationChange::PaneRemoved(target) => removed.push(target.0),
                ObservationChange::PaneUpdated(pane)
                    if pane.window_id.is_none() && pane.session.is_none() =>
                {
                    assert_eq!(pane.kind, azami_plugin::worker::TargetKind::Adapter);
                    assert!(observation.owned_launch(&pane.target).is_none());
                    assert!(unconfirmed.insert(pane.target.0));
                }
                change => panic!("unexpected timeout update: {change:?}"),
            }
            if !observation.refresh_has_pending_changes() {
                break;
            }
        }
        assert!(
            removed.is_empty(),
            "a silent Snapshot reported these windows removed: {removed:?}"
        );
        assert_eq!(unconfirmed.len(), 8);
        assert!(observation.window_layout_changed());

        let mut restored = BTreeSet::new();
        loop {
            match observation.next().await.unwrap() {
                ObservationChange::PaneRemoved(target) => removed.push(target.0),
                ObservationChange::PaneUpdated(pane) => {
                    assert!(pane.window_id.is_some() && pane.session.is_some());
                    assert!(restored.insert(pane.target.0));
                }
                change => panic!("unexpected recovered update: {change:?}"),
            }
            if !observation.refresh_has_pending_changes() {
                break;
            }
        }
        assert_eq!(removed, ["codex-7"]);
        assert_eq!(restored.len(), 7);
        server.abort();
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn assert_unconfirmed_target_cannot_receive_input_or_a_seat(
        pane: &PaneObservation,
        updates: &dyn ObservationUpdates,
    ) {
        assert!(
            pane.session.is_none() && updates.owned_launch(&pane.target).is_none(),
            "ordinary input requires verified session or launch evidence",
        );
        assert_eq!(
            pane.kind,
            azami_plugin::worker::TargetKind::Adapter,
            "an unconfirmed target cannot advertise window-only seating",
        );
        assert!(
            pane.window_id.is_none() && pane.alternate_target_id.is_none(),
            "FIRST_INPUT requires a verified window identity",
        );
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test(start_paused = true)]
    async fn quiet_snapshot_timeouts_keep_verified_conversations_on_the_same_subscription() {
        use azami_plugin::worker::{OwnedLaunch, OwnedLaunchProvider, PaneQualification};

        struct Qualifier;
        impl PaneQualifier for Qualifier {
            fn reconcile<'a>(
                &'a mut self,
                panes: &'a mut Panes,
                _: &'a Panes,
                _: std::time::Instant,
            ) -> HostFuture<'a, BTreeMap<String, PaneQualification>> {
                Box::pin(async move {
                    panes
                        .values()
                        .filter(|pane| {
                            pane.session
                                .as_ref()
                                .is_some_and(|session| parse_claude_binding(&session.id).is_some())
                        })
                        .map(|pane| {
                            (
                                pane.target.0.clone(),
                                PaneQualification {
                                    process: (1, NonZeroU64::MIN),
                                    continuity_only: false,
                                },
                            )
                        })
                        .collect()
                })
            }

            fn changed(&self) -> HostFuture<'_, ()> {
                Box::pin(std::future::pending())
            }
        }

        for slow_replies in [1, 2, 44, 88] {
            let directory = tempfile::tempdir_in("/tmp").unwrap();
            let socket = Arc::new(directory.path().join("herdr.sock"));
            let listener = UnixListener::bind(socket.as_ref()).unwrap();
            let pane = |id, session: Value| {
                json!({
                    "pane_id": id, "terminal_id": id, "agent_session": session,
                })
            };
            let claude =
                |id| json!({"agent":"claude", "source":"herdr:claude", "kind":"id", "value":id});
            let mut panes = vec![
                pane("claude", claude("claude-thread")),
                pane("owned", Value::Null),
                pane("unattached", Value::Null),
                pane(
                    "stock",
                    json!({"agent":"codex", "source":"herdr:codex", "kind":"id", "value":"stock-thread"}),
                ),
            ];
            panes[0]["agent"] = json!("codex");
            let (_owner, owned) = tokio::sync::watch::channel(BTreeMap::from([(
                "owned".into(),
                OwnedLaunch {
                    provider: OwnedLaunchProvider::Codex,
                    id: [1; 16],
                    connection_generation: "fixture-generation".into(),
                    task_delivery_supported: true,
                    message_delivery_supported: true,
                    ended_launch_id: None,
                },
            )]));
            let (finish, finished) = tokio::sync::oneshot::channel();
            let server = tokio::spawn(async move {
                let _subscription = accept_subscription(&listener).await;
                let (mut initial, request) = accept_snapshot(&listener).await;
                reply_snapshot(&mut initial, &request, panes.clone()).await;
                let started = Instant::now();
                for index in 0..slow_replies {
                    let (mut delayed, request) = accept_snapshot(&listener).await;
                    if index == 0 {
                        panes[2] = pane("unattached", claude("new-thread"));
                        if slow_replies == 2 {
                            panes[0] = pane("claude", claude("different-thread"));
                        } else if slow_replies == 1 {
                            panes.remove(0);
                        }
                    }
                    let payload = json!({
                        "id": request["id"], "result": {"type":"session_snapshot", "snapshot":{"panes":panes}}
                    });
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(2_050)).await;
                        let _ = delayed
                            .socket
                            .get_mut()
                            .write_all(format!("{payload}\n").as_bytes())
                            .await;
                    });
                }
                let (mut recovered, request) = accept_snapshot(&listener).await;
                reply_snapshot(&mut recovered, &request, panes).await;
                finish.send(started.elapsed()).unwrap();
                std::future::pending::<()>().await;
            });
            let mut subscription = super::subscribe(
                socket,
                Arc::default(),
                (Some(Box::new(Qualifier)), Some(owned), None, None, None),
                None,
                WindowHistory::default(),
            )
            .await
            .unwrap();
            let old_session = subscription
                .current
                .get_mut("claude")
                .unwrap()
                .session
                .as_mut()
                .unwrap();
            old_session.window_rebind_verified = true;
            old_session.ended_predecessor = Some(Box::new(EndedWindow {
                destination_alias: None,
                pane_id: "old-pane".into(),
                session_id: old_session.id.0.clone(),
                window_id: "old-window".into(),
            }));
            let mut subscription = subscription.into_subscription();
            assert_eq!(subscription.initial.panes.len(), 4);
            let updates = &mut subscription.updates;
            let mut unconfirmed = BTreeSet::new();
            let mut held = None;
            let mut withdrawn = None;
            loop {
                match updates.next().await.unwrap() {
                    ObservationChange::PaneUpdated(pane) if pane.window_id.is_none() => {
                        assert_unconfirmed_target_cannot_receive_input_or_a_seat(
                            &pane,
                            updates.as_ref(),
                        );
                        assert!(unconfirmed.insert(pane.target.0));
                        withdrawn.get_or_insert_with(Instant::now);
                    }
                    ObservationChange::PaneUpdated(pane) => assert!(held.replace(pane).is_none()),
                    change => panic!("unexpected timeout update: {change:?}"),
                }
                if !updates.refresh_has_pending_changes() {
                    break;
                }
            }
            let held = held.expect("the first quiet timeout must downgrade the old Claude row");
            assert_eq!(
                unconfirmed,
                ["owned".into(), "stock".into(), "unattached".into()].into()
            );
            assert_eq!(held.target.0, "claude");
            assert_eq!(held.kind, azami_plugin::worker::TargetKind::Adapter);
            let held_session = held.session.as_ref().unwrap();
            assert_eq!(
                parse_claude_binding(&held_session.id).unwrap(),
                "claude-thread"
            );
            assert!(!held_session.window_rebind_verified);
            assert!(held_session.ended_predecessor.is_none());
            assert!(updates.continuity_only(&held.target));
            assert!(updates.qualified_foreground_process(&held.target).is_some());
            assert_eq!(
                updates.foreground_claude_conversation(&TargetId("claude".into())),
                Some("claude-thread")
            );
            if slow_replies == 88 {
                assert_eq!(updates.next().await, Err(ContinuityLost::Gap));
                assert_eq!(withdrawn.unwrap().elapsed(), Duration::from_secs(600));
                server.abort();
                continue;
            }
            let mut recovered = BTreeSet::new();
            loop {
                match updates.next().await.unwrap() {
                    ObservationChange::PaneRemoved(target) => {
                        assert_eq!(slow_replies, 1);
                        assert_eq!(target.0, "claude");
                        assert!(recovered.insert(target.0));
                    }
                    ObservationChange::PaneUpdated(pane) => {
                        match pane.target.0.as_str() {
                            "claude" => {
                                assert_ne!(slow_replies, 1);
                                let expected = if slow_replies == 2 {
                                    "different-thread"
                                } else {
                                    "claude-thread"
                                };
                                assert!(!updates.continuity_only(&pane.target));
                                assert_eq!(
                                    updates.foreground_claude_conversation(&pane.target),
                                    Some(expected)
                                );
                            }
                            "owned" => assert!(updates.owned_launch(&pane.target).is_some()),
                            _ => assert!(pane.session.is_some()),
                        }
                        assert!(recovered.insert(pane.target.0));
                    }
                    change => panic!("unexpected recovery update: {change:?}"),
                }
                if !updates.refresh_has_pending_changes() {
                    break;
                }
            }
            assert_eq!(
                recovered,
                [
                    "claude".into(),
                    "owned".into(),
                    "stock".into(),
                    "unattached".into()
                ]
                .into()
            );
            if slow_replies == 44 {
                assert!(finished.await.unwrap() >= Duration::from_secs(5 * 60));
            }
            server.abort();
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test(start_paused = true)]
    async fn quiet_snapshot_timeouts_keep_only_live_managed_codex_proof() {
        let directory = tempfile::tempdir_in("/tmp").unwrap();
        let socket = Arc::new(directory.path().join("herdr.sock"));
        let listener = UnixListener::bind(socket.as_ref()).unwrap();
        let child = || {
            tokio::process::Command::new("/bin/cat")
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::null())
                .kill_on_drop(true)
                .spawn()
                .unwrap()
        };
        let mut app = child();
        let pid = app.id().unwrap();
        let process = (pid, process_info(pid).unwrap().generation);
        let ids = [
            "managed",
            "stock",
            "old-process",
            "other-window",
            "other-session",
        ];
        let panes = ids
            .map(|id| {
                json!({
                    "pane_id": id, "terminal_id": id, "agent": "codex",
                    "agent_session": {
                        "agent": "codex", "source": "herdr:codex", "kind": "id", "value": id
                    }
                })
            })
            .to_vec();
        let server = tokio::spawn(async move {
            let _subscription = accept_subscription(&listener).await;
            let (mut initial, request) = accept_snapshot(&listener).await;
            reply_snapshot(&mut initial, &request, panes.clone()).await;
            let (slow, _) = accept_snapshot(&listener).await;
            let (retry, _) = accept_snapshot(&listener).await;
            let (mut recovered, request) = accept_snapshot(&listener).await;
            reply_snapshot(&mut recovered, &request, panes).await;
            drop((slow, retry));
            std::future::pending::<()>().await;
        });
        let mut observation = super::subscribe(
            socket,
            Arc::default(),
            (None, None, None, None, None),
            None,
            WindowHistory::default(),
        )
        .await
        .unwrap();
        for id in ids.into_iter().filter(|id| *id != "stock") {
            let pane = observation.current.get(id).unwrap();
            let mut entry = DedicatedCodexSession {
                window: pane.window_id.clone().unwrap(),
                id: pane.session.as_ref().unwrap().id.clone(),
                process,
            };
            match id {
                "old-process" => entry.process.1 = NonZeroU64::MIN,
                "other-window" => entry.window.clear(),
                "other-session" => entry.id = session_binding("herdr:codex", "codex", "another"),
                _ => {}
            }
            observation
                .dedicated_codex
                .sessions
                .insert(id.into(), entry);
        }
        let mut unconfirmed = BTreeSet::new();
        let mut held = None;
        for _ in ids {
            let Ok(ObservationChange::PaneUpdated(pane)) = observation.next().await else {
                panic!("expected a held or unconfirmed pane");
            };
            if pane.window_id.is_none() {
                assert_unconfirmed_target_cannot_receive_input_or_a_seat(&pane, &observation);
                assert!(unconfirmed.insert(pane.target.0));
            } else {
                assert!(held.replace(pane).is_none());
            }
        }
        assert_eq!(
            unconfirmed,
            ["old-process", "other-session", "other-window", "stock"]
                .map(str::to_owned)
                .into(),
        );
        let held = held.expect("managed Codex must retain continuity while live");
        assert_eq!(held.target.0, "managed");
        assert_eq!(held.kind, azami_plugin::worker::TargetKind::Adapter);
        assert_eq!(
            held.session.as_ref().unwrap().id,
            session_binding("herdr:codex", "codex", "managed")
        );
        assert!(observation.continuity_only(&held.target));

        // Finish the real process exit before starting another paused-clock timeout.
        app.kill().await.unwrap();
        let Ok(ObservationChange::PaneUpdated(expired)) = observation.next().await else {
            panic!("the ended process must lose its continuity");
        };
        assert_eq!(expired.target, held.target);
        assert_unconfirmed_target_cannot_receive_input_or_a_seat(&expired, &observation);
        assert!(!observation.continuity_only(&held.target));
        let Ok(ObservationChange::PaneUpdated(restored)) = observation.next().await else {
            panic!("expected refreshed managed Codex address");
        };
        assert_eq!(restored.target, held.target);
        assert!(!observation.continuity_only(&restored.target));
        server.abort();
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test(start_paused = true)]
    async fn snapshot_timeout_respects_lifecycle_events_and_disconnect() {
        for (event, split) in [
            (Some("pane_closed"), false),
            (Some("pane_updated"), false),
            (Some("pane_updated"), true),
            (None, false),
        ] {
            let directory = tempfile::tempdir_in("/tmp").unwrap();
            let path = Arc::new(directory.path().join("herdr.sock"));
            let listener = UnixListener::bind(path.as_ref()).unwrap();
            let (mut observed, mut subscription) =
                observe_fixture(path, &listener, "initial").await;
            let server = async {
                let (_snapshot, _) = accept_snapshot(&listener).await;
                if let Some(event) = event {
                    let frame = format!(
                        "{}\n",
                        json!({"event": event, "data": {"pane_id": "w1:p1"}})
                    );
                    let stream = subscription.socket.get_mut();
                    if split {
                        stream.write_all(&frame.as_bytes()[..10]).await.unwrap();
                        tokio::time::sleep(Duration::from_millis(2_050)).await;
                        stream.write_all(&frame.as_bytes()[10..]).await.unwrap();
                    } else {
                        stream.write_all(frame.as_bytes()).await.unwrap();
                        tokio::time::sleep(Duration::from_millis(2_050)).await;
                    }
                }
                drop(subscription);
            };
            let checks = async {
                let expected = if event.is_some() {
                    ContinuityLost::Gap
                } else {
                    ContinuityLost::Disconnected
                };
                assert_eq!(observed.updates.next().await, Err(expected));
            };
            timeout(Duration::from_secs(12), async {
                tokio::join!(server, checks)
            })
            .await
            .unwrap();
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test(start_paused = true)]
    async fn stale_first_input_coalesces_into_one_immediate_observation() {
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
                        host.submit_first_input(
                            &pane.target,
                            pane.window_id.as_deref().unwrap(),
                            "First Task.",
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
    async fn codex_conversation_publication_waits_for_event_or_quiet_refresh() {
        for with_event in [false, true] {
            let directory = tempfile::tempdir_in("/tmp").unwrap();
            let path = Arc::new(directory.path().join("herdr.sock"));
            let listener = UnixListener::bind(path.as_ref()).unwrap();
            let (mut observation, mut host) =
                observe_fixture(path, &listener, "new conversation").await;
            let pane = &observation.initial.panes[0];
            assert!(pane.session.is_none());
            let target = pane.target.clone();
            let start = Instant::now();
            let (ready, published) = tokio::sync::oneshot::channel();
            let provider = async {
                ready.send(()).unwrap();
                if with_event {
                    send(
                        &mut host,
                        json!({"event":"pane_agent_detected","data":{"pane_id":"w1:p1"}}),
                    )
                    .await;
                }
                let (mut wire, request) = accept_snapshot(&listener).await;
                let elapsed = start.elapsed();
                reply_snapshot(
                    &mut wire,
                    &request,
                    vec![json!({
                        "pane_id": "w1:p1",
                        "label": "new conversation",
                        "agent_session": {
                            "kind": "id", "source": "herdr:codex",
                            "agent": "codex", "value": "session"
                        }
                    })],
                )
                .await;
                elapsed
            };
            let worker = async {
                published.await.unwrap();
                observation.updates.next().await.unwrap()
            };
            let (change, elapsed) = tokio::join!(worker, provider);
            let ObservationChange::PaneUpdated(pane) = change else {
                panic!("expected the first conversation on the same target");
            };
            assert_eq!(pane.target, target);
            assert_eq!(
                pane.session.unwrap().id,
                session_binding("herdr:codex", "codex", "session")
            );
            println!(
                "lifecycle_event={with_event} virtual_ms={}",
                elapsed.as_millis()
            );
            if with_event {
                assert!(elapsed < QUIET_RECONCILIATION_INTERVAL);
            } else {
                assert_eq!(elapsed, QUIET_RECONCILIATION_INTERVAL);
            }
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test(start_paused = true)]
    async fn dedicated_empty_reply_clears_the_session_and_watches_for_thread_started() {
        let pid = std::process::id();
        let (generation, _) = process_stamp(pid, worker_effective_uid().unwrap()).unwrap();
        let process = (pid, generation);
        let previous = session_binding("herdr:codex", "codex", "previous");
        let next = session_binding("herdr:codex", "codex", "next");
        let mut sessions = DedicatedSessions::default();
        let mut continuity = BTreeSet::new();
        assert_eq!(
            sessions.observe_probe(
                "pane",
                "window",
                None,
                Ok(Some((process, previous.clone()))),
                None,
                &mut continuity,
            ),
            Some(previous),
        );

        // The initialized App Server returned an empty list and supplied its
        // thread/started watch. Neither the window nor the process changed.
        let (thread_started, readiness) = tokio::sync::oneshot::channel();
        assert_eq!(
            sessions.observe_probe(
                "pane",
                "window",
                None,
                Ok(None),
                Some((process, Box::pin(async { readiness.await.ok() }))),
                &mut continuity,
            ),
            None,
        );
        assert!(!sessions.sessions.contains_key("pane"));
        assert!(!continuity.contains("pane"));
        assert!(!sessions.needs_watch("pane", process));

        thread_started.send(()).unwrap();
        timeout(Duration::from_secs(1), sessions.ready())
            .await
            .unwrap();
        assert_eq!(
            sessions.observe_probe(
                "pane",
                "window",
                None,
                Ok(Some((process, next.clone()))),
                None,
                &mut continuity,
            ),
            Some(next),
        );
        assert!(sessions.waits.is_empty());
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test]
    async fn a_recorded_seat_follows_its_conversation_through_later_subscriptions() {
        use azami_plugin::worker::{
            NativeSocket, RecordedProcess, RecordedWindow, TerminalHost as _,
        };
        let directory = tempfile::tempdir_in("/tmp").unwrap();
        let socket = directory.path().join("herdr.sock");
        let host = crate::worker::HerdrWorkerProvider::new(socket.clone())
            .host(None)
            .unwrap()
            .with_session_probes(
                |_, _| Box::pin(async { Some("original".into()) }),
                |_, _, _| None,
                |_| Box::pin(async { Err(NativeRouteRejection::ForegroundIdentityMismatch) }),
            );
        let conversation = session_binding("herdr:codex", "codex", "original");
        host.seed_recorded_windows(vec![RecordedWindow {
            window: EndedWindow {
                destination_alias: None,
                pane_id: "A".into(),
                session_id: conversation.0.clone(),
                window_id: "closed".into(),
            },
            process: RecordedProcess::Ended,
            conversation: None,
        }]);
        // The seat has not moved yet while the host is unreachable.
        assert!(host.observe_qualified(None).await.is_err());

        let listener = UnixListener::bind(&socket).unwrap();
        let namespace = window_namespace(&socket).unwrap();
        let windows = ["first", "restarted"].map(|name| window_identity(&namespace, name));
        let launches = windows.map(|window| codex_launch_directory(&window).unwrap());
        for launch in &launches {
            std::fs::create_dir(launch).unwrap();
        }
        let uid = worker_effective_uid().unwrap();
        let mut agent = std::process::Command::new("/bin/sleep")
            .arg("60")
            .spawn()
            .unwrap();
        let launched = |pid: u32| {
            let process = (pid, process_stamp(pid, uid).unwrap().0);
            let endpoint = NativeSocket {
                path: "B".into(),
                process_id: process.0,
                process_generation: process.1,
                #[cfg(target_os = "macos")]
                identity: NativeSessionIdentity {
                    target: TargetId("B".into()),
                    binding: conversation.clone(),
                    agent_label: "codex".into(),
                    id: "original".into(),
                },
            };
            let resume = Some("original".into());
            Some((endpoint, Some(ManagedForeground { process, resume })))
        };
        let panes = std::cell::RefCell::new(Vec::new());
        let serve = async {
            let mut subscriptions = Vec::new();
            loop {
                let mut wire = accept(&listener).await;
                let request = wire.frame().await.unwrap();
                if request["method"] == "events.subscribe" {
                    let reply = json!({
                        "id": request["id"], "result": {"type": "subscription_started"}
                    });
                    send(&mut wire, reply).await;
                    subscriptions.push(wire);
                } else {
                    let panes = panes.borrow().clone();
                    reply_snapshot(&mut wire, &request, panes).await;
                }
            }
        };
        let observe = async |terminal: Option<&str>, pid: u32| {
            *panes.borrow_mut() = terminal
                .map(|terminal| json!({"pane_id": "B", "terminal_id": terminal}))
                .into_iter()
                .collect();
            let replies = (0..4).map(|_| launched(pid)).collect();
            let mut observed = DEDICATED_TEST_DISCOVERY
                .scope(
                    std::cell::RefCell::new(replies),
                    host.observe_qualified(None),
                )
                .await
                .unwrap();
            let session = observed.initial.panes.pop()?.session.unwrap();
            assert_eq!(session.id, conversation);
            session.ended_predecessor.map(|old| old.window_id)
        };
        let checks = async {
            let pid = agent.id();
            // Every Server reconnect subscribes again, even before the conversation returns.
            assert_eq!(observe(None, pid).await, None);
            assert_eq!(observe(Some("first"), pid).await.as_deref(), Some("closed"));
            // The first report can be lost with its Server, so it must be made again.
            assert_eq!(observe(Some("first"), pid).await.as_deref(), Some("closed"));
            // A host restart ends the agent and renames the window that holds the seat.
            agent.kill().unwrap();
            agent.wait().unwrap();
            assert_eq!(observe(Some("restarted"), std::process::id()).await, None);
        };
        tokio::select! {
            () = checks => {},
            () = serve => unreachable!(),
        }
        for launch in &launches {
            std::fs::remove_dir(launch).unwrap();
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test]
    async fn codex_wait_releases_the_previous_app_server_in_the_same_window() {
        use tokio::io::AsyncReadExt as _;

        let mut sessions = DedicatedSessions::default();
        let old = (1, NonZeroU64::MIN);
        let new = (1, NonZeroU64::new(2).unwrap());
        let (connection, mut old_peer) = tokio::net::UnixStream::pair().unwrap();
        sessions.waits.insert(
            "pane".into(),
            (
                "window".into(),
                old,
                Box::pin(async move {
                    let mut connection = connection;
                    let _ = connection.read_u8().await;
                    None
                }),
            ),
        );
        assert!(!sessions.needs_watch("pane", old));
        assert!(
            sessions.needs_watch("pane", new),
            "the old connection blocked the new watch"
        );
        assert_eq!(
            timeout(Duration::from_secs(1), old_peer.read(&mut [0]))
                .await
                .unwrap()
                .unwrap(),
            0
        );
        let (started, ready) = tokio::sync::oneshot::channel();
        sessions.waits.insert(
            "pane".into(),
            ("window".into(), new, Box::pin(async { ready.await.ok() })),
        );
        started.send(()).unwrap();
        timeout(Duration::from_secs(1), sessions.ready())
            .await
            .unwrap();
        assert!(sessions.waits.is_empty());
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test(start_paused = true)]
    async fn codex_readiness_uses_the_existing_observation_refresh() {
        let directory = tempfile::tempdir_in("/tmp").unwrap();
        let path = Arc::new(directory.path().join("herdr.sock"));
        let listener = UnixListener::bind(path.as_ref()).unwrap();
        let (updates, _host) = timeout(Duration::from_secs(3), async {
            tokio::join!(
                super::subscribe(
                    path,
                    Arc::default(),
                    (None, None, None, None, None),
                    None,
                    WindowHistory::default()
                ),
                async {
                    let host = accept_subscription(&listener).await;
                    let (mut wire, request) = accept_snapshot(&listener).await;
                    reply_snapshot(
                        &mut wire,
                        &request,
                        vec![json!({"pane_id":"w1:p1", "label":"Codex"})],
                    )
                    .await;
                    host
                }
            )
        })
        .await
        .expect("initial observation");
        let mut updates = updates.unwrap();
        assert!(updates.current["w1:p1"].session.is_none());
        let (started, ready) = tokio::sync::oneshot::channel();
        updates.dedicated_codex.waits.insert(
            "w1:p1".into(),
            (
                "window".into(),
                (1, NonZeroU64::MIN),
                Box::pin(async { ready.await.ok() }),
            ),
        );
        let start = Instant::now();
        let (change, requested) = timeout(Duration::from_secs(6), async {
            tokio::join!(updates.next(), async {
                started.send(()).unwrap();
                let (mut wire, request) = accept_snapshot(&listener).await;
                let requested = Instant::now();
                reply_snapshot(
                    &mut wire,
                    &request,
                    vec![json!({"pane_id":"w1:p1", "label":"Codex", "agent_session":{
                        "kind":"id", "source":"herdr:codex", "agent":"codex", "value":"session"
                    }})],
                )
                .await;
                requested
            })
        })
        .await
        .expect("observation refresh");
        assert_eq!(requested, start);
        let ObservationChange::PaneUpdated(pane) = change.unwrap() else {
            panic!("expected the original pane");
        };
        assert_eq!(
            pane.session.unwrap().id,
            session_binding("herdr:codex", "codex", "session")
        );
        assert!(updates.dedicated_codex.waits.is_empty());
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

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test]
    async fn picker_confirmation_checks_only_selected_pane_events() {
        use azami_plugin::worker::PaneQualification;
        use std::sync::atomic::{AtomicBool, Ordering};
        use tokio::sync::Notify;

        struct HeldProof {
            requested: Arc<Notify>,
            reply: Arc<Notify>,
            foreground_changed: Arc<AtomicBool>,
        }

        impl PaneQualifier for HeldProof {
            fn reconcile<'a>(
                &'a mut self,
                panes: &'a mut Panes,
                _previous: &'a Panes,
                _deadline: std::time::Instant,
            ) -> HostFuture<'a, BTreeMap<String, PaneQualification>> {
                Box::pin(async {
                    assert_eq!(
                        panes.keys().map(String::as_str).collect::<Vec<_>>(),
                        ["picked"]
                    );
                    self.requested.notify_one();
                    self.reply.notified().await;
                    if self.foreground_changed.load(Ordering::Relaxed) {
                        panes.get_mut("picked").unwrap().session = None;
                    }
                    BTreeMap::new()
                })
            }

            fn changed(&self) -> HostFuture<'_, ()> {
                Box::pin(std::future::pending())
            }
        }

        let selected = json!({
            "pane_id": "picked",
            "terminal_id": "selected-terminal",
            "workspace_id": "workspace",
            "tab_id": "tab",
            "focused": true,
            "label": "selected",
            "agent": "codex",
            "agent_status": "idle",
            "revision": 1,
            "agent_session": {
                "source": "herdr:codex",
                "agent": "codex",
                "kind": "id",
                "value": "selected-session",
            },
        });
        let updated = |pane| {
            json!({
                "event": "pane_updated",
                "data": {"type": "pane_updated", "pane": pane},
            })
        };
        let mut replacement = selected.clone();
        replacement["terminal_id"] = json!("other-terminal");
        let mut switched = selected.clone();
        switched["agent_session"]["value"] = json!("other-session");
        for (event, expected, foreground_changes) in [
            (
                Some(json!({"event":"pane_updated","data":{"pane":{"pane_id":"other"}}})),
                Some(1),
                false,
            ),
            (
                Some(
                    json!({"event":"pane_moved","data":{"previous_pane_id":"other","pane":{"pane_id":"moved"}}}),
                ),
                Some(1),
                false,
            ),
            (
                Some(json!({"event":"pane_agent_detected","data":{"pane_id":"other"}})),
                Some(1),
                false,
            ),
            (
                Some(json!({"event":"pane_updated","data":{"pane":{"pane_id":"picked"}}})),
                Some(1),
                false,
            ),
            (
                Some(
                    json!({"event":"pane_moved","data":{"previous_pane_id":"picked","pane":{"pane_id":"moved"}}}),
                ),
                Some(0),
                false,
            ),
            (
                Some(
                    json!({"event":"pane_moved","data":{"previous_pane_id":"other","pane":{"pane_id":"picked"}}}),
                ),
                Some(0),
                false,
            ),
            (
                Some(json!({"event":"pane_closed","data":{"pane_id":"picked"}})),
                Some(0),
                false,
            ),
            (
                Some(json!({"id":SUBSCRIPTION_ID,"error":{"code":"events_lost"}})),
                None,
                false,
            ),
            (
                Some(json!({"event":"pane_moved","data":{"pane":{"pane_id":"other"}}})),
                None,
                false,
            ),
            (Some(updated(replacement)), Some(1), false),
            (Some(updated(switched)), Some(1), false),
            (Some(updated(selected.clone())), Some(1), true),
            (Some(updated(selected.clone())), Some(1), false),
            // A held second qualification must still expire.
            (Some(updated(selected.clone())), Some(0), false),
            (None, None, false),
        ] {
            let directory = tempfile::tempdir_in("/tmp").unwrap();
            let path = directory.path().join("herdr.sock");
            let listener = UnixListener::bind(&path).unwrap();
            let requested = Arc::new(Notify::new());
            let reply = Arc::new(Notify::new());
            let foreground_changed = Arc::new(AtomicBool::new(false));
            let fresh = event
                .as_ref()
                .filter(|event| {
                    event["event"] == "pane_updated" && event["data"]["pane"]["pane_id"] == "picked"
                })
                .map(|event| {
                    let pane = &event["data"]["pane"];
                    if pane.get("terminal_id").is_some() {
                        pane.clone()
                    } else {
                        selected.clone()
                    }
                });
            let qualification = Box::new(HeldProof {
                requested: requested.clone(),
                reply: reply.clone(),
                foreground_changed: foreground_changed.clone(),
            });
            let fixture = async {
                let mut host = accept_subscription(&listener).await;
                let (mut snapshot, request) = accept_snapshot(&listener).await;
                reply_snapshot(
                    &mut snapshot,
                    &request,
                    vec![
                        selected.clone(),
                        json!({"pane_id":"other","terminal_id":"unselected-terminal"}),
                    ],
                )
                .await;
                requested.notified().await;
                let host = if let Some(event) = &event {
                    send(&mut host, event.clone()).await;
                    Some(host)
                } else {
                    drop(host);
                    None
                };
                if let Some(fresh) = &fresh {
                    // The original proof remains held until a second snapshot is requested.
                    let (mut snapshot, request) = accept_snapshot(&listener).await;
                    foreground_changed.store(foreground_changes, Ordering::Relaxed);
                    reply_snapshot(&mut snapshot, &request, vec![fresh.clone()]).await;
                    requested.notified().await;
                }
                if expected == Some(1) {
                    reply.notify_one();
                }
                host
            };
            let (observed, _host) = timeout(Duration::from_secs(3), async {
                tokio::join!(
                    observe_selection(&path, vec!["picked".into()], qualification, None, None),
                    fixture
                )
            })
            .await
            .unwrap();
            let observed = observed.ok();
            assert_eq!(observed.as_ref().map(Vec::len), expected, "{event:?}");
            if let Some(fresh) = fresh.filter(|_| expected == Some(1)) {
                let new = &observed.as_ref().unwrap()[0];
                let expected =
                    Pane::into_observation(serde_json::from_value(fresh).unwrap()).unwrap();
                let expected_window = expected
                    .window_id
                    .as_deref()
                    .map(|terminal| window_identity(&window_namespace(&path).unwrap(), terminal));
                assert_eq!(new.window_id, expected_window, "{event:?}");
                assert_eq!(
                    new.session.as_ref().map(|session| &session.id),
                    expected
                        .session
                        .as_ref()
                        .filter(|_| !foreground_changes)
                        .map(|session| &session.id),
                    "{event:?}",
                );
            }
        }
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
                        alternate_target_id: None,
                        kind: azami_plugin::worker::TargetKind::Adapter,
                        target: TargetId(name),
                        window_id: None,
                        workspace_id: None,
                        label: None,
                        session: Some(SessionObservation {
                            ended_predecessor: None,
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
                    ended_predecessor: None,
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
