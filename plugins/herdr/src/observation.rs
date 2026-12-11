use std::{
    collections::{BTreeMap, VecDeque},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

#[cfg(any(target_os = "linux", target_os = "macos"))]
use azami_plugin::worker::NativeRouteRejection;
use azami_plugin::worker::NativeSessionIdentity;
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
};

const SUBSCRIPTION_ID: &str = "observations";
const SNAPSHOT_ID: &str = "snapshot";
const MAX_FRAME_BYTES: usize = 8 * 1024 * 1024;
const OBSERVATION_SNAPSHOT_BUDGET: Duration = Duration::from_secs(2);
const SNAPSHOT_ATTEMPTS: usize = 8;

type Panes = BTreeMap<String, PaneObservation>;

pub(crate) async fn observe(
    socket: Arc<PathBuf>,
) -> Result<ObservationSubscription, HostUnavailable> {
    tokio::time::timeout(OBSERVATION_SNAPSHOT_BUDGET, subscribe(socket))
        .await
        .map_err(|_| {
            tracing::warn!("Herdr observation subscription timed out before a stable snapshot");
            HostUnavailable
        })?
}

async fn subscribe(socket: Arc<PathBuf>) -> Result<ObservationSubscription, HostUnavailable> {
    let mut stream = Wire::connect(&socket).await.map_err(|_| HostUnavailable)?;
    stream
        .request(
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
        .await
        .map_err(|_| HostUnavailable)?;
    stream
        .response(SUBSCRIPTION_ID, "subscription_started")
        .await
        .map_err(|_| HostUnavailable)?;

    let current = read_stable_snapshot(&socket, &mut stream)
        .await
        .map_err(|_| HostUnavailable)?;
    let initial = ObservationSnapshot {
        panes: current.values().cloned().collect(),
    };
    Ok(ObservationSubscription {
        initial,
        updates: Box::new(Updates {
            socket,
            stream,
            current,
            pending: VecDeque::new(),
            needs_refresh: false,
            ended: None,
        }),
    })
}

struct Updates {
    socket: Arc<PathBuf>,
    stream: Wire,
    current: Panes,
    pending: VecDeque<ObservationChange>,
    needs_refresh: bool,
    ended: Option<ContinuityLost>,
}

impl ObservationUpdates for Updates {
    fn next(&mut self) -> HostFuture<'_, Result<ObservationChange, ContinuityLost>> {
        Box::pin(async {
            if let Some(lost) = self.ended {
                return Err(lost);
            }
            loop {
                if let Some(change) = self.pending.pop_front() {
                    return Ok(change);
                }
                let state = async {
                    if !self.needs_refresh {
                        self.stream.event().await?;
                        self.needs_refresh = true;
                    }
                    refresh(&self.socket, &mut self.stream).await
                }
                .await;
                let refreshed = match state {
                    Ok(refreshed) => refreshed,
                    Err(lost) => {
                        self.ended = Some(lost);
                        return Err(lost);
                    }
                };
                self.pending = differences(&self.current, &refreshed);
                self.current = refreshed;
                self.needs_refresh = false;
            }
        })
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
    removed.chain(updated).collect()
}

// Herdr has no shared snapshot/event sequence. Only publish a snapshot
// whose request completed without an observed invalidation on the same
// subscription. Discard that subscription on a gap.
async fn refresh(socket: &Path, stream: &mut Wire) -> Result<Panes, ContinuityLost> {
    tokio::time::timeout(
        OBSERVATION_SNAPSHOT_BUDGET,
        read_stable_snapshot(socket, stream),
    )
    .await
    .map_err(|_| {
        tracing::warn!("Herdr observation snapshot timed out; continuity lost");
        ContinuityLost::Gap
    })?
}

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
async fn foreground_processes(
    socket: &Path,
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
    let mut wire = Wire::connect(socket)
        .await
        .map_err(|_| NativeRouteRejection::ObservationUnavailable)?;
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

#[cfg(target_os = "linux")]
pub(crate) async fn foreground_claude(
    socket: &Path,
    target: &TargetId,
) -> Result<Option<u32>, HostUnavailable> {
    let mut matches = foreground_processes(socket, target)
        .await
        .map_err(|_| HostUnavailable)?
        .into_iter()
        .filter(|process| process.name == "claude" && process.pid != 0);
    let pid = matches.next().map(|process| process.pid);
    Ok(pid.filter(|_| matches.next().is_none()))
}

#[cfg(target_os = "macos")]
pub(crate) async fn macos_foreground_process(
    socket: &Path,
    target: &TargetId,
) -> Result<ForegroundProcess, NativeRouteRejection> {
    let [process] = <[ForegroundProcess; 1]>::try_from(foreground_processes(socket, target).await?)
        .map_err(|_| NativeRouteRejection::ForegroundCountMismatch)?;
    if process.pid == 0 || process.name.is_empty() {
        return Err(NativeRouteRejection::ForegroundIdentityMismatch);
    }
    Ok(process)
}

#[cfg(target_os = "macos")]
pub(crate) async fn macos_claude_session(
    socket: &Path,
    target: &TargetId,
) -> Result<NativeSessionIdentity, NativeRouteRejection> {
    let snapshot = read_snapshot(socket)
        .await
        .map_err(|_| NativeRouteRejection::ObservationUnavailable)?;
    let mut matches = snapshot
        .panes
        .into_iter()
        .filter(|pane| pane.pane_id == target.0);
    let pane = matches.next().ok_or(NativeRouteRejection::PaneMissing)?;
    if matches.next().is_some() {
        return Err(NativeRouteRejection::PaneMismatch);
    }
    let session = pane
        .agent_session
        .ok_or(NativeRouteRejection::AgentSessionMissing)?;
    if session.source != "herdr:claude" || session.agent != "claude" {
        return Err(NativeRouteRejection::AgentSessionMismatch);
    }
    Ok(NativeSessionIdentity {
        target: target.clone(),
        binding: session
            .binding_id()
            .ok_or(NativeRouteRejection::BindingMismatch)?,
        agent_label: session.agent,
        id: session.value,
    })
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
            .then(|| SessionId(json!([self.source, self.agent, self.value]).to_string()))
    }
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

    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn macos_foreground_identity_is_independent_of_cli_version() {
        let directory = tempfile::tempdir_in("/tmp").unwrap();
        let path = directory.path().join("herdr.sock");
        let listener = UnixListener::bind(&path).unwrap();
        for (names, expected_name) in [
            (vec!["2.1.346"], Some("2.1.346")),
            (vec!["claude"], Some("claude")),
            (vec!["claude", "other"], None),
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
                tokio::join!(macos_foreground_process(&path, &target), response)
            })
            .await
            .unwrap();
            assert_eq!(
                observed.as_ref().map(|process| process.name.as_str()),
                expected_name.ok_or(&NativeRouteRejection::ForegroundCountMismatch)
            );
        }
    }

    async fn serve_snapshot(listener: &UnixListener, pane: Value) {
        let mut wire = accept(listener).await;
        let request = wire.frame().await.unwrap();
        assert_eq!(request["method"], "session.snapshot");
        send(
            &mut wire,
            json!({
                "id": request["id"],
                "result": {
                    "type": "session_snapshot",
                    "snapshot": {"panes": [pane]}
                }
            }),
        )
        .await;
    }

    async fn subscribe(listener: &UnixListener, label: &str) -> Wire {
        let mut subscription = accept(listener).await;
        let frame = subscription.frame().await.unwrap();
        assert_eq!(frame["method"], "events.subscribe");
        send(
            &mut subscription,
            json!({"id": frame["id"], "result": {"type": "subscription_started"}}),
        )
        .await;
        serve_snapshot(listener, json!({"pane_id": "w1:p1", "label": label})).await;
        subscription
    }

    #[tokio::test]
    async fn refreshes_in_order_and_requires_a_new_snapshot_after_continuity_loss() {
        timeout(Duration::from_secs(5), async {
            let directory = tempfile::tempdir().unwrap();
            let path = Arc::new(directory.path().join("herdr.sock"));
            let listener = UnixListener::bind(path.as_ref()).unwrap();
            let (observed, mut host) =
                tokio::join!(observe(Arc::clone(&path)), subscribe(&listener, "initial"));
            let mut observed = observed.unwrap();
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

            let (observed, host) = tokio::join!(observe(path), subscribe(&listener, "fresh"));
            let mut observed = observed.unwrap();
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
    async fn continuous_invalidation_reports_a_gap_instead_of_retrying_forever() {
        timeout(Duration::from_secs(5), async {
            let directory = tempfile::tempdir().unwrap();
            let path = Arc::new(directory.path().join("herdr.sock"));
            let listener = UnixListener::bind(path.as_ref()).unwrap();
            let (observed, mut host) = tokio::join!(observe(path), subscribe(&listener, "initial"));
            let mut observed = observed.unwrap();
            let event = json!({"event": "pane_updated", "data": {}});
            send(&mut host, event.clone()).await;

            let result = tokio::select! {
                result = observed.updates.next() => result,
                () = async {
                    for _ in 0..16 {
                        let mut wire = accept(&listener).await;
                        let request = wire.frame().await.unwrap();
                        assert_eq!(request["method"], "session.snapshot");
                        send(&mut host, event.clone()).await;
                        send(&mut wire, json!({
                            "id": request["id"],
                            "result": {
                                "type": "session_snapshot",
                                "snapshot": {"panes": [{"pane_id": "w1:p1", "label": "changed"}]}
                            }
                        })).await;
                    }
                    serve_snapshot(&listener, json!({"pane_id": "w1:p1", "label": "quiet"})).await;
                    std::future::pending::<()>().await;
                } => unreachable!(),
            };
            assert_eq!(result, Err(ContinuityLost::Gap));
            assert_eq!(observed.updates.next().await, Err(ContinuityLost::Gap));
        })
        .await
        .expect("the observation refresh must have a bounded recovery path");
    }

    #[tokio::test]
    async fn reports_the_codex_session_when_herdr_publishes_its_id() {
        timeout(Duration::from_secs(5), async {
            let directory = tempfile::tempdir().unwrap();
            let path = Arc::new(directory.path().join("herdr.sock"));
            let listener = UnixListener::bind(path.as_ref()).unwrap();
            let (observed, mut host) = tokio::join!(observe(path), subscribe(&listener, "Codex"));
            let mut observed = observed.unwrap();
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
            let directory = tempfile::tempdir().unwrap();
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
