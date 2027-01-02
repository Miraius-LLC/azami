//! Stock Claude Code in an ordinary controlling terminal.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    io::ErrorKind,
    num::NonZeroU64,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use azami_formation::PlainClaudeSession;
use azami_plugin::{
    HostFuture, HostUnavailable, ObservationChange, ObservationSnapshot, ObservationSubscription,
    PaneObservation, SessionId, SessionObservation, TargetId,
    unix_process::ManagedForeground,
    worker::{
        ContinuityLost, EndedWindow, NativeRouteRejection, NativeSessionIdentity, NativeSocket,
        ObservationUpdates, RecordedProcess, RecordedWindow, WindowFollow, follow_window,
    },
};
use tokio::sync::Notify;

use super::{LocalClaudeStart, terminal::TerminalWindow};
use azami_plugin::claude_process::{
    ProcessConversation, RegisteredConversation, claude_process_config,
    claude_process_config_in_home, connect_claude_peer, parent_process, process_ids, process_stamp,
    read_claude_registration, worker_effective_uid,
};

/// Names a conversation in the window history when its binding is the provider's own ID.
const SESSION_KEY: &str = "session";

#[derive(Clone, Default)]
pub(super) struct PlainClaude {
    configs: Arc<Mutex<HashSet<PathBuf>>>,
    configured: Option<PathBuf>,
    home: Option<PathBuf>,
    pub(super) codex_root: Option<PathBuf>,
    current: Arc<Mutex<HashMap<TargetId, Route>>>,
    pending_routes: Arc<Mutex<HashMap<TargetId, Route>>>,
    history: Arc<Mutex<HashMap<(&'static str, String), WindowFollow>>>,
    pub(super) rebind_blocks: tokio::sync::watch::Sender<HashSet<String>>,
    changed: Arc<Notify>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Route {
    claude: Option<(TerminalWindow, ProcessConversation)>,
    managed: Option<ManagedForeground>,
    identity: NativeSessionIdentity,
    config: PathBuf,
    path: PathBuf,
    pid: u32,
    start: NonZeroU64,
    socket_file: (u64, u64),
    conversation_unverified: bool,
}

impl Route {
    fn pane(&self) -> PaneObservation {
        PaneObservation {
            alternate_target_id: None,
            kind: azami_plugin::worker::TargetKind::NativeTerminal,
            target: self.identity.target.clone(),
            window_id: Some(self.identity.target.0.clone()),
            workspace_id: None,
            label: Some(if self.identity.agent_label == "codex" {
                format!("Codex ({})", self.pid)
            } else {
                format!("Claude Code ({})", self.pid)
            }),
            session: (!self.conversation_unverified).then(|| SessionObservation {
                ended_predecessor: None,
                window_rebind_verified: self.claude.is_some(),
                id: self.identity.binding.clone(),
                agent_label: Some(self.identity.agent_label.clone()),
                activity: None,
            }),
        }
    }

    fn pending_pane(&self, uid: u32) -> Option<PaneObservation> {
        let (window, conversation) = self.claude.as_ref()?;
        if !window.still_hosts(self.pid, uid, self.start)
            || read_claude_registration(&self.config, self.pid, uid)
                .is_ok_and(|(record, _)| record.session_id != conversation.session_id)
        {
            return None;
        }
        let mut pane = self.pane();
        pane.session = None;
        Some(pane)
    }

    async fn verify_peer(&self) -> Result<(), NativeRouteRejection> {
        let uid = worker_effective_uid().ok_or(NativeRouteRejection::WorkerIdentityUnavailable)?;
        connect_claude_peer(&self.path, self.pid, uid)
            .await?
            .map(|_| ())
            .ok_or(NativeRouteRejection::SocketMissing)
    }

    async fn verify_observation(&mut self) -> bool {
        if self.identity.agent_label == "codex" {
            let Some(thread) =
                super::native_codex::current_conversation(&self.socket(), &self.identity.target)
                    .await
            else {
                return false;
            };
            self.conversation_unverified = false;
            self.identity.binding = SessionId(thread.clone());
            self.identity.id = thread;
            return true;
        }
        if self.verify_peer().await.is_err() {
            return false;
        }
        if self.claude.is_none() {
            return true;
        }
        let expected = self.clone();
        tokio::task::spawn_blocking(move || {
            worker_effective_uid()
                .and_then(|uid| route(&expected.config, expected.pid, uid))
                .as_ref()
                == Some(&expected)
        })
        .await
        .unwrap_or(false)
    }

    fn socket(&self) -> NativeSocket {
        NativeSocket {
            path: self.path.clone(),
            process_id: self.pid,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            process_generation: self.start,
            #[cfg(target_os = "macos")]
            identity: self.identity.clone(),
        }
    }
}

fn codex_route(launch: super::native_codex::Route) -> Option<Route> {
    Some(Route {
        claude: None,
        managed: Some(launch.foreground),
        config: launch.socket.path.parent()?.to_owned(),
        path: launch.socket.path,
        pid: launch.socket.process_id,
        start: launch.socket.process_generation,
        identity: launch.identity,
        socket_file: (0, 0),
        conversation_unverified: false,
    })
}

async fn verify_routes(
    candidates: HashMap<TargetId, Route>,
    previous: &HashMap<TargetId, Route>,
) -> HashMap<TargetId, Route> {
    use futures_util::{StreamExt as _, stream};

    const CODEX_CHECKS_IN_FLIGHT: usize = 8;
    let mut verified = HashMap::with_capacity(candidates.len());
    let mut codex = Vec::new();
    for (target, mut route) in candidates {
        if route.identity.agent_label == "codex" {
            codex.push((target, route));
        } else if previous.get(&target) == Some(&route) || route.verify_observation().await {
            verified.insert(target, route);
        }
    }
    let verified_codex = stream::iter(codex)
        .map(|(target, mut route)| async move {
            if route.verify_observation().await {
                return Some((target, route));
            }
            let known = previous.get(&target)?;
            if route.managed.is_none()
                || route.managed != known.managed
                || route.pid != known.pid
                || route.start != known.start
                || route.path != known.path
            {
                return None;
            }
            // The launch still owns the terminal. Keep its window, withholding
            // conversation authority until another probe verifies the binding.
            route.identity = known.identity.clone();
            route.conversation_unverified = true;
            Some((target, route))
        })
        .buffer_unordered(CODEX_CHECKS_IN_FLIGHT)
        .filter_map(std::future::ready)
        .collect::<Vec<_>>()
        .await;
    verified.extend(verified_codex);
    verified
}

fn route(config: &Path, pid: u32, uid: u32) -> Option<Route> {
    let start = process_stamp(pid, uid)?.0;
    let window = TerminalWindow::foreground(pid, uid)?;
    let target = TargetId(window.id());
    let registered = RegisteredConversation::read(config, pid, start, None, uid).ok()?;
    let (path, socket_file) = registered.required_socket().ok()?;

    Some(Route {
        claude: Some((window, registered.conversation.clone())),
        managed: None,
        identity: NativeSessionIdentity {
            binding: SessionId(PlainClaudeSession::binding(
                pid,
                start,
                &registered.conversation.session_id,
            )?),
            agent_label: "claude-code".into(),
            id: registered.conversation.session_id.clone(),
            target,
        },
        config: config.to_owned(),
        path: path.to_owned(),
        pid,
        start,
        socket_file,
        conversation_unverified: false,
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
    #[cfg(test)]
    pub(super) fn from_test_config(config: PathBuf) -> Self {
        Self {
            configured: Some(config),
            ..Self::default()
        }
    }

    pub(super) fn new() -> Self {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute());
        let configured = std::env::var_os("CLAUDE_CONFIG_DIR")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .or_else(|| home.as_ref().map(|home| home.join(".claude")))
            .filter(|path| path.is_absolute());
        Self {
            configured,
            home,
            ..Self::default()
        }
    }

    pub(super) async fn refresh(&self, observation: LocalClaudeStart) {
        if let Ok(Some(config)) = tokio::task::spawn_blocking(move || {
            let uid = worker_effective_uid()?;
            session_start_config(&observation, uid)
        })
        .await
        {
            self.configs
                .lock()
                .expect("Claude configuration paths")
                .insert(config);
            self.changed.notify_one();
        }
    }

    async fn recover_configs(&self) -> Result<(), HostUnavailable> {
        let Some(home) = self.home.clone() else {
            return Ok(());
        };
        let recovered = tokio::task::spawn_blocking(move || {
            let home = home.canonicalize().unwrap_or(home);
            let uid = worker_effective_uid().ok_or(HostUnavailable)?;
            Ok::<_, HostUnavailable>(
                process_ids()
                    .into_iter()
                    .filter(|pid| TerminalWindow::attached(*pid, uid))
                    .filter_map(|pid| {
                        let config = claude_process_config_in_home(pid, &home)?;
                        let (generation, _) = process_stamp(pid, uid)?;
                        RegisteredConversation::read(&config, pid, generation, None, uid)
                            .ok()?
                            .required_socket()
                            .ok()?;
                        Some(config)
                    })
                    .collect::<HashSet<_>>(),
            )
        })
        .await
        .map_err(|_| HostUnavailable)??;
        self.configs
            .lock()
            .expect("Claude configuration paths")
            .extend(recovered);
        Ok(())
    }

    async fn routes(&self) -> Result<HashMap<TargetId, Route>, HostUnavailable> {
        let learned = self.configs.clone();
        let configured = self.configured.clone();
        let codex_root = self.codex_root.clone();
        tokio::task::spawn_blocking(move || {
            let mut configs = learned.lock().expect("Claude configuration paths").clone();
            configs.extend(configured);
            let uid = worker_effective_uid().ok_or(HostUnavailable)?;
            let mut routes = HashMap::new();
            let mut ambiguous = HashSet::new();
            let mut missing = HashSet::new();
            for config in configs {
                let config = match std::fs::canonicalize(&config) {
                    Ok(canonical) => canonical,
                    Err(error) if error.kind() == ErrorKind::NotFound => {
                        missing.insert(config);
                        continue;
                    }
                    Err(_) => config,
                };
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
            for codex in codex_root
                .iter()
                .flat_map(|root| super::native_codex::routes(root))
                .filter_map(codex_route)
            {
                let target = codex.identity.target.clone();
                if routes.insert(target.clone(), codex).is_some() {
                    ambiguous.insert(target);
                }
            }
            if !missing.is_empty() {
                learned
                    .lock()
                    .expect("Claude configuration paths")
                    .retain(|config| {
                        !missing.contains(config) || !matches!(config.try_exists(), Ok(false))
                    });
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
    ) -> Result<(HashMap<TargetId, Route>, HashSet<String>), HostUnavailable> {
        let candidates = self.routes().await?;
        let mut seen = HashSet::new();
        let mut duplicates: HashSet<_> = candidates
            .values()
            .filter(|route| route.claude.is_some())
            .filter(|route| !seen.insert(&route.identity.id))
            .map(|route| route.identity.id.clone())
            .collect();
        self.rebind_blocks.send_if_modified(|known| {
            let previous = known.len();
            known.extend(duplicates.iter().cloned());
            known.len() != previous
        });
        let mut codex_sessions: HashMap<_, _> = candidates
            .iter()
            .filter_map(|(target, route)| {
                Some((target.clone(), route.managed.as_ref()?.resume.clone()?))
            })
            .collect();
        let verified = verify_routes(candidates, previous).await;
        for (target, route) in &verified {
            if route.managed.is_some() {
                codex_sessions.insert(target.clone(), route.identity.id.clone());
            }
        }
        let mut seen = HashSet::new();
        duplicates.extend(
            codex_sessions
                .into_values()
                .filter(|id| !seen.insert(id.clone())),
        );
        Ok((verified, duplicates))
    }

    pub(super) fn follow_published(
        &self,
        conversation: &str,
        process: (u32, NonZeroU64),
        binding: impl FnOnce() -> EndedWindow,
    ) -> Option<Box<EndedWindow>> {
        follow_window(
            &mut self.history.lock().unwrap(),
            ("claude", conversation.into()),
            process,
            binding,
            true,
            worker_effective_uid()?,
        )
    }

    fn report_rebind_blocks(&self, duplicates: HashSet<String>) {
        self.rebind_blocks
            .send_if_modified(|known| std::mem::replace(known, duplicates) != *known);
    }

    /// Remember the one recorded window of each conversation, and return those chosen.
    ///
    /// An ended window comes first, and an open one keeps its seat until its process ends.
    /// An ended terminal is proof by its own name, so a stale adapter seat cannot dispute it.
    pub(super) fn seed(&self, recorded: Vec<RecordedWindow>) -> Vec<RecordedWindow> {
        let (ended, open): (Vec<_>, Vec<_>) = recorded
            .into_iter()
            .filter(|seat| {
                !seat.window.session_id.is_empty() && seat.process != RecordedProcess::Unknown
            })
            .partition(|seat| seat.process == RecordedProcess::Ended);
        let (terminals, adapters): (Vec<_>, Vec<_>) = ended
            .into_iter()
            .partition(|seat| seat.window.window_id.starts_with("tty:"));
        let mut history = self.history.lock().unwrap();
        let mut known = HashSet::new();
        let mut chosen = Vec::new();
        for group in [terminals, adapters, open] {
            let mut sources = HashMap::new();
            for seat in group {
                let key = seat.conversation.clone().map_or_else(
                    || (SESSION_KEY, seat.window.session_id.clone()),
                    |conversation| ("claude", conversation),
                );
                sources
                    .entry(key)
                    .and_modify(|slot| *slot = None)
                    .or_insert(Some(seat));
            }
            for (key, seat) in sources {
                if known.insert(key.clone())
                    && let Some(seat) = seat
                    && let Some(follow) = WindowFollow::from_record(seat.clone())
                {
                    history.entry(key).or_insert(follow);
                    chosen.push(seat);
                }
            }
        }
        chosen
    }

    pub(super) fn observe(
        &self,
        mixed: bool,
    ) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>> {
        Box::pin(async move {
            self.recover_configs().await?;
            let previous = self.current.lock().expect("Claude routes").clone();
            let (routes, duplicates) = self.verified_routes(&previous).await?;
            let mut panes = observed_panes(&routes);
            let shared = add_shared_receivers(&mut panes).await;
            let pending = self.retain_pending(&mut panes).await?;
            follow(
                &mut self.history.lock().unwrap(),
                &routes,
                &shared,
                &duplicates,
                &mut panes,
                mixed,
            );
            let processes = conversation_processes(&routes, &shared, &duplicates, &panes);
            self.publish_routes(&routes, pending);
            self.report_rebind_blocks(duplicates);
            #[cfg(target_os = "linux")]
            let hangups = routes
                .iter()
                .chain(&*self.pending_routes.lock().unwrap())
                .filter_map(|(target, route)| {
                    terminal_hangup(route).map(|watch| (target.clone(), watch))
                })
                .collect();
            Ok(ObservationSubscription {
                initial: ObservationSnapshot {
                    panes: panes.values().cloned().collect(),
                },
                updates: Box::new(Updates {
                    processes,
                    host: self.clone(),
                    mixed,
                    #[cfg(target_os = "linux")]
                    hangups,
                    routes,
                    panes,
                    pending: VecDeque::new(),
                }),
            })
        })
    }

    async fn retain_pending(
        &self,
        panes: &mut HashMap<TargetId, PaneObservation>,
    ) -> Result<HashMap<TargetId, Route>, HostUnavailable> {
        let mut saved = self.pending_routes.lock().unwrap().clone();
        saved.extend(
            self.current
                .lock()
                .expect("Claude routes")
                .iter()
                .filter(|(target, route)| route.claude.is_some() && !panes.contains_key(*target))
                .map(|(target, route)| (target.clone(), route.clone())),
        );
        let missing: Vec<_> = saved
            .into_iter()
            .filter(|(target, _)| !panes.contains_key(target))
            .collect();
        let mut hints = HashMap::new();
        if !missing.is_empty() {
            let pending = tokio::task::spawn_blocking(move || {
                let uid = worker_effective_uid();
                missing
                    .into_iter()
                    .filter_map(|(target, route)| {
                        let pane = route.pending_pane(uid?)?;
                        Some((target, route, pane))
                    })
                    .collect::<Vec<_>>()
            })
            .await
            .map_err(|_| HostUnavailable)?;
            for (target, route, pane) in pending {
                panes.insert(target.clone(), pane);
                hints.insert(target, route);
            }
        }
        Ok(hints)
    }

    fn publish_routes(&self, routes: &HashMap<TargetId, Route>, pending: HashMap<TargetId, Route>) {
        *self.pending_routes.lock().unwrap() = pending;
        self.current
            .lock()
            .expect("Claude routes")
            .clone_from(routes);
    }

    pub(super) fn window_evidence(
        &self,
        target: &TargetId,
    ) -> Option<(super::window_pins::Leader, ProcessConversation)> {
        let routes = self.current.lock().expect("Claude routes");
        let route = routes.get(target)?;
        let (window, conversation) = route.claude.as_ref()?;
        Some((window.leader(), conversation.clone()))
    }

    pub(super) fn identities(&self) -> Vec<NativeSessionIdentity> {
        self.current
            .lock()
            .expect("Claude routes")
            .values()
            .filter(|route| !route.conversation_unverified)
            .map(|route| route.identity.clone())
            .collect()
    }

    pub(super) async fn socket(
        &self,
        target: &TargetId,
    ) -> Result<(NativeSocket, NativeSessionIdentity), NativeRouteRejection> {
        use NativeRouteRejection as Rejection;

        let known = self
            .current
            .lock()
            .expect("Claude routes")
            .get(target)
            .cloned()
            .ok_or(Rejection::SocketMissing)?;
        if known.conversation_unverified {
            return Err(Rejection::ObservationUnavailable);
        }
        let current = tokio::task::spawn_blocking(move || {
            let uid = worker_effective_uid().ok_or(Rejection::WorkerIdentityUnavailable)?;
            let mut current = if known.identity.agent_label == "codex" {
                super::native_codex::at(&known.config).and_then(codex_route)
            } else {
                route(&known.config, known.pid, uid)
            }
            .ok_or(Rejection::ForegroundChanged)?;
            if current.start != known.start || current.identity.target != known.identity.target {
                return Err(Rejection::ForegroundChanged);
            }
            if current.identity.agent_label == "codex" {
                if current.pid != known.pid || current.path != known.path {
                    return Err(Rejection::ForegroundChanged);
                }
                current.identity = known.identity;
            }
            Ok(current)
        })
        .await
        .map_err(|_| Rejection::ObservationUnavailable)??;
        Ok((current.socket(), current.identity))
    }
}

impl LocalClaudeStart {
    pub(crate) async fn capture(session: String, mut pid: u32) -> Option<Self> {
        tokio::task::spawn_blocking(move || {
            let uid = worker_effective_uid()?;
            for _ in 0..8 {
                let (start, parent) = process_stamp(pid, uid)?;
                let candidate = Self {
                    pid,
                    start,
                    session: session.clone(),
                };
                if session_start_config(&candidate, uid).is_some() {
                    return Some(candidate);
                }
                pid = parent;
            }
            None
        })
        .await
        .ok()
        .flatten()
    }
}

fn session_start_config(observation: &LocalClaudeStart, uid: u32) -> Option<PathBuf> {
    let LocalClaudeStart {
        pid,
        start,
        session,
    } = observation;
    if process_stamp(*pid, uid)?.0 != *start {
        return None;
    }
    TerminalWindow::foreground(*pid, uid)?;
    let config = claude_process_config(*pid)?;
    let registered = RegisteredConversation::read(&config, *pid, *start, None, uid).ok()?;
    (registered.conversation.session_id == *session).then_some(config)
}

fn observed_panes(routes: &HashMap<TargetId, Route>) -> HashMap<TargetId, PaneObservation> {
    routes
        .iter()
        .map(|(target, route)| (target.clone(), route.pane()))
        .collect()
}

/// The foreground process of each window attached to a shared agent server.
type SharedReceivers = HashMap<TargetId, (u32, NonZeroU64)>;

async fn add_shared_receivers(panes: &mut HashMap<TargetId, PaneObservation>) -> SharedReceivers {
    let mut receivers = HashMap::new();
    for (pane, process) in crate::antigravity::panes().await {
        if let std::collections::hash_map::Entry::Vacant(entry) = panes.entry(pane.target.clone()) {
            receivers.insert(pane.target.clone(), process);
            entry.insert(pane);
        }
    }
    receivers
}

fn follow(
    history: &mut HashMap<(&'static str, String), WindowFollow>,
    routes: &HashMap<TargetId, Route>,
    shared: &SharedReceivers,
    duplicates: &HashSet<String>,
    panes: &mut HashMap<TargetId, PaneObservation>,
    mixed: bool,
) {
    let Some(uid) = worker_effective_uid() else {
        return;
    };
    for (target, pane) in panes {
        let Some(session) = pane.session.as_mut() else {
            continue;
        };
        let managed = routes.get(target).and_then(|route| route.managed.as_ref());
        let (provider, conversation, process, can_follow) = if let Some(foreground) = managed {
            (
                SESSION_KEY,
                session.id.0.as_str(),
                foreground.process,
                foreground.resume.as_deref() == Some(session.id.0.as_str()),
            )
        } else if let Some(process) = shared.get(target) {
            // The scan withholds a conversation that two live windows report.
            (SESSION_KEY, session.id.0.as_str(), *process, true)
        } else if let Some(current) = PlainClaudeSession::parse(&session.id.0)
            .filter(|_| !mixed && session.window_rebind_verified)
        {
            (
                "claude",
                current.conversation,
                (current.pid.get(), current.start),
                true,
            )
        } else {
            continue;
        };
        if duplicates.contains(conversation) {
            continue;
        }
        let Some(window_id) = &pane.window_id else {
            continue;
        };
        session.ended_predecessor = follow_window(
            history,
            (provider, conversation.to_owned()),
            process,
            || EndedWindow {
                destination_alias: None,
                pane_id: target.0.clone(),
                session_id: session.id.0.clone(),
                window_id: window_id.clone(),
            },
            can_follow,
            uid,
        );
        session.window_rebind_verified |= session.ended_predecessor.is_some();
    }
}

/// Processes that alone own a published conversation.
fn conversation_processes(
    routes: &HashMap<TargetId, Route>,
    shared: &SharedReceivers,
    duplicates: &HashSet<String>,
    panes: &HashMap<TargetId, PaneObservation>,
) -> HashMap<TargetId, (u32, NonZeroU64)> {
    panes
        .iter()
        .filter_map(|(target, pane)| {
            pane.session.as_ref()?;
            if let Some(process) = shared.get(target) {
                return Some((target.clone(), *process));
            }
            let route = routes.get(target)?;
            if duplicates.contains(&route.identity.id) {
                return None;
            }
            let process = match &route.managed {
                Some(foreground) => foreground.process,
                None => route.claude.as_ref().map(|_| (route.pid, route.start))?,
            };
            Some((target.clone(), process))
        })
        .collect()
}

struct Updates {
    processes: HashMap<TargetId, (u32, NonZeroU64)>,
    host: PlainClaude,
    mixed: bool,
    #[cfg(target_os = "linux")]
    hangups: HashMap<TargetId, super::terminal::TerminalHangup>,
    routes: HashMap<TargetId, Route>,
    panes: HashMap<TargetId, PaneObservation>,
    pending: VecDeque<ObservationChange>,
}

#[cfg(target_os = "linux")]
fn terminal_hangup(route: &Route) -> Option<super::terminal::TerminalHangup> {
    let uid = worker_effective_uid()?;
    let (window, conversation) = route.claude.as_ref()?;
    super::terminal::TerminalHangup::open(*window, conversation.pid, uid)
}

#[cfg(test)]
tokio::task_local! {
    pub(super) static BEFORE_NATIVE_OBSERVATION_PUBLICATION: Arc<(Notify, Notify)>;
}

impl ObservationUpdates for Updates {
    fn refresh_has_pending_changes(&self) -> bool {
        !self.pending.is_empty()
    }

    fn qualified_foreground_process(&self, target: &TargetId) -> Option<(u32, NonZeroU64)> {
        let route = self.routes.get(target)?;
        route.claude.as_ref().map(|_| (route.pid, route.start))
    }

    fn conversation_process(&self, target: &TargetId) -> Option<(u32, NonZeroU64)> {
        self.processes.get(target).copied()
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
                let (next, duplicates) = self
                    .host
                    .verified_routes(&self.routes)
                    .await
                    .map_err(|_| ContinuityLost::Gap)?;
                let mut current = observed_panes(&next);
                let shared = add_shared_receivers(&mut current).await;
                let pending = self
                    .host
                    .retain_pending(&mut current)
                    .await
                    .map_err(|_| ContinuityLost::Gap)?;
                #[cfg(test)]
                if let Ok(gate) = BEFORE_NATIVE_OBSERVATION_PUBLICATION.try_with(Arc::clone) {
                    gate.0.notify_one();
                    gate.1.notified().await;
                }
                // Keep the last published view while this scan can still be canceled.
                // A hangup supersedes the pane sample, including a retained hint.
                #[cfg(target_os = "linux")]
                let (mut next, mut pending) = (next, pending);
                #[cfg(target_os = "linux")]
                {
                    self.hangups.retain(|target, watch| {
                        if watch.closed() {
                            next.remove(target);
                            current.remove(target);
                            pending.remove(target);
                            self.pending
                                .push_back(ObservationChange::NativeWindowClosed(target.clone()));
                            false
                        } else {
                            true
                        }
                    });
                    for (target, route) in &next {
                        if let std::collections::hash_map::Entry::Vacant(entry) =
                            self.hangups.entry(target.clone())
                            && let Some(watch) = terminal_hangup(route)
                        {
                            entry.insert(watch);
                        }
                    }
                }
                follow(
                    &mut self.host.history.lock().unwrap(),
                    &next,
                    &shared,
                    &duplicates,
                    &mut current,
                    self.mixed,
                );

                let processes = conversation_processes(&next, &shared, &duplicates, &current);
                let owners = std::mem::replace(&mut self.processes, processes);
                self.host.publish_routes(&next, pending);
                self.host.report_rebind_blocks(duplicates);

                let previous = std::mem::replace(&mut self.panes, current);
                self.pending.extend(
                    previous
                        .keys()
                        .filter(|id| !self.panes.contains_key(*id))
                        .cloned()
                        .map(ObservationChange::PaneRemoved),
                );
                self.pending.extend(
                    self.panes
                        .iter()
                        .filter(|(id, pane)| {
                            previous.get(*id) != Some(*pane)
                                || owners.get(*id) != self.processes.get(*id)
                        })
                        .map(|(_, pane)| ObservationChange::PaneUpdated(pane.clone())),
                );
                self.routes = next;
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_stalled_native_codex_probe_does_not_remove_its_window() {
        use futures_util::StreamExt as _;
        use std::os::unix::fs::PermissionsExt as _;

        let directory = tempfile::Builder::new()
            .permissions(std::fs::Permissions::from_mode(0o700))
            .tempdir_in("/tmp")
            .unwrap();
        let socket = directory.path().join("app.sock");
        let listener = tokio::net::UnixListener::bind(&socket).unwrap();
        let (received, initialized) = tokio::sync::oneshot::channel();
        let (release, shutdown) = tokio::sync::oneshot::channel();
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut wire = tokio_tungstenite::accept_async(stream).await.unwrap();
            assert!(wire.next().await.unwrap().unwrap().is_text());
            received.send(()).unwrap();
            let _ = shutdown.await;
        });

        let pid = std::process::id();
        let uid = worker_effective_uid().unwrap();
        let start = process_stamp(pid, uid).unwrap().0;
        let target = TargetId("native-codex-fixture".into());
        let route = Route {
            claude: None,
            managed: Some(ManagedForeground {
                process: (pid, start),
                resume: None,
            }),
            identity: NativeSessionIdentity {
                target: target.clone(),
                binding: SessionId("continuing-conversation".into()),
                agent_label: "codex".into(),
                id: "continuing-conversation".into(),
            },
            config: directory.path().to_owned(),
            path: socket,
            pid,
            start,
            socket_file: (0, 0),
            conversation_unverified: false,
        };
        let previous = HashMap::from([(target.clone(), route.clone())]);
        let candidates = HashMap::from([(target.clone(), route.clone())]);
        let before = observed_panes(&previous);
        assert!(before.contains_key(&target));

        let verified =
            tokio::time::timeout(Duration::from_secs(3), verify_routes(candidates, &previous))
                .await
                .unwrap();
        tokio::time::timeout(Duration::from_secs(1), initialized)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(process_stamp(pid, uid).unwrap().0, start);
        assert!(!server.is_finished(), "the listener is still live");
        release.send(()).unwrap();
        server.await.unwrap();

        let after = observed_panes(&verified);
        assert!(
            after.contains_key(&target),
            "the provider timed out before replying, so emitting PaneRemoved loses a live window"
        );
        assert!(after[&target].session.is_none());
        assert_eq!(after[&target].window_id, before[&target].window_id);
        let host = PlainClaude::default();
        *host.current.lock().unwrap() = verified.clone();
        assert!(host.identities().is_empty());
        assert!(matches!(
            host.socket(&target).await,
            Err(NativeRouteRejection::ObservationUnavailable)
        ));

        // The listener is now closed, so later probes fail immediately.
        let same = HashMap::from([(target.clone(), route.clone())]);
        let still_pending = verify_routes(same, &verified).await;
        assert!(still_pending[&target].conversation_unverified);

        let mut replacement = route;
        replacement.managed.as_mut().unwrap().process.1 =
            NonZeroU64::new(start.get().wrapping_add(1)).unwrap_or(NonZeroU64::MIN);
        let changed = HashMap::from([(target.clone(), replacement)]);
        assert!(verify_routes(changed, &still_pending).await.is_empty());
        assert!(
            verify_routes(HashMap::new(), &still_pending)
                .await
                .is_empty()
        );
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[tokio::test]
    async fn unresponsive_codex_candidates_fit_the_observation_budget() {
        use futures_util::{SinkExt as _, StreamExt as _};
        use std::{
            os::unix::fs::PermissionsExt as _,
            sync::atomic::{AtomicUsize, Ordering},
            time::Instant,
        };
        use tokio_tungstenite::tungstenite::Message;

        let mut stalled_budget_misses = 0;
        for (count, responsive) in [10, 34, 50]
            .into_iter()
            .flat_map(|count| [(count, true), (count, false)])
        {
            let directory = tempfile::Builder::new()
                .permissions(std::fs::Permissions::from_mode(0o700))
                .tempdir_in("/tmp")
                .unwrap();
            let socket = directory.path().join("app.sock");
            let listener = tokio::net::UnixListener::bind(&socket).unwrap();
            let accepted = Arc::new(AtomicUsize::new(0));
            let server = tokio::spawn({
                let accepted = Arc::clone(&accepted);
                async move {
                    let mut peers = tokio::task::JoinSet::new();
                    for _ in 0..count {
                        let (stream, _) = listener.accept().await.unwrap();
                        accepted.fetch_add(1, Ordering::Relaxed);
                        peers.spawn(async move {
                            let mut wire = tokio_tungstenite::accept_async(stream).await.unwrap();
                            let _initialize = wire.next().await.unwrap().unwrap();
                            if responsive {
                                wire.send(Message::Text(r#"{"id":1,"result":{}}"#.into()))
                                    .await
                                    .unwrap();
                                let _initialized = wire.next().await.unwrap().unwrap();
                                let _list = wire.next().await.unwrap().unwrap();
                                wire.send(Message::Text(
                                    r#"{"id":20,"result":{"data":[]}}"#.into(),
                                ))
                                .await
                                .unwrap();
                            } else {
                                let _closed = wire.next().await;
                            }
                        });
                    }
                    while let Some(peer) = peers.join_next().await {
                        peer.unwrap();
                    }
                }
            });
            let pid = std::process::id();
            let uid = worker_effective_uid().unwrap();
            let start = process_stamp(pid, uid).unwrap().0;
            let candidates = (0..count)
                .map(|index| {
                    let target = TargetId(format!("fixture:{index}"));
                    let route = Route {
                        claude: None,
                        managed: None,
                        identity: NativeSessionIdentity {
                            target: target.clone(),
                            binding: SessionId(String::new()),
                            agent_label: "codex".into(),
                            id: String::new(),
                        },
                        config: directory.path().to_owned(),
                        path: socket.clone(),
                        pid,
                        start,
                        socket_file: (0, 0),
                        conversation_unverified: false,
                    };
                    (target, route)
                })
                .collect();
            let began = Instant::now();
            let verified = verify_routes(candidates, &HashMap::new()).await;
            let elapsed = began.elapsed();
            server.abort();
            let _stopped = server.await;
            let checked = accepted.load(Ordering::Relaxed);
            println!(
                "windows={count} responsive={responsive} elapsed_us={} checked={checked} published={}",
                elapsed.as_micros(),
                verified.len()
            );
            assert_eq!(checked, count);
            assert!(verified.is_empty());
            if !responsive && count >= 34 && elapsed >= Duration::from_secs(5) {
                stalled_budget_misses += 1;
            }
        }
        assert_eq!(
            stalled_budget_misses, 0,
            "Codex verification exceeded the observation budget"
        );
    }

    #[test]
    fn cold_seeds_require_one_source_and_an_explicit_codex_resume() {
        let host = PlainClaude::default();
        let source = |pane: &str, session: &str| EndedWindow {
            destination_alias: None,
            pane_id: pane.into(),
            session_id: session.into(),
            window_id: pane.into(),
        };
        let old = source("old", "one");
        let ambiguous = source("unrelated-old", "two");
        let ended = |window| RecordedWindow {
            window,
            process: RecordedProcess::Ended,
            conversation: None,
        };
        host.seed(vec![
            ended(old.clone()),
            ended(ambiguous),
            ended(source("other", "two")),
        ]);

        let process = (std::process::id(), NonZeroU64::MIN);
        let new = || source("new", "one");
        let mut history = host.history.lock().unwrap();
        assert!(!history.contains_key(&(SESSION_KEY, "two".into())));
        let key = (SESSION_KEY, "one".into());
        assert!(follow_window(&mut history, key.clone(), process, new, false, 0).is_none());
        assert_eq!(
            follow_window(&mut history, key, process, new, true, 0).as_deref(),
            Some(&old),
        );
    }

    #[test]
    fn an_ended_terminal_keeps_its_claim_beside_a_stale_adapter_seat() {
        let host = PlainClaude::default();
        let ended = |window: &str| {
            let window = EndedWindow {
                destination_alias: None,
                pane_id: window.into(),
                session_id: format!("session-{window}"),
                window_id: window.into(),
            };
            RecordedWindow {
                window,
                process: RecordedProcess::Ended,
                conversation: Some("one".into()),
            }
        };
        let chosen = host.seed(vec![ended("adapter-window"), ended("tty:old")]);
        let windows: Vec<_> = chosen.iter().map(|seat| &seat.window.window_id).collect();
        assert_eq!(windows, ["tty:old"]);

        // Nothing tells two ended adapter windows apart, so neither seat moves.
        let host = PlainClaude::default();
        assert!(host.seed(vec![ended("first"), ended("second")]).is_empty());
    }

    #[test]
    fn a_shared_conversation_follows_only_its_ended_window() {
        use azami_plugin::worker::TargetKind;

        let uid = worker_effective_uid().unwrap();
        let launch = || {
            let child = std::process::Command::new("/bin/sleep")
                .arg("60")
                .spawn()
                .unwrap();
            let start = process_stamp(child.id(), uid).unwrap().0;
            (child, start)
        };
        let mut history = HashMap::new();
        let mut observe = |target: &str, conversation: &str, process| {
            let target = TargetId(target.into());
            let mut panes = HashMap::from([(
                target.clone(),
                PaneObservation {
                    alternate_target_id: None,
                    kind: TargetKind::AttachedSharedTerminal,
                    window_id: Some(target.0.clone()),
                    target: target.clone(),
                    workspace_id: None,
                    label: None,
                    session: Some(SessionObservation {
                        ended_predecessor: None,
                        window_rebind_verified: false,
                        id: SessionId(conversation.into()),
                        agent_label: Some("shared-agent".into()),
                        activity: None,
                    }),
                },
            )]);
            follow(
                &mut history,
                &HashMap::new(),
                &HashMap::from([(target.clone(), process)]),
                &HashSet::new(),
                &mut panes,
                true,
            );
            let session = panes.remove(&target).unwrap().session.unwrap();
            assert_eq!(
                session.window_rebind_verified,
                session.ended_predecessor.is_some()
            );
            session.ended_predecessor.map(|old| *old)
        };
        let (mut old, old_start) = launch();
        let (mut new, new_start) = launch();
        let old_process = (old.id(), old_start);
        let new_process = (new.id(), new_start);

        assert!(observe("tty:old", "one", old_process).is_none());
        let while_open = observe("tty:new", "one", new_process);
        old.kill().unwrap();
        old.wait().unwrap();
        let another = observe("tty:new", "two", new_process);
        let reopened = observe("tty:new", "one", new_process);
        new.kill().unwrap();
        new.wait().unwrap();

        assert!(while_open.is_none(), "the original window was still open");
        assert!(another.is_none(), "another conversation took the seat");
        assert_eq!(
            reopened,
            Some(EndedWindow {
                destination_alias: None,
                pane_id: "tty:old".into(),
                session_id: "one".into(),
                window_id: "tty:old".into(),
            })
        );
    }

    #[tokio::test]
    async fn startup_hook_learns_a_configuration_after_observation_subscribes() {
        let host = PlainClaude::default();
        let mut subscription = host.observe(false).await.unwrap();
        assert!(subscription.initial.panes.is_empty());
        let directory = tempfile::tempdir_in("/tmp").unwrap();
        let config = directory.path();
        std::fs::create_dir(config.join("sessions")).unwrap();
        let socket = config.join("session.sock");
        let mut terminal = crate::test_terminal::TerminalPeer::spawn_with_config(
            "accept",
            Some(&socket),
            Some(config),
        );
        let pid = terminal.ready()[0];
        let session = "5181e7a3-b2e9-4b9c-bded-360f158dbaaa";
        std::fs::write(
            config.join(format!("sessions/{pid}.json")),
            serde_json::json!({"pid": pid, "sessionId": session, "messagingSocketPath": socket})
                .to_string(),
        )
        .unwrap();

        assert!(host.routes().await.unwrap().is_empty());
        assert!(
            LocalClaudeStart::capture("0f919a62-c170-4906-ae84-95dd553181cc".into(), pid)
                .await
                .is_none()
        );
        let observation = LocalClaudeStart::capture(session.into(), pid)
            .await
            .unwrap();
        host.refresh(observation).await;
        let change = tokio::time::timeout(Duration::from_secs(2), subscription.updates.next())
            .await
            .unwrap()
            .unwrap();
        assert!(matches!(change, ObservationChange::PaneUpdated(pane)
            if pane.session.as_ref().is_some_and(|observed| observed.id.0.ends_with(session))));
    }

    fn register_terminal(
        root: &Path,
        name: &str,
        session: &str,
    ) -> (crate::test_terminal::TerminalPeer, PathBuf) {
        let socket = root.join(name);
        let mut terminal = crate::test_terminal::TerminalPeer::spawn_with_config(
            "accept",
            Some(&socket),
            Some(root),
        );
        let pid = terminal.ready()[0];
        let record = root.join(format!("sessions/{pid}.json"));
        std::fs::write(
            &record,
            serde_json::json!({"pid": pid, "sessionId": session, "messagingSocketPath": socket})
                .to_string(),
        )
        .unwrap();
        (terminal, record)
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn a_pty_hangup_supersedes_a_pending_terminal_sample() {
        use crate::claude::terminal::TerminalHangup;

        let session = "5181e7a3-b2e9-4b9c-bded-360f158dbaaa";
        for close_before_scan in [true, false] {
            let root = tempfile::tempdir_in("/tmp").unwrap();
            std::fs::create_dir(root.path().join("sessions")).unwrap();
            let (mut terminal, registration) = register_terminal(root.path(), "peer.sock", session);
            let host = PlainClaude::from_test_config(root.path().to_owned());
            let mut subscription = host.observe(false).await.unwrap();
            let original = &subscription.initial.panes[0];
            let pid = terminal.child.id();
            let uid = worker_effective_uid().unwrap();
            let start = process_stamp(pid, uid).unwrap().0;
            let window = TerminalWindow::foreground(pid, uid).unwrap();
            let watcher = TerminalHangup::open(window, pid, uid).unwrap();
            let mut close = || {
                drop(terminal.master.take());
                assert!(watcher.closed());
                assert_eq!(process_stamp(pid, uid).unwrap().0, start);
                assert!(!window.still_hosts(pid, uid, start));
            };
            std::fs::rename(&registration, root.path().join("hidden-registration")).unwrap();
            if close_before_scan {
                close();
            }
            host.changed.notify_one();
            let gate = Arc::new((Notify::new(), Notify::new()));
            let (change, ()) = tokio::time::timeout(Duration::from_secs(5), async {
                tokio::join!(
                    BEFORE_NATIVE_OBSERVATION_PUBLICATION
                        .scope(gate.clone(), subscription.updates.next()),
                    async {
                        gate.0.notified().await;
                        if !close_before_scan {
                            close();
                        }
                        gate.1.notify_one();
                    },
                )
            })
            .await
            .unwrap();
            assert_eq!(
                change.unwrap(),
                ObservationChange::NativeWindowClosed(original.target.clone()),
                "a confirmed PTY hangup must supersede a pending sample before it is published",
            );
            assert!(
                !host
                    .pending_routes
                    .lock()
                    .unwrap()
                    .contains_key(&original.target)
            );
            if subscription.updates.refresh_has_pending_changes() {
                assert_eq!(
                    subscription.updates.next().await.unwrap(),
                    ObservationChange::PaneRemoved(original.target.clone()),
                );
            }
        }
    }

    #[tokio::test]
    async fn a_canceled_intermediate_terminal_does_not_replace_the_published_predecessor() {
        let root = tempfile::tempdir_in("/tmp").unwrap();
        std::fs::create_dir(root.path().join("sessions")).unwrap();
        let session = "5181e7a3-b2e9-4b9c-bded-360f158dbaaa";
        let (first, _) = register_terminal(root.path(), "first.sock", session);
        let host = PlainClaude::from_test_config(root.path().to_owned());
        let mut subscription = host.observe(false).await.unwrap();
        let original = subscription.initial.panes[0].clone();
        drop(first);
        let (intermediate, _) = register_terminal(root.path(), "intermediate.sock", session);
        let gate = Arc::new((Notify::new(), Notify::new()));
        host.changed.notify_one();
        tokio::time::timeout(Duration::from_secs(5), async {
            tokio::select! {
                change = BEFORE_NATIVE_OBSERVATION_PUBLICATION.scope(gate.clone(), subscription.updates.next()) =>
                    panic!("the intermediate terminal published before cancellation: {change:?}"),
                () = gate.0.notified() => {}
            }
        }).await.unwrap();

        drop(intermediate);
        let (_last, _) = register_terminal(root.path(), "last.sock", session);
        host.changed.notify_one();
        let ended = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if let ObservationChange::PaneUpdated(pane) =
                    subscription.updates.next().await.unwrap()
                    && let Some(session) = pane.session
                {
                    break session
                        .ended_predecessor
                        .expect("the new window must prove the old window ended");
                }
            }
        })
        .await
        .unwrap();
        assert_eq!(ended.pane_id, original.target.0);
        assert_eq!(Some(ended.window_id), original.window_id);
        assert_eq!(ended.session_id, original.session.unwrap().id.0);
    }

    #[tokio::test]
    async fn a_conversation_is_reported_again_once_one_process_owns_it() {
        let root = tempfile::tempdir_in("/tmp").unwrap();
        std::fs::create_dir(root.path().join("sessions")).unwrap();
        let session = "5181e7a3-b2e9-4b9c-bded-360f158dbaaa";
        let (_first, _) = register_terminal(root.path(), "first.sock", session);
        let (second, _) = register_terminal(root.path(), "second.sock", session);
        let host = PlainClaude::from_test_config(root.path().to_owned());
        let mut subscription = host.observe(false).await.unwrap();
        let panes = &subscription.initial.panes;
        assert_eq!(panes.len(), 2);
        for pane in panes {
            assert!(
                subscription
                    .updates
                    .conversation_process(&pane.target)
                    .is_none()
            );
        }

        drop(second);
        host.changed.notify_one();
        let target = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if let ObservationChange::PaneUpdated(pane) =
                    subscription.updates.next().await.unwrap()
                {
                    break pane.target;
                }
            }
        })
        .await
        .expect("the remaining process must report its conversation again");
        assert!(subscription.updates.conversation_process(&target).is_some());
    }

    #[tokio::test]
    async fn an_unreadable_registration_does_not_remove_a_live_plain_terminal() {
        let root = tempfile::tempdir_in("/tmp").unwrap();
        let sessions = root.path().join("sessions");
        std::fs::create_dir(&sessions).unwrap();
        let session = "5181e7a3-b2e9-4b9c-bded-360f158dbaaa";
        let (terminal, record) = register_terminal(root.path(), "first.sock", session);
        let host = PlainClaude::from_test_config(root.path().to_owned());
        let mut subscription = host.observe(false).await.unwrap();
        let [original] = subscription.initial.panes.as_slice() else {
            panic!("the original terminal was not observed");
        };
        let original = original.clone();
        let hidden = root.path().join("hidden-registration");
        std::fs::rename(&record, &hidden).unwrap();
        let marker = "0f919a62-c170-4906-ae84-95dd553181cc";
        let (_other, _) = register_terminal(root.path(), "marker.sock", marker);
        host.changed.notify_one();

        let other = tokio::time::timeout(Duration::from_secs(5), async {
            let mut pending = false;
            let mut other = None;
            loop {
                match subscription.updates.next().await.unwrap() {
                    ObservationChange::PaneRemoved(target) if target == original.target => {
                        panic!("one missed scan removed the live terminal");
                    }
                    ObservationChange::PaneUpdated(pane) if pane.target == original.target => {
                        assert!(pane.session.is_none(), "the pending pane exposed a session");
                        assert_eq!(pane.window_id, original.window_id);
                        pending = true;
                    }
                    ObservationChange::PaneUpdated(pane)
                        if pane
                            .session
                            .as_ref()
                            .is_some_and(|seen| seen.id.0.ends_with(marker)) =>
                    {
                        other = Some(pane.target);
                    }
                    _ => {}
                }
                if pending && let Some(target) = other.take() {
                    break target;
                }
            }
        })
        .await
        .expect(
            "one scan should keep the original pending and independently verify the other terminal",
        );

        assert!(
            subscription
                .updates
                .qualified_foreground_process(&original.target)
                .is_none()
        );
        assert!(matches!(
            host.socket(&original.target).await,
            Err(NativeRouteRejection::SocketMissing)
        ));
        assert!(host.socket(&other).await.is_ok());

        drop(subscription);
        let mut subscription = host.observe(false).await.unwrap();
        assert!(
            subscription.initial.panes.iter().any(|pane| {
                pane.target == original.target
                    && pane.window_id == original.window_id
                    && pane.session.is_none()
            }),
            "the first snapshot after resubscribing removed the live pending terminal"
        );
        assert!(
            subscription
                .updates
                .qualified_foreground_process(&original.target)
                .is_none()
        );

        let next = async |updates: &mut Box<dyn ObservationUpdates>| {
            tokio::time::timeout(Duration::from_secs(5), updates.next())
                .await
                .unwrap()
                .unwrap()
        };
        std::fs::rename(&hidden, &record).unwrap();
        host.changed.notify_one();
        assert_eq!(
            next(&mut subscription.updates).await,
            ObservationChange::PaneUpdated(original.clone())
        );

        let changed = "fa069486-6301-4cb8-8d08-4570a8817561";
        let mut registration: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&record).unwrap()).unwrap();
        registration["sessionId"] = serde_json::json!(changed);
        let socket = registration["messagingSocketPath"].clone();
        let unverified_socket = root.path().join("not-a-socket");
        std::fs::write(&unverified_socket, "").unwrap();
        registration["messagingSocketPath"] = serde_json::json!(unverified_socket);
        std::fs::write(&record, registration.to_string()).unwrap();
        host.changed.notify_one();
        assert_eq!(
            next(&mut subscription.updates).await,
            ObservationChange::PaneRemoved(original.target.clone())
        );

        registration["messagingSocketPath"] = socket;
        std::fs::write(&record, registration.to_string()).unwrap();
        host.changed.notify_one();
        assert!(matches!(
            next(&mut subscription.updates).await,
            ObservationChange::PaneUpdated(pane)
                if pane.target == original.target
                    && pane.session.as_ref().is_some_and(|seen| seen.id.0.ends_with(changed))
        ));

        // The registration can also disappear before the old subscription notices.
        std::fs::rename(&record, &hidden).unwrap();
        drop(subscription);
        let mut subscription = host.observe(false).await.unwrap();
        assert!(subscription.initial.panes.iter().any(|pane| {
            pane.target == original.target
                && pane.window_id == original.window_id
                && pane.session.is_none()
        }));
        drop(terminal);
        host.changed.notify_one();
        assert!(matches!(
            next(&mut subscription.updates).await,
            ObservationChange::PaneRemoved(target) | ObservationChange::NativeWindowClosed(target)
                if target == original.target
        ));
        assert!(host.socket(&other).await.is_ok());
    }

    #[tokio::test]
    async fn removed_learned_config_directories_stop_accumulating() {
        let root = tempfile::tempdir().unwrap();
        let keep = root.path().join("keep");
        std::fs::create_dir(&keep).unwrap();
        let configured = root.path().join("configured");
        let host = PlainClaude {
            configured: Some(configured.clone()),
            ..Default::default()
        };
        host.configs.lock().unwrap().insert(keep.clone());
        let mut counts = Vec::new();
        for index in 0..4 {
            let config = root.path().join(format!("temporary-{index}"));
            std::fs::create_dir(&config).unwrap();
            host.configs.lock().unwrap().insert(config.clone());
            host.routes().await.unwrap();
            std::fs::remove_dir(&config).unwrap();
            host.routes().await.unwrap();
            counts.push(host.configs.lock().unwrap().len());
        }
        assert_eq!(counts, [1, 1, 1, 1]);
        assert!(host.configs.lock().unwrap().contains(&keep));
        assert_eq!(host.configured.as_deref(), Some(configured.as_path()));
    }

    #[tokio::test]
    #[ignore = "measures CPU with 30 disposable foreground terminal processes"]
    async fn measure_thirty_terminal_routes() {
        use nix::sys::{
            resource::{UsageWho, getrusage},
            time::TimeValLike as _,
        };
        use std::time::Instant;

        const PASSES: usize = 100;
        const WINDOWS: usize = 30;
        let directory = tempfile::tempdir_in("/tmp").unwrap();
        let sessions = directory.path().join("sessions");
        std::fs::create_dir(&sessions).unwrap();
        let mut terminals = Vec::new();
        for index in 0..WINDOWS {
            let socket = directory.path().join(format!("{index}.sock"));
            let mut terminal = crate::test_terminal::TerminalPeer::spawn("accept", Some(&socket));
            let pid = terminal.ready()[0];
            std::fs::write(sessions.join(format!("{pid}.json")), serde_json::json!({
                "pid": pid, "sessionId": format!("fixture-{index}"), "messagingSocketPath": socket
            }).to_string()).unwrap();
            terminals.push(terminal);
        }

        let host = PlainClaude {
            configs: Arc::new(Mutex::new(HashSet::from([directory.path().to_owned()]))),
            ..PlainClaude::default()
        };
        let (warm, _) = host.verified_routes(&HashMap::new()).await.unwrap();
        let target = warm
            .values()
            .find(|route| route.identity.id == "fixture-0")
            .unwrap();
        let cpu = || {
            let usage = getrusage(UsageWho::RUSAGE_SELF).unwrap();
            usage.user_time().num_microseconds() + usage.system_time().num_microseconds()
        };
        let mut scans = Vec::new();
        for _ in 0..2 {
            let started = Instant::now();
            let before = cpu();
            for _ in 0..PASSES {
                assert_eq!(host.verified_routes(&warm).await.unwrap().0.len(), WINDOWS);
            }
            scans.push((cpu() - before, started.elapsed().as_micros()));
        }
        let started = Instant::now();
        let before = cpu();
        for _ in 0..PASSES {
            let (_, current) = host.socket(&target.identity.target).await.unwrap();
            assert_eq!(current, target.identity);
        }
        let targeted = (cpu() - before, started.elapsed().as_micros());
        for mut terminal in terminals {
            drop(terminal.input());
            assert!(terminal.child.wait().unwrap().success());
        }
        assert_eq!(warm.len(), WINDOWS);
        println!(
            "windows={WINDOWS} passes={PASSES} cpu_us_wall_us scans={scans:?} targeted={targeted:?}"
        );
    }
}
