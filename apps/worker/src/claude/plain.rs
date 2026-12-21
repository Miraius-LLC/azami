//! Stock Claude Code in an ordinary controlling terminal.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    io::ErrorKind,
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
    ProcessConversation, claude_process_config, claude_process_config_in_home, parent_process,
    process_ids, process_stamp, read_claude_registration, verify_claude_peer,
    verify_registered_socket, worker_effective_uid,
};

#[derive(Clone, Default)]
pub(super) struct PlainClaude {
    configs: Arc<Mutex<HashSet<PathBuf>>>,
    configured: Option<PathBuf>,
    home: Option<PathBuf>,
    current: Arc<Mutex<HashMap<TargetId, Route>>>,
    changed: Arc<Notify>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Route {
    identity: NativeSessionIdentity,
    config: PathBuf,
    path: PathBuf,
    conversation: ProcessConversation,
    #[cfg(target_os = "linux")]
    window: TerminalWindow,
    socket_file: (u64, u64),
}

impl Route {
    fn pane(&self) -> PaneObservation {
        PaneObservation {
            target: self.identity.target.clone(),
            window_id: Some(self.identity.target.0.clone()),
            label: Some(format!("Claude Code ({})", self.conversation.pid)),
            session: Some(SessionObservation {
                window_rebind_verified: false,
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
        verify_claude_peer(&peer, self.conversation.pid, uid)
    }

    fn socket(&self) -> NativeSocket {
        NativeSocket {
            path: self.path.clone(),
            process_id: self.conversation.pid,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            process_generation: self.conversation.generation,
            #[cfg(target_os = "macos")]
            identity: self.identity.clone(),
        }
    }
}

fn route(config: &Path, pid: u32, uid: u32) -> Option<Route> {
    let start = process_stamp(pid, uid)?.0;
    let window = TerminalWindow::foreground(pid, uid)?;
    let target = TargetId(window.id());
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
            id: registration.session_id.clone(),
            target,
        },
        config: config.to_owned(),
        path: path.clone(),
        conversation: registration.conversation(start),
        #[cfg(target_os = "linux")]
        window,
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
                        let (registration, modified) =
                            read_claude_registration(&config, pid, uid).ok()?;
                        let path = registration.messaging_socket_path.as_deref()?;
                        verify_registered_socket(&registration, modified, path, uid).ok()?;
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
                            if existing.conversation.pid != route.conversation.pid
                                || existing.conversation.generation != route.conversation.generation
                            {
                                ambiguous.insert(entry.key().clone());
                            }
                        }
                    }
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
    ) -> Result<HashMap<TargetId, Route>, HostUnavailable> {
        let candidates = self.routes().await?;
        let mut verified = HashMap::with_capacity(candidates.len());
        for (target, route) in candidates {
            if previous.get(&target) == Some(&route) || route.verify_peer().await.is_ok() {
                verified.insert(target, route);
            }
        }
        self.current
            .lock()
            .expect("Claude routes")
            .clone_from(&verified);
        Ok(verified)
    }

    pub(super) fn observe(
        &self,
    ) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>> {
        Box::pin(async move {
            self.recover_configs().await?;
            let routes = self.verified_routes(&HashMap::new()).await?;
            let panes = routes.values().map(Route::pane).collect();
            #[cfg(target_os = "linux")]
            let hangups = routes
                .iter()
                .filter_map(|(target, route)| {
                    terminal_hangup(route).map(|watch| (target.clone(), watch))
                })
                .collect();
            Ok(ObservationSubscription {
                initial: ObservationSnapshot { panes },
                updates: Box::new(Updates {
                    host: self.clone(),
                    #[cfg(target_os = "linux")]
                    hangups,
                    routes,
                    pending: VecDeque::new(),
                }),
            })
        })
    }

    pub(super) fn identities(&self) -> Vec<NativeSessionIdentity> {
        self.current
            .lock()
            .expect("Claude routes")
            .values()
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
        let current = tokio::task::spawn_blocking(move || {
            let uid = worker_effective_uid().ok_or(Rejection::WorkerIdentityUnavailable)?;
            let current = route(&known.config, known.conversation.pid, uid)
                .ok_or(Rejection::ForegroundChanged)?;
            if current.conversation.generation != known.conversation.generation
                || current.identity.target != known.identity.target
            {
                return Err(Rejection::ForegroundChanged);
            }
            Ok(current)
        })
        .await
        .map_err(|_| Rejection::ObservationUnavailable)??;
        Ok((current.socket(), current.identity))
    }
}

struct Updates {
    host: PlainClaude,
    #[cfg(target_os = "linux")]
    hangups: HashMap<TargetId, super::terminal::TerminalHangup>,
    routes: HashMap<TargetId, Route>,
    pending: VecDeque<ObservationChange>,
}

#[cfg(target_os = "linux")]
fn terminal_hangup(route: &Route) -> Option<super::terminal::TerminalHangup> {
    let uid = worker_effective_uid()?;
    super::terminal::TerminalHangup::open(route.window, route.conversation.pid, uid)
}

impl ObservationUpdates for Updates {
    fn qualified_foreground_process(&self, target: &TargetId) -> Option<(u32, NonZeroU64)> {
        let route = self.routes.get(target)?;
        Some((route.conversation.pid, route.conversation.generation))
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
                #[cfg(target_os = "linux")]
                {
                    self.hangups.retain(|target, watch| {
                        if watch.closed() {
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

#[cfg(test)]
mod tests {
    use super::*;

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
        use std::{
            io::{BufRead as _, BufReader, Write as _},
            process::{Command, Stdio},
            time::Instant,
        };

        const PASSES: usize = 100;
        const WINDOWS: usize = 30;
        let directory = tempfile::tempdir_in("/tmp").unwrap();
        let script = r#"
import json
import os
from pathlib import Path
import pty
import signal
import socket
import sys
import time

root, count = Path(sys.argv[1]), int(sys.argv[2])
sessions = root / "sessions"
sessions.mkdir()
terminals = []
try:
    for index in range(count):
        pid, terminal = pty.fork()
        if pid == 0:
            endpoint = root / f"{index}.sock"
            with socket.socket(socket.AF_UNIX) as listener:
                listener.bind(str(endpoint))
                listener.listen()
                (sessions / f"{os.getpid()}.json").write_text(json.dumps({
                    "pid": os.getpid(), "sessionId": f"fixture-{index}",
                    "messagingSocketPath": str(endpoint)
                }))
                while True:
                    peer, _ = listener.accept()
                    peer.close()
        terminals.append((pid, terminal))
    deadline = time.monotonic() + 10
    while len(list(sessions.iterdir())) != count:
        if time.monotonic() >= deadline:
            raise RuntimeError("registrations incomplete")
        time.sleep(0.01)
    print("ready", flush=True)
    sys.stdin.buffer.read(1)
finally:
    for pid, terminal in terminals:
        os.kill(pid, signal.SIGTERM)
        os.waitpid(pid, 0)
        os.close(terminal)
"#;
        let mut fixture = Command::new("python3")
            .args(["-c", script])
            .arg(directory.path())
            .arg(WINDOWS.to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = fixture.stdin.take().unwrap();
        let mut output = BufReader::new(fixture.stdout.take().unwrap());
        let mut ready = String::new();
        output.read_line(&mut ready).unwrap();

        let host = PlainClaude {
            configs: Arc::new(Mutex::new(HashSet::from([directory.path().to_owned()]))),
            ..PlainClaude::default()
        };
        let warm = host.verified_routes(&HashMap::new()).await.unwrap();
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
                assert_eq!(host.verified_routes(&warm).await.unwrap().len(), WINDOWS);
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
        input.write_all(b"\n").unwrap();
        drop(input);
        assert!(fixture.wait().unwrap().success());
        assert_eq!(ready.trim(), "ready");
        assert_eq!(warm.len(), WINDOWS);
        println!(
            "windows={WINDOWS} passes={PASSES} cpu_us_wall_us scans={scans:?} targeted={targeted:?}"
        );
    }
}
