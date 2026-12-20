//! Windows process and named-pipe evidence for owned launches.

use std::{io, path::Path};

use interprocess::os::windows::{
    named_pipe::{
        PipeListenerOptions,
        pipe_mode::Bytes,
        tokio::{PipeListener, PipeStream},
    },
    security_descriptor::SecurityDescriptor,
};
use widestring::U16CString;
use winsafe::{
    ConvertSidToStringSid, HFILE, HPROCESS, HPROCESSLIST, TokenInfo, co, guard::CloseHandleGuard,
};

pub type OwnedPipe = PipeStream<Bytes, Bytes>;
pub type OwnedListener = PipeListener<Bytes, Bytes>;

struct Logon {
    authentication: winsafe::LUID,
    sid: String,
}

fn denied() -> io::Error {
    io::ErrorKind::PermissionDenied.into()
}

fn logon(process: &HPROCESS) -> io::Result<Logon> {
    let token = process
        .OpenProcessToken(co::TOKEN::QUERY)
        .map_err(|_| denied())?;
    let TokenInfo::Statistics(statistics) = token
        .GetTokenInformation(co::TOKEN_INFORMATION_CLASS::Statistics)
        .map_err(|_| denied())?
    else {
        return Err(denied());
    };
    let TokenInfo::LogonSid(groups) = token
        .GetTokenInformation(co::TOKEN_INFORMATION_CLASS::LogonSid)
        .map_err(|_| denied())?
    else {
        return Err(denied());
    };
    let [group] = groups.Groups() else {
        return Err(denied());
    };
    Ok(Logon {
        authentication: statistics.AuthenticationId,
        sid: ConvertSidToStringSid(group.Sid().ok_or_else(denied)?).map_err(|_| denied())?,
    })
}

fn local_pipe(path: &Path) -> io::Result<&str> {
    let name = path.to_str().ok_or_else(denied)?;
    if !name.starts_with(r"\\.\pipe\") {
        return Err(denied());
    }
    Ok(name)
}

/// Select the local rendezvous for this Windows logon.
pub fn rendezvous() -> io::Result<std::path::PathBuf> {
    let local = logon(&HPROCESS::GetCurrentProcess())?;
    let id = local.authentication;
    Ok(format!(
        r"\\.\pipe\azami-owned-{:08x}-{:08x}",
        id.high_part(),
        id.low_part()
    )
    .into())
}

/// Listen locally with a DACL scoped to this Windows logon.
pub fn listen(path: &Path) -> io::Result<OwnedListener> {
    let local = logon(&HPROCESS::GetCurrentProcess())?;
    let dacl =
        U16CString::from_str(format!("D:P(A;;GA;;;{})", local.sid)).map_err(io::Error::other)?;
    PipeListenerOptions::new()
        .path(local_pipe(path)?)
        .security_descriptor(Some(SecurityDescriptor::deserialize(&dacl)?))
        .create_tokio_duplex::<Bytes>()
}

/// Pin the identity of a verified peer with a process handle.
pub struct Process {
    pub pid: u32,
    pub birth: u64,
    handle: Mutex<CloseHandleGuard<HPROCESS>>,
}

impl Process {
    pub fn open(pid: u32) -> io::Result<Self> {
        let handle = HPROCESS::OpenProcess(
            co::PROCESS::QUERY_LIMITED_INFORMATION | co::PROCESS::SYNCHRONIZE,
            false,
            pid,
        )
        .map_err(|_| denied())?;
        let actual = logon(&handle)?;
        let local = logon(&HPROCESS::GetCurrentProcess())?;
        if actual.authentication != local.authentication || actual.sid != local.sid {
            return Err(denied());
        }
        let (creation, _, _, _) = handle.GetProcessTimes().map_err(|_| denied())?;
        let process = Self {
            pid,
            birth: creation.into(),
            handle: Mutex::new(handle),
        };
        if !process.running() {
            return Err(denied());
        }
        Ok(process)
    }

    pub fn peer(pipe: &OwnedPipe) -> io::Result<Self> {
        let pid = pipe.peer_process_id()?;
        let process = Self::open(pid)?;
        if pipe.peer_process_id()? != pid {
            return Err(denied());
        }
        Ok(process)
    }

    pub fn running(&self) -> bool {
        self.handle
            .lock()
            .expect("process handle")
            .WaitForSingleObject(Some(0))
            == Ok(co::WAIT::TIMEOUT)
    }

    pub fn image(&self) -> io::Result<(u64, u64)> {
        if !self.running() {
            return Err(denied());
        }
        let executable = self
            .handle
            .lock()
            .expect("process handle")
            .QueryFullProcessImageName(co::PROCESS_NAME::WIN32)
            .map_err(|_| denied())?;
        image(Path::new(&executable))
    }
}

/// Identify an opened image by volume and file index.
pub fn image(path: &Path) -> io::Result<(u64, u64)> {
    let (file, _) = HFILE::CreateFile(
        path.to_str().ok_or_else(denied)?,
        co::GENERIC::READ,
        Some(co::FILE_SHARE::READ | co::FILE_SHARE::WRITE | co::FILE_SHARE::DELETE),
        None,
        co::DISPOSITION::OPEN_EXISTING,
        co::FILE_ATTRIBUTE::NORMAL,
        None,
        None,
        None,
    )
    .map_err(|_| denied())?;
    let entry = file.GetFileInformationByHandle().map_err(|_| denied())?;
    Ok((u64::from(entry.dwVolumeSerialNumber), entry.nFileIndex()))
}

/// Connect to a pipe on this machine and verify its server before use.
pub fn connect(path: &Path, expected_image: (u64, u64)) -> io::Result<OwnedPipe> {
    use std::os::windows::{fs::OpenOptionsExt as _, io::OwnedHandle};

    const OVERLAPPED: u32 = 0x4000_0000;
    const SECURITY_IDENTIFICATION: u32 = 0x0001_0000;
    // A listening pipe cannot act as the client even before peer verification.
    let handle = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(OVERLAPPED)
        .security_qos_flags(SECURITY_IDENTIFICATION)
        .open(local_pipe(path)?)?;
    let pipe = OwnedPipe::try_from(OwnedHandle::from(handle)).map_err(|error| {
        error
            .cause
            .unwrap_or_else(|| io::ErrorKind::InvalidData.into())
    })?;
    if Process::peer(&pipe)?.image()? != expected_image {
        return Err(denied());
    }
    Ok(pipe)
}

use std::{
    collections::{BTreeMap, VecDeque},
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};

use azami_plugin::{
    HostUnavailable, TargetId,
    worker::{
        ContinuityLost, HostFuture, ObservationChange, ObservationSnapshot,
        ObservationSubscription, ObservationUpdates, OwnedLaunch, PaneObservation, Submission,
        SubmissionOutcome, WindowsForeground, WorkerHost,
    },
};
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _},
    sync::watch,
    time::{Instant, sleep, sleep_until, timeout, timeout_at},
};

type ForegroundQuery =
    fn(OwnedPipe, TargetId) -> HostFuture<'static, io::Result<WindowsForeground>>;
type Panes = BTreeMap<String, OwnedLaunch>;
const CHECK_BUDGET: Duration = Duration::from_millis(500);
// The bundled terminal can return a cached shell-only process snapshot for this long.
const FOREGROUND_CACHE_INTERVAL: Duration = Duration::from_millis(250);

/// A foreground Windows provider that reports verified owned launches only.
pub(crate) struct WindowsOwnedHost {
    terminal: PathBuf,
    terminal_image: (u64, u64),
    foreground: ForegroundQuery,
    azami_image: (u64, u64),
    panes: watch::Sender<Panes>,
    used: Mutex<BTreeMap<u32, u64>>,
}

impl WindowsOwnedHost {
    /// Keep the configured terminal image as the identity expected on its pipe.
    pub(crate) fn new(
        socket: &Path,
        executable: &Path,
        foreground: ForegroundQuery,
    ) -> io::Result<Self> {
        local_pipe(socket)?;
        Ok(Self {
            terminal: socket.to_owned(),
            terminal_image: image(executable)?,
            foreground,
            azami_image: image(&std::env::current_exe()?)?,
            panes: watch::Sender::default(),
            used: Mutex::default(),
        })
    }

    /// Verify each peer before processing any claimed launch data.
    pub(super) fn verify_azami(&self, stream: &OwnedPipe) -> io::Result<Process> {
        let peer = Process::peer(stream)?;
        if peer.image()? != self.azami_image {
            return Err(denied());
        }
        Ok(peer)
    }

    /// Publish while the verified pane, owner, tool and process chain all hold.
    pub(super) async fn track_owned_codex<F>(
        &self,
        pane: &TargetId,
        launch: OwnedLaunch,
        provider: (u32, (u64, u64)),
        mut owner: OwnedPipe,
        mut tool: OwnedPipe,
        dispatch: impl FnOnce(OwnedPipe, watch::Receiver<bool>, OwnedLaunchVerifier) -> F + Send,
    ) -> io::Result<()>
    where
        F: std::future::Future<Output = ()> + Send,
    {
        let deadline = Instant::now() + CHECK_BUDGET;
        let verifier = OwnedLaunchVerifier(Arc::new(Ownership {
            pane: pane.clone(),
            terminal: self.terminal.clone(),
            terminal_image: self.terminal_image,
            foreground: self.foreground,
            terminal_generation: OnceLock::new(),
            azami_image: self.azami_image,
            provider_image: provider.1,
            owner: self.verify_azami(&owner)?,
            provider: Process::open(provider.0)?,
            tool: self.verify_azami(&tool)?,
        }));
        verify_initial(deadline, || verifier.0.verify()).await?;
        let owner_process = &verifier.0.owner;
        {
            let mut used = self.used.lock().expect("owned launch registrations");
            used.retain(|&pid, birth| {
                Process::open(pid).is_ok_and(|process| process.birth == *birth)
            });
            if used.get(&owner_process.pid) == Some(&owner_process.birth)
                || !self.panes.send_if_modified(|panes| {
                    if check_deadline(deadline).is_err() || panes.contains_key(&pane.0) {
                        return false;
                    }
                    panes.insert(pane.0.clone(), launch);
                    true
                })
            {
                return Err(denied());
            }
            used.insert(owner_process.pid, owner_process.birth);
        }
        let (live, lifetime) = watch::channel(true);
        let _registration = core::mem::DropGuard::new((), |()| {
            live.send_replace(false);
            self.panes.send_modify(|panes| {
                panes.remove(&pane.0);
            });
        });
        tokio::select! {
            biased;
            () = sleep_until(deadline) => return Err(io::ErrorKind::TimedOut.into()),
            result = async {
                check_deadline(deadline)?;
                owner.write_u8(1).await?;
                check_deadline(deadline)?;
                tool.write_u8(1).await
            } => result?,
        }
        let dispatch = dispatch(tool, lifetime, verifier.clone());
        tokio::pin!(dispatch);
        let mut byte = [0];
        loop {
            tokio::select! {
                biased;
                _ = owner.read(&mut byte) => return Ok(()),
                () = &mut dispatch => return Ok(()),
                current = async {
                    sleep(Duration::from_secs(1)).await;
                    verifier.verify().await
                } => if !current { return Ok(()); },
            }
        }
    }
}

#[derive(Clone)]
pub(super) struct OwnedLaunchVerifier(Arc<Ownership>);

struct Ownership {
    pane: TargetId,
    terminal: PathBuf,
    terminal_image: (u64, u64),
    foreground: ForegroundQuery,
    terminal_generation: OnceLock<(u32, u64)>,
    azami_image: (u64, u64),
    provider_image: (u64, u64),
    owner: Process,
    provider: Process,
    tool: Process,
}

impl OwnedLaunchVerifier {
    pub(super) async fn verify(&self) -> bool {
        timeout(CHECK_BUDGET, self.0.verify())
            .await
            .is_ok_and(|result| matches!(result, Ok(ForegroundEvidence::Provider)))
    }
}

fn check_deadline(deadline: Instant) -> io::Result<()> {
    if Instant::now() >= deadline {
        return Err(io::ErrorKind::TimedOut.into());
    }
    Ok(())
}

async fn verify_initial<F>(deadline: Instant, mut check: impl FnMut() -> F + Send) -> io::Result<()>
where
    F: std::future::Future<Output = io::Result<ForegroundEvidence>> + Send,
{
    timeout_at(deadline, async {
        check_deadline(deadline)?;
        let initial = check().await?;
        check_deadline(deadline)?;
        match initial {
            ForegroundEvidence::Provider => return Ok(()),
            ForegroundEvidence::ShellOnly => sleep(FOREGROUND_CACHE_INTERVAL).await,
            ForegroundEvidence::Other => return Err(denied()),
        }
        check_deadline(deadline)?;
        let refreshed = check().await?;
        check_deadline(deadline)?;
        if refreshed != ForegroundEvidence::Provider {
            return Err(denied());
        }
        Ok(())
    })
    .await?
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ForegroundEvidence {
    Provider,
    ShellOnly,
    Other,
}

fn foreground_evidence(foreground: &WindowsForeground, provider: u32) -> ForegroundEvidence {
    if foreground.pids.contains(&provider) {
        ForegroundEvidence::Provider
    } else if foreground.pids.as_slice() == [foreground.shell_pid] {
        ForegroundEvidence::ShellOnly
    } else {
        ForegroundEvidence::Other
    }
}

impl Ownership {
    async fn verify(&self) -> io::Result<ForegroundEvidence> {
        let pipe = connect(&self.terminal, self.terminal_image)?;
        let terminal = Process::peer(&pipe)?;
        let generation = (terminal.pid, terminal.birth);
        if *self.terminal_generation.get_or_init(|| generation) != generation {
            return Err(denied());
        }
        let info = (self.foreground)(pipe, self.pane.clone()).await?;
        if self.owner.image()? != self.azami_image
            || self.tool.image()? != self.azami_image
            || self.provider.image()? != self.provider_image
        {
            return Err(denied());
        }
        let shell = Process::open(info.shell_pid)?;
        let ids = [&shell, &self.owner, &self.provider, &self.tool];
        let mut snapshot = HPROCESSLIST::CreateToolhelp32Snapshot(co::TH32CS::SNAPPROCESS, None)
            .map_err(|_| denied())?;
        let parents: BTreeMap<_, _> = snapshot
            .iter_processes()
            .map(|entry| entry.map(|entry| (entry.th32ProcessID, entry.th32ParentProcessID)))
            .collect::<Result<_, _>>()
            .map_err(|_| denied())?;
        if !ids
            .windows(2)
            .all(|pair| descends(&parents, pair[1], pair[0]))
            || !ids.iter().all(|process| process.running())
            || !terminal.running()
        {
            return Err(denied());
        }
        Ok(foreground_evidence(&info, self.provider.pid))
    }
}

fn descends(parents: &BTreeMap<u32, u32>, child: &Process, ancestor: &Process) -> bool {
    let mut pid = child.pid;
    let mut birth = child.birth;
    for _ in 0..16 {
        let Some(parent) = parents.get(&pid).copied() else {
            return false;
        };
        if parent == pid {
            return false;
        }
        let Ok(process) = Process::open(parent) else {
            return false;
        };
        if process.birth > birth {
            return false;
        }
        if process.pid == ancestor.pid {
            return process.birth == ancestor.birth;
        }
        pid = parent;
        birth = process.birth;
    }
    false
}

struct Changes {
    current: Panes,
    receiver: watch::Receiver<Panes>,
    queued: VecDeque<ObservationChange>,
}

fn observation(pane: &str) -> PaneObservation {
    PaneObservation {
        target: TargetId(pane.to_owned()),
        label: None,
        session: None,
    }
}

impl ObservationUpdates for Changes {
    fn owned_launch(&self, target: &TargetId) -> Option<OwnedLaunch> {
        self.current.get(&target.0).cloned()
    }

    fn next(&mut self) -> HostFuture<'_, Result<ObservationChange, ContinuityLost>> {
        Box::pin(async {
            while self.queued.is_empty() {
                self.receiver
                    .changed()
                    .await
                    .map_err(|_| ContinuityLost::Disconnected)?;
                let current = self.receiver.borrow_and_update().clone();
                self.queued.extend(
                    self.current
                        .keys()
                        .filter(|pane| !current.contains_key(*pane))
                        .map(|pane| ObservationChange::PaneRemoved(TargetId(pane.clone()))),
                );
                self.queued.extend(
                    current
                        .iter()
                        .filter(|(pane, launch)| self.current.get(*pane) != Some(*launch))
                        .map(|(pane, _)| ObservationChange::PaneUpdated(observation(pane))),
                );
                self.current = current;
            }
            self.queued.pop_front().ok_or(ContinuityLost::Disconnected)
        })
    }
}

impl WorkerHost for WindowsOwnedHost {
    fn observe(&self) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>> {
        let receiver = self.panes.subscribe();
        let current = receiver.borrow().clone();
        let panes = current.keys().map(|pane| observation(pane)).collect();
        Box::pin(std::future::ready(Ok(ObservationSubscription {
            initial: ObservationSnapshot { panes },
            updates: Box::new(Changes {
                current,
                receiver,
                queued: VecDeque::new(),
            }),
        })))
    }

    fn supports_owned_observations(&self) -> bool {
        true
    }

    fn submit<'a>(&'a self, _: Submission<'a>) -> HostFuture<'a, SubmissionOutcome> {
        Box::pin(std::future::ready(SubmissionOutcome::Unavailable))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SHELL_PID: u32 = 10;
    const PROVIDER_PID: u32 = 20;

    fn foreground(pids: &[u32]) -> ForegroundEvidence {
        foreground_evidence(
            &WindowsForeground {
                shell_pid: SHELL_PID,
                pids: pids.to_vec(),
            },
            PROVIDER_PID,
        )
    }

    async fn verify_initial_foreground(first: u32, second: u32) -> io::Result<()> {
        let started = Instant::now();
        let mut snapshots = [first, second].into_iter();
        let result = verify_initial(started + CHECK_BUDGET, || {
            let pid = snapshots.next().expect("at most two foreground checks");
            std::future::ready(Ok(foreground(&[pid])))
        })
        .await;
        assert_eq!(snapshots.len(), 0, "one fresh foreground check is required");
        assert!(started.elapsed() >= FOREGROUND_CACHE_INTERVAL);
        assert!(started.elapsed() < CHECK_BUDGET);
        result
    }

    #[tokio::test(start_paused = true)]
    async fn initial_verification_accepts_provider_after_cached_shell() {
        verify_initial_foreground(SHELL_PID, PROVIDER_PID)
            .await
            .unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn initial_verification_refuses_provider_still_absent_after_refresh() {
        assert_eq!(
            verify_initial_foreground(SHELL_PID, SHELL_PID)
                .await
                .unwrap_err()
                .kind(),
            io::ErrorKind::PermissionDenied
        );
    }

    #[tokio::test(start_paused = true)]
    async fn initial_verification_refuses_other_foreground_lists_without_waiting() {
        for pids in [&[][..], &[30], &[SHELL_PID, 30]] {
            let started = Instant::now();
            let mut calls = 0;
            let result = verify_initial(started + CHECK_BUDGET, || {
                calls += 1;
                std::future::ready(Ok(foreground(pids)))
            })
            .await;
            assert_eq!(result.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
            assert_eq!(calls, 1);
            assert_eq!(started.elapsed(), Duration::ZERO);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn initial_verification_refuses_other_mismatches_immediately() {
        let started = Instant::now();
        let result =
            verify_initial(started + CHECK_BUDGET, || std::future::ready(Err(denied()))).await;
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(started.elapsed(), Duration::ZERO);
    }

    #[tokio::test(start_paused = true)]
    async fn initial_verification_refuses_identity_lost_during_cache_wait() {
        let started = Instant::now();
        let mut checks = [Ok(foreground(&[SHELL_PID])), Err(denied())].into_iter();
        let error = verify_initial(started + CHECK_BUDGET, || {
            std::future::ready(checks.next().expect("at most two checks"))
        })
        .await
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(checks.len(), 0);
        assert!(started.elapsed() >= FOREGROUND_CACHE_INTERVAL);
    }

    #[tokio::test(start_paused = true)]
    async fn initial_verification_refuses_a_late_success_from_synchronous_recheck() {
        let deadline = Instant::now() + CHECK_BUDGET;
        let mut calls = 0;
        let error = verify_initial(deadline, || {
            calls += 1;
            let evidence = if calls == 1 {
                foreground(&[SHELL_PID])
            } else {
                // Resume the clock for the non-yielding inspection.
                tokio::time::resume();
                std::thread::sleep(CHECK_BUDGET);
                foreground(&[PROVIDER_PID])
            };
            std::future::ready(Ok(evidence))
        })
        .await
        .unwrap_err();
        assert_eq!(calls, 2);
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    }

    #[tokio::test]
    async fn matching_pipe_endpoints_pin_the_same_process_and_image() {
        let mut path = rendezvous().unwrap().into_os_string();
        path.push(format!("-fixture-{}", std::process::id()));
        let path = PathBuf::from(path);
        let listener = listen(&path).unwrap();
        let executable = std::env::current_exe().unwrap();
        let expected = image(&executable).unwrap();
        timeout(Duration::from_secs(5), async {
            let reject = async {
                assert_eq!(
                    connect(&path, (0, 0)).unwrap_err().kind(),
                    io::ErrorKind::PermissionDenied
                );
            };
            let (_, server) = tokio::join!(reject, listener.accept());
            drop(server.unwrap());
        })
        .await
        .unwrap();
        let (client, server) = timeout(Duration::from_secs(5), async {
            tokio::join!(
                async { connect(&path, expected).unwrap() },
                listener.accept()
            )
        })
        .await
        .unwrap();
        let server = server.unwrap();
        let server = Process::peer(&server).unwrap();
        let client = Process::peer(&client).unwrap();
        assert_eq!(server.pid, std::process::id());
        assert_eq!(client.pid, server.pid);
        assert_eq!(client.birth, server.birth);
        assert_eq!(client.image().unwrap(), expected);
    }

    #[tokio::test]
    async fn replacing_the_terminal_generation_never_runs_the_pane_query() {
        let mut path = rendezvous().unwrap().into_os_string();
        path.push(format!("-generation-fixture-{}", std::process::id()));
        let path = PathBuf::from(path);
        let listener = listen(&path).unwrap();
        let pid = std::process::id();
        let process = || Process::open(pid).unwrap();
        let image = process().image().unwrap();
        let ownership = Ownership {
            pane: TargetId("fixture-pane".into()),
            terminal: path,
            terminal_image: image,
            foreground: |_, _| panic!("terminal replacement must be rejected before the query"),
            terminal_generation: OnceLock::from((pid, process().birth - 1)),
            azami_image: image,
            provider_image: image,
            owner: process(),
            provider: process(),
            tool: process(),
        };
        let (result, accepted) = timeout(Duration::from_secs(5), async {
            tokio::join!(ownership.verify(), listener.accept())
        })
        .await
        .unwrap();
        assert_eq!(
            result.err().unwrap().kind(),
            io::ErrorKind::PermissionDenied
        );
        drop(accepted.unwrap());
    }

    #[test]
    fn remote_pipe_paths_are_rejected_before_connection() {
        assert!(local_pipe(Path::new(r"\\remote\pipe\azami")).is_err());
        assert!(local_pipe(Path::new(r"\\.\pipe\azami")).is_ok());
    }
}
