//! Stock Claude Code in an ordinary controlling terminal.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    num::NonZeroU64,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use azami_plugin::{
    HostFuture, HostUnavailable, ObservationChange, ObservationSnapshot, ObservationSubscription,
    PaneObservation, SessionId, SessionObservation, TargetId,
    worker::{
        ContinuityLost, NativeRouteRejection, NativeSessionIdentity, NativeSocket,
        ObservationUpdates,
    },
};
use tokio::{net::UnixStream, sync::Notify};

use super::terminal::TerminalWindow;
use azami_plugin::claude_process::{
    claude_process_config, parent_process, process_stamp, read_claude_registration,
    verify_claude_peer, verify_registered_socket, worker_effective_uid,
};

#[derive(Clone, Default)]
pub(super) struct PlainClaude {
    configs: Arc<Mutex<HashSet<PathBuf>>>,
    changed: Arc<Notify>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Route {
    identity: NativeSessionIdentity,
    path: PathBuf,
    pid: u32,
    start: NonZeroU64,
    socket_file: (u64, u64),
}

impl Route {
    fn pane(&self) -> PaneObservation {
        PaneObservation {
            target: self.identity.target.clone(),
            window_id: Some(self.identity.target.0.clone()),
            label: Some(format!("Claude Code ({})", self.pid)),
            session: Some(SessionObservation {
                id: self.identity.binding.clone(),
                agent_label: Some(self.identity.agent_label.clone()),
                activity: None,
            }),
        }
    }

    async fn verify_peer(&self) -> Result<(), NativeRouteRejection> {
        let peer = UnixStream::connect(&self.path)
            .await
            .map_err(|_| NativeRouteRejection::SocketConnectFailed)?;
        let uid = worker_effective_uid().ok_or(NativeRouteRejection::WorkerIdentityUnavailable)?;
        verify_claude_peer(&peer, self.pid, uid)
    }

    fn socket(&self) -> NativeSocket {
        NativeSocket {
            path: self.path.clone(),
            process_id: self.pid,
            #[cfg(target_os = "macos")]
            process_generation: self.start,
            #[cfg(target_os = "macos")]
            identity: self.identity.clone(),
        }
    }
}

fn route(config: &Path, pid: u32, uid: u32) -> Option<Route> {
    let start = process_stamp(pid, uid)?.0;
    let target = TargetId(TerminalWindow::foreground(pid, uid)?.id());
    let (registration, modified) = read_claude_registration(config, pid, uid).ok()?;
    let path = registration.messaging_socket_path.as_ref()?;
    let socket_file = verify_registered_socket(&registration, modified, path, uid).ok()?;
    if process_stamp(pid, uid)?.0 != start {
        return None;
    }

    Some(Route {
        identity: NativeSessionIdentity {
            binding: SessionId(target.0.clone()),
            agent_label: "claude".into(),
            id: registration.session_id,
            target,
        },
        path: path.clone(),
        pid,
        start,
        socket_file,
    })
}

fn caller_route(mut pid: u32, session: &str) -> Option<(PathBuf, Route)> {
    let uid = worker_effective_uid()?;
    for _ in 0..8 {
        if pid <= 1 {
            return None;
        }
        if let Some(config) = claude_process_config(pid)
            && let Some(current) = route(&config, pid, uid)
            && current.identity.id == session
        {
            return Some((config, current));
        }
        pid = parent_process(pid)?;
    }
    None
}

pub(super) fn calling_target(session: &str) -> Option<TargetId> {
    caller_route(std::process::id(), session).map(|(_, route)| route.identity.target)
}

pub(super) async fn calling_identity(
    session: String,
) -> Result<Option<NativeSessionIdentity>, HostUnavailable> {
    let candidate = tokio::task::spawn_blocking(move || caller_route(std::process::id(), &session))
        .await
        .map_err(|_| HostUnavailable)?;
    let Some((_, route)) = candidate else {
        return Ok(None);
    };
    Ok(route.verify_peer().await.is_ok().then_some(route.identity))
}

impl PlainClaude {
    pub(super) fn new() -> Self {
        let configs = std::env::var_os("CLAUDE_CONFIG_DIR")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".claude")))
            .into_iter()
            .filter(|path| path.is_absolute())
            .collect();
        Self {
            configs: Arc::new(Mutex::new(configs)),
            ..Self::default()
        }
    }

    pub(super) async fn refresh(&self, session: String, peer: u32) {
        if let Ok(Some((config, _))) =
            tokio::task::spawn_blocking(move || caller_route(peer, &session)).await
        {
            self.configs
                .lock()
                .expect("Claude configuration paths")
                .insert(config);
            self.changed.notify_one();
        }
    }

    async fn routes(&self) -> Result<HashMap<TargetId, Route>, HostUnavailable> {
        let configs = self
            .configs
            .lock()
            .expect("Claude configuration paths")
            .clone();
        tokio::task::spawn_blocking(move || {
            let uid = worker_effective_uid().ok_or(HostUnavailable)?;
            let mut routes = HashMap::new();
            let mut ambiguous = HashSet::new();
            for config in configs {
                let Ok(records) = std::fs::read_dir(config.join("sessions")) else {
                    continue;
                };
                for record in records.flatten() {
                    let Some(pid) = record
                        .file_name()
                        .to_str()
                        .and_then(|name| name.strip_suffix(".json"))
                        .and_then(|pid| pid.parse().ok())
                    else {
                        continue;
                    };
                    let Some(route) = route(&config, pid, uid) else {
                        continue;
                    };
                    let target = route.identity.target.clone();
                    match routes.entry(target) {
                        std::collections::hash_map::Entry::Vacant(entry) => {
                            entry.insert(route);
                        }
                        std::collections::hash_map::Entry::Occupied(entry) => {
                            let existing: &Route = entry.get();
                            if existing.pid != route.pid || existing.start != route.start {
                                ambiguous.insert(entry.key().clone());
                            }
                        }
                    }
                }
            }
            routes.retain(|target, _| !ambiguous.contains(target));
            Ok(routes)
        })
        .await
        .map_err(|_| HostUnavailable)?
    }

    async fn verified_routes(
        &self,
        previous: &HashMap<TargetId, Route>,
    ) -> Result<HashMap<TargetId, Route>, HostUnavailable> {
        let candidates = self.routes().await?;
        let mut verified = HashMap::with_capacity(candidates.len());
        for (target, route) in candidates {
            if previous.get(&target) == Some(&route) || route.verify_peer().await.is_ok() {
                verified.insert(target, route);
            }
        }
        Ok(verified)
    }

    pub(super) fn observe(
        &self,
    ) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>> {
        Box::pin(async move {
            let routes = self.verified_routes(&HashMap::new()).await?;
            let panes = routes.values().map(Route::pane).collect();
            Ok(ObservationSubscription {
                initial: ObservationSnapshot { panes },
                updates: Box::new(Updates {
                    host: self.clone(),
                    routes,
                    pending: VecDeque::new(),
                }),
            })
        })
    }

    pub(super) async fn identities(&self) -> Result<Vec<NativeSessionIdentity>, HostUnavailable> {
        Ok(self
            .routes()
            .await?
            .into_values()
            .map(|route| route.identity)
            .collect())
    }

    pub(super) async fn socket(
        &self,
        target: &TargetId,
    ) -> Result<(NativeSocket, NativeSessionIdentity), NativeRouteRejection> {
        use NativeRouteRejection as Rejection;

        let mut routes = self
            .routes()
            .await
            .map_err(|_| Rejection::ObservationUnavailable)?;
        let route = routes.remove(target).ok_or(Rejection::SocketMissing)?;
        route.verify_peer().await?;
        if self
            .routes()
            .await
            .map_err(|_| Rejection::ObservationUnavailable)?
            .get(target)
            != Some(&route)
        {
            return Err(Rejection::ForegroundChanged);
        }
        Ok((route.socket(), route.identity))
    }
}

struct Updates {
    host: PlainClaude,
    routes: HashMap<TargetId, Route>,
    pending: VecDeque<ObservationChange>,
}

impl ObservationUpdates for Updates {
    fn foreground_claude_launch(&self, target: &TargetId) -> Option<(u32, NonZeroU64)> {
        let route = self.routes.get(target)?;
        Some((route.pid, route.start))
    }

    fn next(&mut self) -> HostFuture<'_, Result<ObservationChange, ContinuityLost>> {
        Box::pin(async move {
            loop {
                if let Some(change) = self.pending.pop_front() {
                    return Ok(change);
                }
                tokio::select! {
                    () = self.host.changed.notified() => {}
                    () = tokio::time::sleep(Duration::from_millis(500)) => {}
                }
                let next = self
                    .host
                    .verified_routes(&self.routes)
                    .await
                    .map_err(|_| ContinuityLost::Gap)?;
                self.pending.extend(
                    self.routes
                        .keys()
                        .filter(|id| !next.contains_key(*id))
                        .cloned()
                        .map(ObservationChange::PaneRemoved),
                );
                self.pending.extend(
                    next.iter()
                        .filter(|(id, current)| self.routes.get(*id) != Some(current))
                        .map(|(_, route)| ObservationChange::PaneUpdated(route.pane())),
                );
                self.routes = next;
            }
        })
    }
}
