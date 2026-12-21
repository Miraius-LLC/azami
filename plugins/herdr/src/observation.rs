use std::{
    collections::{BTreeMap, VecDeque},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

#[cfg(any(target_os = "linux", target_os = "macos"))]
use azami_plugin::unix_process::{process_stamp, worker_effective_uid};
use azami_plugin::worker::NativeSessionIdentity;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use azami_plugin::worker::{
    NativeRouteRejection, PaneQualification, PaneQualifier, TerminalForeground, TerminalInventory,
    TerminalPane, TerminalPeer, TerminalProcess,
};
use azami_plugin::{
    ContinuityLost, HostFuture, HostUnavailable, ObservationChange, ObservationSnapshot,
    ObservationSubscription, ObservationUpdates, PaneObservation, SessionId, SessionObservation,
    TargetId,
};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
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
pub(crate) type PaneLaunches = BTreeMap<String, azami_plugin::worker::OwnedLaunch>;
#[cfg(any(target_os = "linux", target_os = "macos"))]
type ObservationSources = (
    Option<Box<dyn PaneQualifier>>,
    Option<tokio::sync::watch::Receiver<PaneLaunches>>,
);

#[cfg(test)]
async fn observe(socket: Arc<PathBuf>) -> Result<ObservationSubscription, HostUnavailable> {
    observe_qualified(
        socket,
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        (None, None),
    )
    .await
}

pub(crate) async fn observe_qualified(
    socket: Arc<PathBuf>,
    #[cfg(any(target_os = "linux", target_os = "macos"))] sources: ObservationSources,
) -> Result<ObservationSubscription, HostUnavailable> {
    subscribe(
        socket,
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        sources,
    )
    .await
    .map(Updates::into_subscription)
}

async fn subscribe(
    socket: Arc<PathBuf>,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    (mut qualifier, mut owned): ObservationSources,
) -> Result<Updates, HostUnavailable> {
    let deadline = Instant::now() + OBSERVATION_SNAPSHOT_BUDGET;
    let (stream, current) = tokio::time::timeout_at(deadline, async {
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
    let mut current = current;
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let qualified = if let Some(qualifier) = &mut qualifier {
        qualifier
            .reconcile(&mut current, &Panes::new(), deadline.into_std())
            .await
    } else {
        BTreeMap::new()
    };
    Ok(Updates {
        socket,
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        reported_owned: owned
            .as_mut()
            .map(|watch| watch.borrow_and_update().clone())
            .unwrap_or_default(),
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        owned,
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        qualifier,
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        reported: qualified.clone(),
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        qualified,
        stream,
        current,
        pending: VecDeque::new(),
        needs_refresh: false,
        reconcile_at: Instant::now() + QUIET_RECONCILIATION_INTERVAL,
        ended: None,
    })
}

struct Updates {
    socket: Arc<PathBuf>,
    stream: Wire,
    current: Panes,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    owned: Option<tokio::sync::watch::Receiver<PaneLaunches>>,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    reported_owned: PaneLaunches,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    qualifier: Option<Box<dyn PaneQualifier>>,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    qualified: BTreeMap<String, PaneQualification>,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    reported: BTreeMap<String, PaneQualification>,
    pending: VecDeque<ObservationChange>,
    needs_refresh: bool,
    reconcile_at: Instant,
    ended: Option<ContinuityLost>,
}

impl Updates {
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
        let refreshed = match result {
            Ok(refreshed) => refreshed,
            Err(lost) => {
                self.ended = Some(lost);
                return Err(lost);
            }
        };
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        let mut refreshed = refreshed;
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if let Some(qualifier) = &mut self.qualifier {
            self.qualified = qualifier
                .reconcile(&mut refreshed, &self.current, deadline.into_std())
                .await;
        }
        self.pending = differences(&self.current, &refreshed);
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        for (id, pane) in &refreshed {
            if self.reported.get(id) != self.qualified.get(id) && self.current.get(id) == Some(pane)
            {
                self.pending
                    .push_back(ObservationChange::PaneUpdated(pane.clone()));
            }
        }
        self.current = refreshed;
        self.needs_refresh = false;
        self.reconcile_at = Instant::now() + QUIET_RECONCILIATION_INTERVAL;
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

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn continuity_only(&self, target: &TargetId) -> bool {
        self.reported
            .get(&target.0)
            .is_some_and(|evidence| evidence.continuity_only)
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn qualified_foreground_process(
        &self,
        target: &TargetId,
    ) -> Option<(u32, std::num::NonZeroU64)> {
        self.reported
            .get(&target.0)
            .map(|evidence| evidence.process)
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
                            if let Some(evidence) = self.qualified.get(id) {
                                self.reported.insert(id.clone(), *evidence);
                            } else {
                                self.reported.remove(id);
                            }
                        }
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
                    #[cfg(any(target_os = "linux", target_os = "macos"))]
                    let native_changed = async {
                        match &self.qualifier {
                            Some(qualifier) => qualifier.changed().await,
                            None => std::future::pending().await,
                        }
                    };
                    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
                    let native_changed = std::future::pending::<()>();
                    let result = tokio::select! {
                        event = self.stream.event() => event,
                        () = native_changed => Ok(()),
                        () = tokio::time::sleep_until(self.reconcile_at) => Ok(()),
                        () = owned_changed => continue,
                    };
                    if let Err(lost) = result {
                        self.ended = Some(lost);
                        return Err(lost);
                    }
                }
                self.refresh().await?;
            }
        })
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) async fn session_at(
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

fn differences(previous: &Panes, current: &Panes) -> VecDeque<ObservationChange> {
    let removed = previous
        .iter()
        .filter(|(id, _)| !current.contains_key(*id))
        .map(|(_, pane)| ObservationChange::PaneRemoved(pane.target.clone()));
    let updated = current
        .iter()
        .filter(|(id, pane)| previous.get(*id) != Some(*pane))
        .map(|(_, pane)| ObservationChange::PaneUpdated(pane.clone()));
    removed.chain(updated).collect()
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
            let Ok(mut wire) = Wire::connect(socket).await else {
                return false;
            };
            if wire
                .request("pane", "pane.get", json!({"pane_id": target.0}))
                .await
                .is_err()
            {
                return false;
            }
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
                session.kind == "id" && session.agent == agent && session.value == expected
            }) {
                return true;
            }
        }
        false
    })
    .await
    .unwrap_or(false)
}

async fn subscribe_lifecycle(socket: &Path) -> Result<Wire, ContinuityLost> {
    let mut wire = Wire::connect(socket).await?;
    wire.request(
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
    for _ in 0..SNAPSHOT_ATTEMPTS {
        let reading = snapshot(socket);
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
    let mut panes = Panes::new();
    for pane in read_snapshot(socket).await?.panes {
        let key = pane.pane_id.clone();
        if panes.insert(key, pane.into_observation()?).is_some() {
            return Err(ContinuityLost::Gap);
        }
    }
    Ok(panes)
}

async fn read_snapshot(socket: &Path) -> Result<SessionSnapshot, ContinuityLost> {
    let mut wire = Wire::connect(socket).await?;
    wire.request(SNAPSHOT_ID, "session.snapshot", json!({}))
        .await?;
    let response = wire.response(SNAPSHOT_ID, "session_snapshot").await?;
    let snapshot: SnapshotResponse =
        serde_json::from_value(response).map_err(|_| ContinuityLost::Gap)?;
    Ok(snapshot.snapshot)
}

pub(crate) async fn native_sessions(
    socket: &Path,
) -> Result<Vec<NativeSessionIdentity>, HostUnavailable> {
    native_identities(read_snapshot(socket).await.map_err(|_| HostUnavailable)?)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) async fn inventory(
    socket: &Path,
    target: Option<&TargetId>,
) -> Result<TerminalInventory, HostUnavailable> {
    let mut snapshot = read_snapshot(socket).await.map_err(|_| HostUnavailable)?;
    if let Some(target) = target {
        snapshot.panes.retain(|pane| pane.pane_id == target.0);
    }
    let candidates = snapshot
        .panes
        .iter()
        .map(|pane| TerminalPane {
            target: TargetId(pane.pane_id.clone()),
            agent_label: pane
                .agent_session
                .as_ref()
                .map(|session| session.agent.clone()),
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
                agent_label: session.agent,
                id: session.value,
            });
        }
    }
    Ok(identities)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[derive(Debug, Deserialize, Eq, PartialEq)]
pub(crate) struct ForegroundProcess {
    pub(crate) name: String,
    pub(crate) pid: u32,
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) async fn foreground_processes(
    socket: &Path,
    target: &TargetId,
) -> Result<Vec<ForegroundProcess>, NativeRouteRejection> {
    let mut wire = Wire::connect(socket)
        .await
        .map_err(|_| NativeRouteRejection::ObservationUnavailable)?;
    query_foreground(&mut wire, target).await
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) async fn stamped_foreground(
    socket: &Path,
    target: &TargetId,
    uid: u32,
) -> Result<(Vec<TerminalProcess>, Option<TerminalPeer>), NativeRouteRejection> {
    let mut wire = Wire::connect(socket)
        .await
        .map_err(|_| NativeRouteRejection::ObservationUnavailable)?;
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
    wire.request("process", "pane.process_info", json!({"pane_id": target.0}))
        .await
        .map_err(|_| NativeRouteRejection::ObservationUnavailable)?;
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
struct SnapshotResponse {
    snapshot: SessionSnapshot,
}

#[derive(Deserialize)]
struct SessionSnapshot {
    panes: Vec<Pane>,
}

#[derive(Deserialize)]
struct Pane {
    pane_id: String,
    label: Option<String>,
    agent_status: Option<String>,
    agent_session: Option<AgentSession>,
}

#[derive(Deserialize)]
struct AgentSession {
    agent: String,
    source: String,
    kind: String,
    value: String,
}

impl AgentSession {
    fn binding_id(&self) -> Option<SessionId> {
        (self.kind == "id" && !self.value.is_empty())
            .then(|| session_binding(&self.source, &self.agent, &self.value))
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
                id: session.binding_id()?,
                agent_label: Some(session.agent),
                activity: self.agent_status,
            })
        });
        Ok(PaneObservation {
            target: TargetId(self.pane_id),
            label: self.label,
            session,
        })
    }
}

struct Wire {
    socket: BufReader<UnixStream>,
    frame: Vec<u8>,
}

impl Wire {
    async fn connect(path: &Path) -> Result<Self, ContinuityLost> {
        let socket = UnixStream::connect(path)
            .await
            .map_err(|_| ContinuityLost::Disconnected)?;
        Ok(Self {
            socket: BufReader::new(socket),
            frame: Vec::new(),
        })
    }

    async fn request(
        &mut self,
        id: &str,
        method: &str,
        params: Value,
    ) -> Result<(), ContinuityLost> {
        let mut bytes = serde_json::to_vec(&json!({"id": id, "method": method, "params": params}))
            .map_err(|_| ContinuityLost::Gap)?;
        bytes.push(b'\n');
        self.socket
            .get_mut()
            .write_all(&bytes)
            .await
            .map_err(|_| ContinuityLost::Disconnected)
    }

    async fn frame(&mut self) -> Result<Value, ContinuityLost> {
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

    use tokio::{net::UnixListener, time::timeout};

    use super::*;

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
                result = wait_for_session(&socket, &target, "claude", "expected") => assert!(!result),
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
                wait_for_session(&path, &target, "claude", "expected"),
                provider
            )
        })
        .await
        .expect("targeted probe and listener did not finish");

        assert!(observed);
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

    async fn serve_panes(listener: &UnixListener, panes: Vec<Value>) {
        let (mut wire, request) = accept_snapshot(listener).await;
        reply_snapshot(&mut wire, &request, panes).await;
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
    async fn owner_channel_changes_emit_updates_without_a_herdr_event() {
        use azami_plugin::worker::{OwnedLaunch, OwnedLaunchProvider};

        timeout(Duration::from_secs(5), async {
            let directory = tempfile::tempdir_in("/tmp").unwrap();
            let path = Arc::new(directory.path().join("herdr.sock"));
            let listener = UnixListener::bind(path.as_ref()).unwrap();
            let (send, receive) = tokio::sync::watch::channel(BTreeMap::new());
            let (mut subscription, _stream) = tokio::join!(
                observe_qualified(path, (None, Some(receive))),
                subscribe(&listener, "fixture"),
            );
            let subscription = subscription.as_mut().unwrap();
            let target = TargetId("w1:p1".into());
            let launch = OwnedLaunch {
                provider: OwnedLaunchProvider::Codex,
                id: [1; 16],
                connection_generation: "generation".into(),
                task_delivery_supported: false,
            };
            send.send_replace(BTreeMap::from([(target.0.clone(), launch.clone())]));
            assert!(matches!(subscription.updates.next().await.unwrap(),
                ObservationChange::PaneUpdated(pane) if pane.target == target));
            assert_eq!(subscription.updates.owned_launch(&target), Some(launch));
            send.send_replace(BTreeMap::new());
            assert!(matches!(subscription.updates.next().await.unwrap(),
                ObservationChange::PaneUpdated(pane) if pane.target == target));
            assert_eq!(subscription.updates.owned_launch(&target), None);
        })
        .await
        .unwrap();
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test]
    async fn native_refresh_publishes_changed_evidence_without_a_terminal_event() {
        struct FixtureQualifier {
            changed: Arc<tokio::sync::Notify>,
            birth: std::num::NonZeroU64,
        }

        impl PaneQualifier for FixtureQualifier {
            fn reconcile<'a>(
                &'a mut self,
                panes: &'a mut Panes,
                _: &'a Panes,
                _: std::time::Instant,
            ) -> HostFuture<'a, BTreeMap<String, PaneQualification>> {
                let evidence = PaneQualification {
                    process: (1, self.birth),
                    continuity_only: false,
                };
                self.birth = self.birth.checked_add(1).unwrap();
                Box::pin(std::future::ready(
                    panes.keys().map(|id| (id.clone(), evidence)).collect(),
                ))
            }

            fn changed(&self) -> HostFuture<'_, ()> {
                Box::pin(self.changed.notified())
            }
        }

        timeout(Duration::from_secs(5), async {
            let directory = tempfile::tempdir_in("/tmp").unwrap();
            let path = Arc::new(directory.path().join("herdr.sock"));
            let listener = UnixListener::bind(path.as_ref()).unwrap();
            let changed = Arc::new(tokio::sync::Notify::new());
            let qualifier = FixtureQualifier {
                changed: changed.clone(),
                birth: std::num::NonZeroU64::MIN,
            };
            let (observed, _stream) = tokio::join!(
                observe_qualified(path, (Some(Box::new(qualifier)), None)),
                subscribe(&listener, "fixture"),
            );
            let mut observed = observed.unwrap();
            let pane = observed.initial.panes[0].clone();
            assert_eq!(
                observed.updates.qualified_foreground_process(&pane.target),
                Some((1, std::num::NonZeroU64::MIN))
            );
            changed.notify_one();
            let (update, ()) = tokio::join!(
                observed.updates.next(),
                serve_snapshot(
                    &listener,
                    json!({"pane_id": pane.target.0, "label": "fixture"})
                ),
            );
            assert_eq!(
                update.unwrap(),
                ObservationChange::PaneUpdated(pane.clone())
            );
            assert_eq!(
                observed.updates.qualified_foreground_process(&pane.target),
                Some((1, std::num::NonZeroU64::new(2).unwrap()))
            );
        })
        .await
        .unwrap();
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

            send(&mut host, json!({"event": "pane_closed", "data": {}})).await;
            let (change, ()) = tokio::join!(
                observed.updates.next(),
                serve_panes(&listener, vec![pane("second", "idle")])
            );
            assert_eq!(
                change.unwrap(),
                ObservationChange::PaneRemoved(TargetId("first".into()))
            );
        })
        .await
        .expect("provider must apply lifecycle changes without resubscribing");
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
}
