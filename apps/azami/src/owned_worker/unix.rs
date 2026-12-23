//! Verify a Unix owned launch against local processes and terminal facts.

use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    io::ErrorKind,
    num::NonZeroU64,
    os::unix::fs::MetadataExt as _,
    sync::{Arc, Mutex},
    time::Duration,
};

use azami_plugin::{
    HostFuture, HostUnavailable, TargetId, WorkerHost,
    unix_process::{process_stamp, worker_effective_uid},
    worker::{OwnedLaunch, TerminalForeground},
};
use rustix::process::{Pid, getsid};
use tokio::{
    io::AsyncWriteExt as _,
    net::UnixStream,
    sync::watch,
    time::{sleep, timeout},
};

pub(super) type PaneLaunches = BTreeMap<String, OwnedLaunch>;
pub(super) type Foreground = Arc<
    dyn Fn(TargetId, u32) -> HostFuture<'static, Result<TerminalForeground, HostUnavailable>>
        + Send
        + Sync,
>;
const CHECK_BUDGET: Duration = Duration::from_millis(500);
const RECHECK_INTERVAL: Duration = Duration::from_secs(1);
const PREVIOUS_OWNER_LIMIT: usize = 128;

pub(super) struct Launches {
    executable: (u64, u64),
    foreground: Foreground,
    windows: Arc<dyn WorkerHost>,
    panes: watch::Sender<PaneLaunches>,
    // One registration per live launcher. A disconnected owner cannot return
    // with the same process, even if it still knows the old launch ID.
    used: Mutex<HashMap<u32, NonZeroU64>>,
    callers: Mutex<HashMap<TargetId, (OwnedLaunch, OwnedLaunchVerifier)>>,
    previous: Mutex<VecDeque<WindowOwner>>,
    restarts: Mutex<Vec<RestartRecord>>,
}

struct WindowOwner {
    pane: TargetId,
    window: String,
    launch: [u8; 16],
    owner: Process,
    provider: Process,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct RestartRecord {
    node: String,
    origin: String,
    pane: String,
    window: String,
    launch: [u8; 16],
    generation: String,
    boot: u64,
    issued: u64,
    peers: Peers,
}

impl RestartRecord {
    fn pending(&self) -> bool {
        sysinfo::System::boot_time().is_ok_and(|boot| self.boot == boot)
            && azami_client::suspend_aware_now()
                .and_then(|now| now.as_secs().checked_sub(self.issued))
                .is_some_and(|age| age < 60)
    }
}

impl Launches {
    pub(super) fn new(
        executable: &std::fs::File,
        foreground: Foreground,
        windows: Arc<dyn WorkerHost>,
    ) -> Result<Self, HostUnavailable> {
        let file = executable.metadata().map_err(|_| HostUnavailable)?;
        Ok(Self {
            executable: (file.dev(), file.ino()),
            foreground,
            windows,
            panes: watch::Sender::default(),
            used: Mutex::default(),
            callers: Mutex::default(),
            previous: Mutex::default(),
            restarts: Mutex::default(),
        })
    }

    pub(super) fn subscribe(&self) -> watch::Receiver<PaneLaunches> {
        self.panes.subscribe()
    }

    pub(super) fn prepare_restart(
        &self,
        node: &str,
        origin: &str,
        generation: &str,
        close_admission: impl FnOnce(),
    ) {
        if !crate::worker_service::take_owned_restart_request() {
            return;
        }
        let Some(issued) = azami_client::suspend_aware_now() else {
            return;
        };
        let Ok(boot) = sysinfo::System::boot_time() else {
            return;
        };
        let records = self
            .callers
            .lock()
            .expect("owned terminal callers")
            .iter()
            .filter_map(|(pane, (launch, verifier))| {
                if launch.connection_generation.as_ref() != generation || !verifier.peers.current()
                {
                    return None;
                }
                #[cfg(target_os = "macos")]
                verifier.peers.pinned?;
                Some(RestartRecord {
                    node: node.to_owned(),
                    origin: origin.to_owned(),
                    pane: pane.0.clone(),
                    window: verifier.launch_window.clone()?,
                    launch: launch.id,
                    generation: generation.to_owned(),
                    boot,
                    issued: issued.as_secs(),
                    peers: verifier.peers,
                })
            })
            .collect::<Vec<_>>();
        close_admission();
        if let Ok(bytes) = serde_json::to_vec(&records) {
            let _ = crate::worker_service::save_owned_restart_records(&bytes);
        }
    }

    pub(super) async fn caller(&self, stream: &UnixStream) -> Option<(String, String, String)> {
        let uid = worker_effective_uid()?;
        let peer = Process::from_peer(stream, uid)?;
        let (target, launch, verifier) = {
            let callers = self.callers.lock().expect("owned terminal callers");
            let mut entries = callers
                .iter()
                .filter(|(_, (_, verifier))| peer.below(verifier.peers.provider, uid));
            let (target, (launch, verifier)) = entries.next()?;
            if entries.next().is_some() {
                return None;
            }
            (target.clone(), launch.clone(), verifier.clone())
        };
        if !verifier.verify().await
            || !peer.below(verifier.peers.provider, uid)
            || self.panes.borrow().get(&target.0) != Some(&launch)
        {
            return None;
        }
        Some((
            target.0,
            azami_client::OwnedSessionProvider::Codex.session_id(&hex::encode(launch.id)),
            launch.connection_generation.to_string(),
        ))
    }

    fn publish(
        &self,
        pane: &TargetId,
        mut launch: OwnedLaunch,
        peers: Peers,
        window: Option<String>,
    ) -> Result<Registration<'_>, HostUnavailable> {
        let Peers { owner, uid, .. } = peers;
        let mut used = self.used.lock().expect("owned launch registration");
        used.retain(|&pid, generation| {
            process_stamp(pid, uid).is_some_and(|(current, _)| current == *generation)
        });
        if used.contains_key(&owner.pid) || self.panes.borrow().contains_key(&pane.0) {
            return Err(HostUnavailable);
        }
        if let Some(window) = window {
            launch.ended_launch_id = self.remember_owner(
                WindowOwner {
                    pane: pane.clone(),
                    window,
                    launch: launch.id,
                    owner,
                    provider: peers.provider,
                },
                uid,
            );
        }
        let inserted = self.panes.send_if_modified(|panes| {
            if panes.contains_key(&pane.0) {
                return false;
            }
            panes.insert(pane.0.clone(), launch.clone());
            true
        });
        if !inserted {
            return Err(HostUnavailable);
        }
        used.insert(owner.pid, owner.birth);
        Ok(Registration {
            launches: self,
            pane: pane.clone(),
            launch,
            live: watch::channel(true).0,
        })
    }

    fn remember_owner(&self, current: WindowOwner, uid: u32) -> Option<[u8; 16]> {
        let mut previous = self.previous.lock().expect("owned window history");
        let ended = previous
            .iter()
            .position(|old| old.pane == current.pane)
            .and_then(|index| previous.remove(index))
            .filter(|old| {
                old.window == current.window
                    && old.launch != current.launch
                    && old.owner.ended(uid)
                    && old.provider.ended(uid)
            })
            .map(|old| old.launch);
        if previous.len() == PREVIOUS_OWNER_LIMIT {
            previous.pop_front();
        }
        previous.push_back(current);
        ended
    }
}

struct Registration<'a> {
    launches: &'a Launches,
    pane: TargetId,
    launch: OwnedLaunch,
    live: watch::Sender<bool>,
}

impl Drop for Registration<'_> {
    fn drop(&mut self) {
        self.live.send_replace(false);
        self.launches
            .callers
            .lock()
            .expect("owned terminal callers")
            .remove(&self.pane);
        self.launches.panes.send_if_modified(|panes| {
            if panes.get(&self.pane.0) != Some(&self.launch) {
                return false;
            }
            panes.remove(&self.pane.0);
            true
        });
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
struct Process {
    pid: u32,
    birth: NonZeroU64,
    parent: u32,
}

impl Process {
    fn read(pid: u32, uid: u32) -> Option<Self> {
        let (birth, parent) = process_stamp(pid, uid)?;
        Some(Self { pid, birth, parent })
    }

    fn from_peer(stream: &UnixStream, uid: u32) -> Option<Self> {
        let peer = stream.peer_cred().ok()?;
        if peer.uid() != uid {
            return None;
        }
        Self::read(peer.pid()?.try_into().ok()?, uid)
    }

    fn ended(self, uid: u32) -> bool {
        if let Some((birth, _)) = process_stamp(self.pid, uid) {
            return birth != self.birth;
        }
        i32::try_from(self.pid).is_ok_and(|pid| {
            nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid), None)
                == Err(nix::errno::Errno::ESRCH)
        })
    }

    fn session(self) -> Option<Pid> {
        getsid(Some(Pid::from_raw(self.pid.try_into().ok()?)?)).ok()
    }

    fn below(self, ancestor: Self, uid: u32) -> bool {
        let mut current = self;
        // Bound the process walk even if a process changes parents mid-read.
        for _ in 0..16 {
            if current.parent <= 1 || current.parent == current.pid {
                return false;
            }
            let Some(parent) = Self::read(current.parent, uid) else {
                return false;
            };
            if parent.birth > current.birth {
                return false;
            }
            if parent == ancestor {
                return true;
            }
            current = parent;
        }
        false
    }
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
struct Peers {
    uid: u32,
    owner: Process,
    provider: Process,
    tool: Process,
    executable: (u64, u64),
    provider_image: (u64, u64),
    #[cfg(target_os = "macos")]
    pinned: Option<[i32; 2]>,
}

#[cfg(target_os = "linux")]
fn process_images_match<const N: usize>(processes: [(u32, (u64, u64)); N]) -> bool {
    processes.into_iter().all(|(pid, expected)| {
        std::fs::metadata(format!("/proc/{pid}/exe"))
            .is_ok_and(|file| (file.dev(), file.ino()) == expected)
    })
}

#[cfg(target_os = "macos")]
fn process_images_match<const N: usize>(processes: [(u32, (u64, u64)); N]) -> bool {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

    let ids = processes.map(|(pid, _)| Pid::from_u32(pid));
    let Ok(mut system) = System::new() else {
        return false;
    };
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&ids),
        true,
        ProcessRefreshKind::nothing().with_exe(UpdateKind::Always),
    );
    ids.into_iter().zip(processes).all(|(id, (_, expected))| {
        system
            .process(id)
            .and_then(sysinfo::Process::exe)
            .and_then(|path| std::fs::metadata(path).ok())
            .is_some_and(|file| (file.dev(), file.ino()) == expected)
    })
}

#[cfg(target_os = "macos")]
fn pinned_image_matches(pid: u32, fd: i32, image: (u64, u64)) -> bool {
    use proc_pidinfo::{Fd, Pid, VnodeFdInfo, proc_pidfdinfo};

    // The vnode stays identifiable after the path is atomically replaced.
    // Checking the close-on-exec flag excludes an in-place process exec.
    const PROC_FP_CLEXEC: u32 = 2;
    proc_pidfdinfo::<VnodeFdInfo>(Pid(pid), Fd(fd))
        .ok()
        .flatten()
        .is_some_and(|info| {
            info.pfi.fi_status & PROC_FP_CLEXEC != 0
                && (
                    u64::from(info.pvi.vi_stat.vst_dev),
                    info.pvi.vi_stat.vst_ino,
                ) == image
        })
}

#[cfg(target_os = "macos")]
fn image_pin(pid: u32, image: (u64, u64)) -> Option<i32> {
    use proc_pidinfo::{Pid, ProcFDInfo, ProcFDType, proc_pidinfo_list};

    proc_pidinfo_list::<ProcFDInfo>(Pid(pid))
        .ok()?
        .into_iter()
        .filter(|fd| fd.fd_type().is_ok_and(|kind| kind == ProcFDType::VNODE))
        .map(|fd| fd.proc_fd.0)
        .find(|&fd| pinned_image_matches(pid, fd, image))
}

impl Peers {
    fn read(
        owner: &UnixStream,
        provider_pid: u32,
        tool: &UnixStream,
        executable: (u64, u64),
        provider_image: (u64, u64),
    ) -> Option<Self> {
        let uid = worker_effective_uid()?;
        let owner = Process::from_peer(owner, uid)?;
        let provider = Process::read(provider_pid, uid)?;
        let tool = Process::from_peer(tool, uid)?;
        let peers = Self {
            uid,
            owner,
            provider,
            tool,
            executable,
            provider_image,
            #[cfg(target_os = "macos")]
            pinned: None,
        };
        if !peers.current() {
            return None;
        }
        #[cfg(target_os = "macos")]
        let peers = Self {
            pinned: image_pin(owner.pid, executable)
                .zip(image_pin(tool.pid, executable))
                .map(|(owner, tool)| [owner, tool]),
            ..peers
        };
        Some(peers)
    }

    fn current(&self) -> bool {
        self.owner.session().is_some_and(|session| {
            self.provider.session() == Some(session) && self.tool.session() == Some(session)
        }) && self.provider.below(self.owner, self.uid)
            && self.tool.below(self.provider, self.uid)
            && self.images_match()
            && [self.owner, self.provider, self.tool]
                .into_iter()
                .all(|p| Process::read(p.pid, self.uid) == Some(p))
    }

    fn images_match(&self) -> bool {
        #[cfg(target_os = "macos")]
        if let Some([owner, tool]) = self.pinned {
            return pinned_image_matches(self.owner.pid, owner, self.executable)
                && pinned_image_matches(self.tool.pid, tool, self.executable)
                && process_images_match([(self.provider.pid, self.provider_image)]);
        }
        process_images_match([
            (self.owner.pid, self.executable),
            (self.tool.pid, self.executable),
            (self.provider.pid, self.provider_image),
        ])
    }
}

/// Recheck the same process chain and terminal foreground at a tool boundary.
#[derive(Clone)]
pub(super) struct OwnedLaunchVerifier {
    foreground: Foreground,
    windows: Arc<dyn WorkerHost>,
    pane: TargetId,
    peers: Peers,
    instance: (u32, NonZeroU64),
    launch_window: Option<String>,
}

async fn foreground_instance(
    foreground: &Foreground,
    pane: &TargetId,
    owner: u32,
) -> Result<(u32, NonZeroU64), HostUnavailable> {
    let facts = timeout(CHECK_BUDGET, foreground(pane.clone(), owner))
        .await
        .map_err(|_| HostUnavailable)??;
    if !facts.pids.contains(&owner) {
        return Err(HostUnavailable);
    }
    Ok(facts.instance)
}

impl OwnedLaunchVerifier {
    pub(super) async fn verify(&self) -> bool {
        foreground_instance(&self.foreground, &self.pane, self.peers.owner.pid)
            .await
            .is_ok_and(|instance| instance == self.instance)
            && self.peers.current()
    }

    async fn window_id(&self) -> Option<String> {
        if self.pane.0.starts_with("tty:") {
            return Some(self.pane.0.clone());
        }
        timeout(CHECK_BUDGET, self.windows.window_id_at(&self.pane))
            .await
            .ok()?
            .ok()?
    }

    pub(super) async fn window_matches(&self, window: &str) -> bool {
        self.window_id().await.as_deref() == Some(window)
    }
}

impl Launches {
    /// Publish a Codex launch while both private peer connections remain live.
    ///
    /// The relay supplies its launcher connection and the connection accepted
    /// from the MCP adapter after initialization on the provider's stdio.
    /// The launch ID and provider PID are claims until the kernel peer,
    /// process ancestry, session and terminal foreground checks agree.
    /// After its ACK, the dispatcher is the only tool stream reader. It
    /// must keep its work within the dispatch future. Loss of the owner
    /// drops that future and closes its stream.
    ///
    /// # Errors
    /// The selected pane, process chain or connections could not be verified.
    pub(super) async fn track_owned_codex<F>(
        &self,
        pane: &TargetId,
        launch: OwnedLaunch,
        provider: (u32, (u64, u64)),
        (mut owner, mut tool): (UnixStream, UnixStream),
        restart: Option<(&str, &str)>,
        dispatch: impl FnOnce(UnixStream, UnixStream, watch::Receiver<bool>, OwnedLaunchVerifier) -> F
        + Send,
    ) -> Result<(), HostUnavailable>
    where
        F: std::future::Future<Output = ()> + Send,
    {
        let (provider_pid, provider_image) = provider;
        let restart = if let Some((node, origin)) = restart {
            let uid = worker_effective_uid().ok_or(HostUnavailable)?;
            let owner = Process::from_peer(&owner, uid).ok_or(HostUnavailable)?;
            let tool = Process::from_peer(&tool, uid).ok_or(HostUnavailable)?;
            let mut records = self.restarts.lock().expect("owned restart records");
            let matches = |record: &RestartRecord| {
                record.pending()
                    && record.node == node
                    && record.origin == origin
                    && record.pane == pane.0
                    && record.launch == launch.id
                    && record.generation != launch.connection_generation.as_ref()
                    && record.peers.owner == owner
                    && record.peers.tool == tool
                    && record.peers.provider.pid == provider_pid
                    && record.peers.provider_image == provider_image
                    && record.peers.uid == uid
            };
            if records.is_empty()
                && let Some(bytes) = crate::worker_service::take_owned_restart_records(|bytes| {
                    serde_json::from_slice::<Vec<RestartRecord>>(bytes)
                        .is_ok_and(|records| records.iter().any(&matches))
                })
            {
                *records = serde_json::from_slice(&bytes).unwrap_or_default();
            }
            Some(
                records
                    .iter()
                    .find(|record| matches(record))
                    .cloned()
                    .ok_or(HostUnavailable)?,
            )
        } else {
            None
        };
        let peers = match &restart {
            Some(record) => record.peers,
            None => Peers::read(&owner, provider_pid, &tool, self.executable, provider_image)
                .ok_or(HostUnavailable)?,
        };
        let instance = foreground_instance(&self.foreground, pane, peers.owner.pid).await?;
        let mut verifier = OwnedLaunchVerifier {
            foreground: Arc::clone(&self.foreground),
            windows: Arc::clone(&self.windows),
            pane: pane.clone(),
            peers,
            instance,
            launch_window: None,
        };
        let window = verifier.window_id().await;
        if restart
            .as_ref()
            .is_some_and(|record| window.as_deref() != Some(record.window.as_str()))
            || !verifier.verify().await
            || [&owner, &tool].into_iter().any(|socket| {
                !socket
                    .try_read(&mut [0])
                    .is_err_and(|err| err.kind() == ErrorKind::WouldBlock)
            })
        {
            return Err(HostUnavailable);
        }
        verifier.launch_window.clone_from(&window);
        if let Some(record) = restart {
            let mut records = self.restarts.lock().expect("owned restart records");
            let index = records
                .iter()
                .position(|candidate| candidate.launch == record.launch && candidate.pending())
                .ok_or(HostUnavailable)?;
            records.swap_remove(index);
        }
        let registration = self.publish(pane, launch, peers, window)?;
        self.callers.lock().expect("owned terminal callers").insert(
            pane.clone(),
            (registration.launch.clone(), verifier.clone()),
        );
        timeout(CHECK_BUDGET, async {
            owner.write_all(&[1]).await?;
            tool.write_all(&[1]).await
        })
        .await
        .map_err(|_| HostUnavailable)?
        .map_err(|_| HostUnavailable)?;
        let dispatch = dispatch(owner, tool, registration.live.subscribe(), verifier.clone());
        tokio::pin!(dispatch);
        loop {
            tokio::select! {
                biased;
                valid = async {
                    sleep(RECHECK_INTERVAL).await;
                    verifier.verify().await
                } => if !valid { break },
                () = &mut dispatch => break,
            }
        }
        drop(registration);
        Ok(())
    }
}

#[cfg(all(test, feature = "bundled-herdr"))]
mod tests {
    use std::{
        path::Path,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
    };

    use tokio::{
        io::{AsyncBufReadExt as _, AsyncReadExt as _, BufReader},
        net::UnixListener,
        process::{Child, Command},
    };

    use super::*;
    use azami_plugin_herdr::HerdrWorkerProvider;

    #[test]
    fn owned_process_fixture() {
        use std::io::{Read as _, Write as _};

        let Some(path) = std::env::var_os("OWNED_TEST_TOOL_SOCKET") else {
            return;
        };
        if std::env::var_os("OWNED_TEST_TOOL_PROCESS").is_some() {
            let mut tool = std::os::unix::net::UnixStream::connect(path).unwrap();
            let mut received = [0];
            if tool.read(&mut received).unwrap() == 1 {
                assert_eq!(received, [1]);
                tool.write_all(b"request").unwrap();
                let mut reply = [0; 5];
                tool.read_exact(&mut reply).unwrap();
                assert_eq!(&reply, b"reply");
            }
            assert_eq!(tool.read(&mut [0]).unwrap(), 0);
            return;
        }
        if std::env::var_os("OWNED_TEST_OTHER_SESSION").is_some() {
            rustix::process::setsid().unwrap();
        }
        assert!(
            std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "owned_worker::unix::tests::owned_process_fixture"
                ])
                .env("OWNED_TEST_TOOL_PROCESS", "1")
                .status()
                .unwrap()
                .success()
        );
    }

    fn provider(path: &Path, other_session: bool) -> Child {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args([
                "--exact",
                "owned_worker::unix::tests::owned_process_fixture",
            ])
            .env("OWNED_TEST_TOOL_SOCKET", path)
            .stdout(std::process::Stdio::null())
            .kill_on_drop(true);
        if other_session {
            command.env("OWNED_TEST_OTHER_SESSION", "1");
        }
        command.spawn().unwrap()
    }

    fn different_birth(birth: NonZeroU64) -> NonZeroU64 {
        if birth.get() == 1 {
            NonZeroU64::new(2).unwrap()
        } else {
            NonZeroU64::MIN
        }
    }

    #[tokio::test]
    async fn herdr_pane_and_process_lifetimes_bound_the_owned_observation() {
        let root = tempfile::Builder::new()
            .prefix("az-owner-")
            .tempdir_in("/tmp")
            .unwrap();
        let herdr_path = root.path().join("herdr.sock");
        let tool_path = root.path().join("tool.sock");
        let herdr = UnixListener::bind(&herdr_path).unwrap();
        let tool_listener = UnixListener::bind(&tool_path).unwrap();
        let foreground = Arc::new(AtomicBool::new(true));
        let observed_foreground = Arc::clone(&foreground);
        let server = tokio::spawn(async move {
            loop {
                let (stream, _) = herdr.accept().await.unwrap();
                let mut wire = BufReader::new(stream);
                let mut line = String::new();
                wire.read_line(&mut line).await.unwrap();
                let request: serde_json::Value = serde_json::from_str(&line).unwrap();
                let Some(pane) = request["params"]["pane_id"].as_str() else {
                    assert_eq!(request["method"], "session.snapshot");
                    let reply = serde_json::json!({
                        "id": request["id"],
                        "result": {"type": "session_snapshot", "snapshot": {"panes": []}}
                    });
                    wire.get_mut()
                        .write_all(format!("{reply}\n").as_bytes())
                        .await
                        .unwrap();
                    continue;
                };
                let processes = if pane == "verified" && observed_foreground.load(Ordering::SeqCst)
                {
                    serde_json::json!([{"pid": std::process::id(), "name": "azami"}])
                } else {
                    serde_json::json!([])
                };
                let reply = serde_json::json!({
                    "id": request["id"], "result": {
                       "type": "pane_process_info",
                       "process_info": {"pane_id": pane, "foreground_processes": processes}
                    }
                });
                wire.get_mut()
                    .write_all(format!("{reply}\n").as_bytes())
                    .await
                    .unwrap();
            }
        });
        let host = Arc::new(HerdrWorkerProvider::new(herdr_path).host(None).unwrap());
        let windows = host.clone();
        let launches = Arc::new(
            Launches::new(
                &std::fs::File::open(std::env::current_exe().unwrap()).unwrap(),
                Arc::new(move |pane, _owner| {
                    let host = Arc::clone(&host);
                    Box::pin(async move { host.terminal_foreground(&pane).await })
                }),
                windows,
            )
            .unwrap(),
        );
        let mut observations = launches.subscribe();
        for (pane, other_session, wrong_image) in [
            ("adjacent", false, false),
            ("verified", true, false),
            ("verified", false, true),
            ("verified", false, false),
        ] {
            let mut provider = provider(&tool_path, other_session);
            let provider_pid = provider.id().unwrap();
            let image = if wrong_image {
                "/bin/sh".into()
            } else {
                std::env::current_exe().unwrap()
            };
            let image = std::fs::metadata(image).unwrap();
            let image = (image.dev(), image.ino());
            let (tool, _) = timeout(Duration::from_secs(5), tool_listener.accept())
                .await
                .unwrap()
                .unwrap();
            let (mut owner, worker) = UnixStream::pair().unwrap();
            let launches = Arc::clone(&launches);
            let (exchanged, exchange) = tokio::sync::oneshot::channel();
            let (revocation, revoked) = tokio::sync::oneshot::channel();
            let mut task = tokio::spawn(async move {
                launches
                    .track_owned_codex(
                        &TargetId(pane.into()),
                        OwnedLaunch {
                            provider: azami_plugin::worker::OwnedLaunchProvider::Codex,
                            id: [1; 16],
                            connection_generation: "generation".into(),
                            task_delivery_supported: false,
                            message_delivery_supported: false,
                            ended_launch_id: None,
                        },
                        (provider_pid, image),
                        (worker, tool),
                        None,
                        async move |mut owner, mut tool, live, verifier| {
                            assert!(*live.borrow());
                            assert!(verifier.verify().await);
                            assert!(revocation.send((live, verifier)).is_ok());
                            let mut request = [0; 7];
                            tool.read_exact(&mut request).await.unwrap();
                            assert_eq!(&request, b"request");
                            tool.write_all(b"reply").await.unwrap();
                            exchanged.send(()).unwrap();
                            let _ = owner.read_u8().await;
                        },
                    )
                    .await
            });
            if pane == "verified" && !other_session && !wrong_image {
                tokio::select! {
                    result = &mut task => panic!("valid registration ended: {result:?}"),
                    acknowledgement = owner.read_u8() => assert_eq!(acknowledgement.unwrap(), 1),
                }
                assert_eq!(observations.borrow_and_update()[pane].id, [1; 16]);
                timeout(Duration::from_secs(5), exchange)
                    .await
                    .unwrap()
                    .unwrap();
                let (mut live, verifier) = revoked.await.unwrap();
                assert!(*live.borrow());
                // Exercise a reused PID with an older stamp without relying on PID wraparound.
                let mut replaced_terminal = verifier.clone();
                replaced_terminal.instance.1 = different_birth(replaced_terminal.instance.1);
                assert!(!replaced_terminal.verify().await);
                let mut replaced_tool = verifier.clone();
                replaced_tool.peers.tool.birth = different_birth(replaced_tool.peers.tool.birth);
                assert!(!replaced_tool.verify().await);
                foreground.store(false, Ordering::SeqCst);
                assert!(!verifier.verify().await);
                drop(owner);
                assert!(task.await.unwrap().is_ok());
                assert!(!*live.borrow_and_update());
                observations.changed().await.unwrap();
            } else {
                assert!(task.await.unwrap().is_err());
                assert_eq!(owner.read(&mut [0]).await.unwrap(), 0);
            }
            assert!(observations.borrow().is_empty());
            assert!(
                timeout(Duration::from_secs(5), provider.wait())
                    .await
                    .unwrap()
                    .unwrap()
                    .success()
            );
        }
        server.abort();
    }
}
