//! Bind a Codex launch to live local endpoints and its Herdr pane.

use std::{
    collections::{BTreeMap, HashMap},
    io::ErrorKind,
    num::NonZeroU64,
    os::unix::fs::MetadataExt as _,
    sync::{Mutex, OnceLock},
    time::Duration,
};

use azami_plugin::{
    HostUnavailable, TargetId,
    worker::{OwnedLaunch, OwnedLaunchProvider},
};
use rustix::process::{Pid, getsid};
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _},
    net::UnixStream,
    sync::watch,
    time::{sleep, timeout},
};

use crate::worker::{HerdrWorkerHost, process_stamp, worker_effective_uid};

pub(crate) type PaneLaunches = BTreeMap<String, OwnedLaunch>;
const CHECK_BUDGET: Duration = Duration::from_millis(500);
const RECHECK_INTERVAL: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(crate) struct Launches {
    pub(crate) executable: OnceLock<(u64, u64)>,
    panes: watch::Sender<PaneLaunches>,
    // One registration per live launcher. A disconnected owner cannot return
    // with the same process, even if it still knows the old launch ID.
    used: Mutex<HashMap<u32, NonZeroU64>>,
}

impl Launches {
    pub(crate) fn subscribe(&self) -> watch::Receiver<PaneLaunches> {
        self.panes.subscribe()
    }

    fn publish(
        &self,
        pane: &TargetId,
        launch: OwnedLaunch,
        owner: Process,
        uid: u32,
    ) -> Result<Registration<'_>, HostUnavailable> {
        let mut used = self.used.lock().expect("owned launch registration");
        used.retain(|&pid, generation| {
            process_stamp(pid, uid).is_some_and(|(current, _)| current == *generation)
        });
        if used.contains_key(&owner.pid) {
            return Err(HostUnavailable);
        }
        let inserted = self.panes.send_if_modified(|panes| {
            if panes.contains_key(&pane.0) {
                return false;
            }
            panes.insert(pane.0.clone(), launch);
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
        self.launches.panes.send_if_modified(|panes| {
            if panes.get(&self.pane.0) != Some(&self.launch) {
                return false;
            }
            panes.remove(&self.pane.0);
            true
        });
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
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

struct Peers {
    uid: u32,
    owner: Process,
    provider: Process,
    tool: Process,
    executable: (u64, u64),
}

#[cfg(target_os = "linux")]
fn match_azami_executables(owner: u32, tool: u32, expected: (u64, u64)) -> Option<bool> {
    let identify = |path| {
        std::fs::metadata(path)
            .ok()
            .map(|file| (file.dev(), file.ino()))
    };
    Some(
        identify(format!("/proc/{owner}/exe"))? == expected
            && identify(format!("/proc/{tool}/exe"))? == expected,
    )
}

#[cfg(target_os = "macos")]
fn match_azami_executables(owner: u32, tool: u32, expected: (u64, u64)) -> Option<bool> {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

    let ids = [Pid::from_u32(owner), Pid::from_u32(tool)];
    let mut system = System::new().ok()?;
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&ids),
        true,
        ProcessRefreshKind::nothing().with_exe(UpdateKind::Always),
    );
    for id in ids {
        let executable = system.process(id)?.exe()?;
        let file = std::fs::metadata(executable).ok()?;
        if (file.dev(), file.ino()) != expected {
            return Some(false);
        }
    }
    Some(true)
}

impl Peers {
    fn read(
        owner: &UnixStream,
        provider_pid: u32,
        tool: &UnixStream,
        executable: (u64, u64),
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
        };
        peers.current().then_some(peers)
    }

    fn current(&self) -> bool {
        self.owner.session().is_some_and(|session| {
            self.provider.session() == Some(session) && self.tool.session() == Some(session)
        }) && self.provider.below(self.owner, self.uid)
            && self.tool.below(self.provider, self.uid)
            && match_azami_executables(self.owner.pid, self.tool.pid, self.executable) == Some(true)
            && [self.owner, self.provider, self.tool]
                .into_iter()
                .all(|p| Process::read(p.pid, self.uid) == Some(p))
    }
}

impl HerdrWorkerHost {
    /// Enable the owned observation subscription when starting the local relay.
    ///
    /// A managed child supplies the enrolled host's verified installed image.
    /// Foreground Workers supply their current executable.
    ///
    /// # Errors
    /// The executable could not be identified or the relay was already enabled.
    pub fn enable_owned_observations(
        &self,
        executable: &std::fs::File,
    ) -> Result<(), HostUnavailable> {
        let file = executable.metadata().map_err(|_| HostUnavailable)?;
        self.owned
            .executable
            .set((file.dev(), file.ino()))
            .map_err(|_| HostUnavailable)
    }

    /// Publish a Codex launch while both private peer connections remain live.
    ///
    /// The relay supplies its launcher connection and the connection accepted
    /// from the MCP adapter after initialization on the provider's stdio.
    /// The launch ID and provider PID are claims until the kernel peer,
    /// process ancestry, session and Herdr foreground checks agree.
    /// After its ACK, the dispatcher is the only tool stream reader. It
    /// must keep its work within the dispatch future. Loss of the owner
    /// drops that future and closes its stream.
    ///
    /// # Errors
    /// The selected pane, process chain or connections could not be verified.
    pub async fn track_owned_codex<F>(
        &self,
        pane: &TargetId,
        id: [u8; 16],
        provider_pid: u32,
        mut owner: UnixStream,
        mut tool: UnixStream,
        dispatch: impl FnOnce(UnixStream, watch::Receiver<bool>) -> F + Send,
    ) -> Result<(), HostUnavailable>
    where
        F: std::future::Future<Output = ()> + Send,
    {
        let launches = &self.owned;
        let executable = *launches.executable.get().ok_or(HostUnavailable)?;
        let peers = Peers::read(&owner, provider_pid, &tool, executable).ok_or(HostUnavailable)?;
        let foreground = || async {
            timeout(
                CHECK_BUDGET,
                crate::observation::verified_foreground(&self.socket, pane, peers.owner.pid),
            )
            .await
            .ok()
            .and_then(Result::ok)
        };
        let herdr = foreground().await.ok_or(HostUnavailable)?;
        if !peers.current()
            || [&owner, &tool].into_iter().any(|socket| {
                !socket
                    .try_read(&mut [0])
                    .is_err_and(|err| err.kind() == ErrorKind::WouldBlock)
            })
        {
            return Err(HostUnavailable);
        }
        let registration = launches.publish(
            pane,
            OwnedLaunch {
                provider: OwnedLaunchProvider::Codex,
                id,
            },
            peers.owner,
            peers.uid,
        )?;
        timeout(CHECK_BUDGET, async {
            owner.write_all(&[1]).await?;
            tool.write_all(&[1]).await
        })
        .await
        .map_err(|_| HostUnavailable)?
        .map_err(|_| HostUnavailable)?;
        let mut owner_frame = [0];
        let dispatch = dispatch(tool, registration.live.subscribe());
        tokio::pin!(dispatch);
        loop {
            tokio::select! {
                biased;
                _ = owner.read(&mut owner_frame) => break,
                valid = async {
                    sleep(RECHECK_INTERVAL).await;
                    foreground().await == Some(herdr) && peers.current()
                } => if !valid { break },
                () = &mut dispatch => break,
            }
        }
        drop(registration);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::{path::Path, sync::Arc};

    use tokio::{
        io::{AsyncBufReadExt as _, BufReader},
        net::UnixListener,
        process::{Child, Command},
    };

    use super::*;
    use crate::HerdrWorkerProvider;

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
                .args(["--exact", "owned::tests::owned_process_fixture"])
                .env("OWNED_TEST_TOOL_PROCESS", "1")
                .status()
                .unwrap()
                .success()
        );
    }

    fn provider(path: &Path, other_session: bool) -> Child {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args(["--exact", "owned::tests::owned_process_fixture"])
            .env("OWNED_TEST_TOOL_SOCKET", path)
            .stdout(std::process::Stdio::null())
            .kill_on_drop(true);
        if other_session {
            command.env("OWNED_TEST_OTHER_SESSION", "1");
        }
        command.spawn().unwrap()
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
        let server = tokio::spawn(async move {
            loop {
                let (stream, _) = herdr.accept().await.unwrap();
                let mut wire = BufReader::new(stream);
                let mut line = String::new();
                wire.read_line(&mut line).await.unwrap();
                let request: serde_json::Value = serde_json::from_str(&line).unwrap();
                let pane = request["params"]["pane_id"].as_str().unwrap();
                let processes = if pane == "verified" {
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
        host.enable_owned_observations(
            &std::fs::File::open(std::env::current_exe().unwrap()).unwrap(),
        )
        .unwrap();
        let mut observations = host.owned.subscribe();
        for (pane, other_session) in [("adjacent", false), ("verified", true), ("verified", false)]
        {
            let mut provider = provider(&tool_path, other_session);
            let provider_pid = provider.id().unwrap();
            let (tool, _) = timeout(Duration::from_secs(5), tool_listener.accept())
                .await
                .unwrap()
                .unwrap();
            let (mut owner, worker) = UnixStream::pair().unwrap();
            let host = Arc::clone(&host);
            let (exchanged, exchange) = tokio::sync::oneshot::channel();
            let (revocation, revoked) = tokio::sync::oneshot::channel();
            let mut task = tokio::spawn(async move {
                host.track_owned_codex(
                    &TargetId(pane.into()),
                    [1; 16],
                    provider_pid,
                    worker,
                    tool,
                    async move |mut tool, live| {
                        assert!(*live.borrow());
                        revocation.send(live).unwrap();
                        let mut request = [0; 7];
                        tool.read_exact(&mut request).await.unwrap();
                        assert_eq!(&request, b"request");
                        tool.write_all(b"reply").await.unwrap();
                        exchanged.send(()).unwrap();
                        std::future::pending::<()>().await;
                    },
                )
                .await
            });
            if pane == "verified" && !other_session {
                tokio::select! {
                    result = &mut task => panic!("valid registration ended: {result:?}"),
                    acknowledgement = owner.read_u8() => assert_eq!(acknowledgement.unwrap(), 1),
                }
                assert_eq!(observations.borrow_and_update()[pane].id, [1; 16]);
                timeout(Duration::from_secs(5), exchange)
                    .await
                    .unwrap()
                    .unwrap();
                let mut live = revoked.await.unwrap();
                drop(owner);
                assert!(task.await.unwrap().is_ok());
                assert!(!*live.borrow_and_update());
                observations.changed().await.unwrap();
            } else {
                assert!(task.await.unwrap().is_err());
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
