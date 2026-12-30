//! Windows private rendezvous and ownership evidence for native launches.

use interprocess::os::windows::{
    named_pipe::{PipeListenerOptions, pipe_mode::Bytes, tokio::PipeListener},
    security_descriptor::SecurityDescriptor,
};
use widestring::U16CString;
use winsafe::{HPROCESSLIST, co};

pub use azami_plugin::windows_process::{LocalPipe as OwnedPipe, Process, image};
pub type OwnedListener = PipeListener<Bytes, Bytes>;

fn denied() -> io::Error {
    io::ErrorKind::PermissionDenied.into()
}

/// Select the local rendezvous for this Windows logon.
pub fn rendezvous() -> io::Result<std::path::PathBuf> {
    let local = current_logon()?;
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
    let local = current_logon()?;
    let dacl =
        U16CString::from_str(format!("D:P(A;;GA;;;{})", local.sid)).map_err(io::Error::other)?;
    PipeListenerOptions::new()
        .path(local_pipe(path)?)
        .security_descriptor(Some(SecurityDescriptor::deserialize(&dacl)?))
        .create_tokio_duplex::<Bytes>()
}

/// Connect to Azami's local rendezvous and verify its server image.
pub fn connect(path: &Path, expected_image: (u64, u64)) -> io::Result<OwnedPipe> {
    connect_peer(path, expected_image).map(|(pipe, _)| pipe)
}

use std::{
    collections::{BTreeMap, VecDeque},
    io,
    path::Path,
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};

use azami_plugin::{
    HostUnavailable, TargetId,
    windows_process::{RegisteredProcess, connect_peer, current_logon, local_pipe},
    worker::{
        ContinuityLost, HostFuture, ObservationChange, ObservationSnapshot,
        ObservationSubscription, ObservationUpdates, OwnedLaunch, OwnedMessageSubmission,
        PaneObservation, Submission, SubmissionOutcome, WindowsForeground, WorkerHost,
    },
};
use tokio::{
    io::AsyncWriteExt as _,
    sync::watch,
    time::{Instant, sleep, sleep_until, timeout, timeout_at},
};

/// One authenticated Windows terminal connection and its pane query.
pub(crate) struct WindowsTerminal {
    /// The peer PID and birth time, available before querying the pane.
    pub instance: (u32, u64),
    /// The pane query on that authenticated connection.
    pub foreground: HostFuture<'static, std::io::Result<WindowsForeground>>,
    /// Verify that the pinned terminal process is still live.
    pub running: Box<dyn Fn() -> bool + Send + Sync>,
}

type TerminalEndpoint = Arc<dyn Fn(TargetId) -> io::Result<WindowsTerminal> + Send + Sync>;
type TerminalLabel =
    dyn Fn(TargetId, (u32, u64)) -> HostFuture<'static, io::Result<Option<String>>> + Send + Sync;
#[derive(Clone, PartialEq, Eq)]
struct WindowsPane {
    launch: OwnedLaunch,
    window_id: String,
    label: Option<String>,
}

type Panes = BTreeMap<String, WindowsPane>;
const CHECK_BUDGET: Duration = Duration::from_millis(500);

/// A foreground Windows provider that reports verified owned launches only.
pub(crate) struct WindowsOwnedHost {
    terminal: TerminalEndpoint,
    label: Box<TerminalLabel>,
    foreground_retry: Duration,
    azami_image: (u64, u64),
    panes: watch::Sender<Panes>,
    used: Mutex<BTreeMap<u32, u64>>,
    callers: Mutex<BTreeMap<String, OwnedLaunchVerifier>>,
    pub(super) deliveries: Arc<super::OwnedTaskRelay>,
}

impl WindowsOwnedHost {
    #[cfg(any(feature = "bundled-herdr", test))]
    pub(crate) fn new(
        terminal: impl Fn(TargetId) -> io::Result<WindowsTerminal> + Send + Sync + 'static,
        label: Box<TerminalLabel>,
        foreground_retry: Duration,
    ) -> io::Result<Self> {
        Ok(Self {
            terminal: Arc::new(terminal),
            label,
            foreground_retry,
            azami_image: image(&std::env::current_exe()?)?,
            panes: watch::Sender::default(),
            used: Mutex::default(),
            callers: Mutex::default(),
            deliveries: Arc::new(super::OwnedTaskRelay::new()),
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

    pub(super) async fn caller(&self, peer: &Process) -> Option<(String, String, String)> {
        let parents = parent_processes().ok()?;
        let (pane, verifier, registered) = {
            let callers = self.callers.lock().expect("owned launch callers");
            let panes = self.panes.borrow();
            let mut matching = callers.iter().filter_map(|(pane, verifier)| {
                let launch = panes.get(pane)?;
                peer.descends_from(verifier.0.provider.process(), |pid| {
                    parents.get(&pid).copied()
                })
                .then_some((pane, verifier, launch))
            });
            let (pane, verifier, launch) = matching.next()?;
            if matching.next().is_some() {
                return None;
            }
            (pane.clone(), verifier.clone(), launch.clone())
        };
        if timeout(CHECK_BUDGET, verifier.0.verify_caller(Some(peer)))
            .await
            .ok()?
            .ok()?
            != ForegroundEvidence::Provider
            || self.panes.borrow().get(&pane) != Some(&registered)
        {
            return None;
        }
        Some((
            pane,
            azami_client::OwnedSessionProvider::Codex
                .session_id(&hex::encode(registered.launch.id)),
            registered.launch.connection_generation.to_string(),
        ))
    }

    /// Publish while the verified pane, owner, tool and process chain all hold.
    pub(super) async fn track_owned_codex<F>(
        &self,
        pane: &TargetId,
        launch: OwnedLaunch,
        provider: (u32, (u64, u64)),
        mut owner: OwnedPipe,
        mut tool: OwnedPipe,
        dispatch: impl FnOnce(OwnedPipe, OwnedPipe, watch::Receiver<bool>, OwnedLaunchVerifier) -> F
        + Send,
    ) -> io::Result<()>
    where
        F: std::future::Future<Output = ()> + Send,
    {
        let deadline = Instant::now() + CHECK_BUDGET;
        let verifier = OwnedLaunchVerifier(Arc::new(Ownership {
            pane: pane.clone(),
            terminal: Arc::clone(&self.terminal),
            terminal_generation: OnceLock::new(),
            window_id: OnceLock::new(),
            owner: RegisteredProcess::new(Process::peer(&owner)?, self.azami_image)?,
            provider: RegisteredProcess::new(Process::open(provider.0)?, provider.1)?,
            codex_tool: RegisteredProcess::new(Process::peer(&tool)?, self.azami_image)?,
        }));
        verify_initial(deadline, self.foreground_retry, || verifier.0.verify()).await?;
        let window_id = verifier.window_id().ok_or_else(denied)?;
        let owner_process = verifier.0.owner.process();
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
                    panes.insert(
                        pane.0.clone(),
                        WindowsPane {
                            launch,
                            window_id,
                            label: None,
                        },
                    );
                    true
                })
            {
                return Err(denied());
            }
            used.insert(owner_process.pid, owner_process.birth);
        }
        self.callers
            .lock()
            .expect("owned launch callers")
            .insert(pane.0.clone(), verifier.clone());
        let (live, lifetime) = watch::channel(true);
        let _registration = core::mem::DropGuard::new((), |()| {
            live.send_replace(false);
            self.callers
                .lock()
                .expect("owned launch callers")
                .remove(&pane.0);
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
        let dispatch = dispatch(owner, tool, lifetime, verifier.clone());
        tokio::pin!(dispatch);
        let terminal_generation = *verifier.0.terminal_generation.get().ok_or_else(denied)?;
        loop {
            tokio::select! {
                biased;
                () = &mut dispatch => return Ok(()),
                current = async {
                    sleep(Duration::from_secs(1)).await;
                    if !verifier.verify().await {
                        return None;
                    }
                    Some(timeout(CHECK_BUDGET, (self.label)(pane.clone(), terminal_generation))
                        .await.ok().and_then(Result::ok).flatten())
                } => {
                    let Some(label) = current else { return Ok(()) };
                    self.panes.send_if_modified(|panes| {
                        let Some(current) = panes.get_mut(&pane.0) else { return false };
                        if current.label == label {
                            return false;
                        }
                        current.label = label;
                        true
                    });
                },
            }
        }
    }
}

#[derive(Clone)]
pub(super) struct OwnedLaunchVerifier(Arc<Ownership>);

struct Ownership {
    pane: TargetId,
    terminal: TerminalEndpoint,
    terminal_generation: OnceLock<(u32, u64)>,
    window_id: OnceLock<String>,
    owner: RegisteredProcess,
    provider: RegisteredProcess,
    codex_tool: RegisteredProcess,
}

impl OwnedLaunchVerifier {
    pub(super) fn window_id(&self) -> Option<String> {
        self.0.window_id.get().cloned()
    }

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

async fn verify_initial<F>(
    deadline: Instant,
    retry: Duration,
    mut check: impl FnMut() -> F + Send,
) -> io::Result<()>
where
    F: std::future::Future<Output = io::Result<ForegroundEvidence>> + Send,
{
    timeout_at(deadline, async {
        check_deadline(deadline)?;
        let initial = check().await?;
        check_deadline(deadline)?;
        match initial {
            ForegroundEvidence::Provider => return Ok(()),
            ForegroundEvidence::ShellOnly => sleep(retry).await,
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
        self.verify_caller(None).await
    }

    async fn verify_caller(&self, caller: Option<&Process>) -> io::Result<ForegroundEvidence> {
        let terminal = (self.terminal)(self.pane.clone())?;
        let generation = terminal.instance;
        if *self.terminal_generation.get_or_init(|| generation) != generation {
            return Err(denied());
        }
        let info = terminal.foreground.await?;
        self.owner.verify()?;
        self.provider.verify()?;
        self.codex_tool.verify()?;
        let shell = Process::open(info.shell_pid)?;
        let provider = self.provider.process();
        let chain = [
            &shell,
            self.owner.process(),
            provider,
            self.codex_tool.process(),
        ];
        let parents = parent_processes()?;
        let parent = |pid| parents.get(&pid).copied();
        if !chain
            .windows(2)
            .all(|pair| pair[1].descends_from(pair[0], parent))
            || !chain.iter().all(|process| process.running())
            || !(terminal.running)()
            || caller.is_some_and(|caller| !caller.descends_from(provider, parent))
        {
            return Err(denied());
        }
        let window_id = format!(
            "win:{}:{}:{}:{}",
            generation.0, generation.1, shell.pid, shell.birth
        );
        if self.window_id.get_or_init(|| window_id.clone()) != &window_id {
            return Err(denied());
        }
        Ok(foreground_evidence(&info, provider.pid))
    }
}

fn parent_processes() -> io::Result<BTreeMap<u32, u32>> {
    let mut snapshot = HPROCESSLIST::CreateToolhelp32Snapshot(co::TH32CS::SNAPPROCESS, None)
        .map_err(|_| denied())?;
    snapshot
        .iter_processes()
        .map(|entry| entry.map(|entry| (entry.th32ProcessID, entry.th32ParentProcessID)))
        .collect::<Result<_, _>>()
        .map_err(|_| denied())
}

struct Changes {
    current: Panes,
    receiver: watch::Receiver<Panes>,
    queued: VecDeque<ObservationChange>,
}

fn observation(pane: &str, observed: &WindowsPane) -> PaneObservation {
    PaneObservation {
        alternate_target_id: None,
        kind: azami_plugin::worker::TargetKind::NativeTerminal,
        target: TargetId(pane.to_owned()),
        window_id: observed
            .launch
            .message_delivery_supported
            .then(|| observed.window_id.clone()),
        workspace_id: None,
        label: observed.label.clone(),
        session: None,
    }
}

impl ObservationUpdates for Changes {
    fn owned_launch(&self, target: &TargetId) -> Option<OwnedLaunch> {
        self.current.get(&target.0).map(|pane| pane.launch.clone())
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
                        .map(|(pane, current)| {
                            ObservationChange::PaneUpdated(observation(pane, current))
                        }),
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
        let panes = current
            .iter()
            .map(|(pane, current)| observation(pane, current))
            .collect();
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

    fn submit_owned_message<'a>(
        &'a self,
        message: OwnedMessageSubmission<'a>,
    ) -> HostFuture<'a, SubmissionOutcome> {
        Box::pin(self.deliveries.submit_message(message))
    }

    fn submit<'a>(&'a self, _: Submission<'a>) -> HostFuture<'a, SubmissionOutcome> {
        Box::pin(std::future::ready(SubmissionOutcome::Unavailable))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    const FOREGROUND_RETRY: Duration = Duration::from_millis(140);
    const SHELL_PID: u32 = 10;
    const PROVIDER_PID: u32 = 20;

    #[tokio::test]
    async fn owned_windows_observations_include_the_live_pane_label() {
        let host = WindowsOwnedHost::new(
            |_| unreachable!(),
            Box::new(|_, _| unreachable!()),
            FOREGROUND_RETRY,
        )
        .unwrap();
        let launch = OwnedLaunch {
            provider: azami_plugin::worker::OwnedLaunchProvider::Codex,
            id: [1; 16],
            connection_generation: "fixture-generation".into(),
            task_delivery_supported: false,
            message_delivery_supported: true,
            ended_launch_id: None,
        };
        let pane = "fixture-pane";
        host.panes.send_modify(|panes| {
            panes.insert(
                pane.into(),
                WindowsPane {
                    launch: launch.clone(),
                    window_id: "fixture-window".into(),
                    label: Some("first label".into()),
                },
            );
        });
        let mut observed = host.observe().await.unwrap();
        assert_eq!(
            observed.initial.panes[0].label.as_deref(),
            Some("first label")
        );
        for replacement in [Some("renamed"), None] {
            host.panes.send_modify(|panes| {
                panes.get_mut(pane).unwrap().label = replacement.map(str::to_owned);
            });
            let change = timeout(Duration::from_secs(1), observed.updates.next())
                .await
                .unwrap()
                .unwrap();
            let ObservationChange::PaneUpdated(updated) = change else {
                panic!("a label change updates the existing pane")
            };
            assert_eq!(updated.target.0, pane);
            assert_eq!(updated.window_id.as_deref(), Some("fixture-window"));
            assert_eq!(updated.label.as_deref(), replacement);
            assert_eq!(
                observed.updates.owned_launch(&updated.target),
                Some(launch.clone())
            );
        }
    }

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
        let result = verify_initial(started + CHECK_BUDGET, FOREGROUND_RETRY, || {
            let pid = snapshots.next().expect("at most two foreground checks");
            std::future::ready(Ok(foreground(&[pid])))
        })
        .await;
        assert_eq!(snapshots.len(), 0, "one fresh foreground check is required");
        assert!(started.elapsed() >= FOREGROUND_RETRY);
        assert!(started.elapsed() < FOREGROUND_RETRY + Duration::from_millis(5));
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
            let result = verify_initial(started + CHECK_BUDGET, FOREGROUND_RETRY, || {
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
        let result = verify_initial(started + CHECK_BUDGET, FOREGROUND_RETRY, || {
            std::future::ready(Err(denied()))
        })
        .await;
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(started.elapsed(), Duration::ZERO);
    }

    #[tokio::test(start_paused = true)]
    async fn initial_verification_refuses_identity_lost_during_cache_wait() {
        let started = Instant::now();
        let mut checks = [Ok(foreground(&[SHELL_PID])), Err(denied())].into_iter();
        let error = verify_initial(started + CHECK_BUDGET, FOREGROUND_RETRY, || {
            std::future::ready(checks.next().expect("at most two checks"))
        })
        .await
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(checks.len(), 0);
        assert!(started.elapsed() >= FOREGROUND_RETRY);
    }

    #[tokio::test(start_paused = true)]
    async fn initial_verification_refuses_a_late_success_from_synchronous_recheck() {
        let deadline = Instant::now() + CHECK_BUDGET;
        let mut calls = 0;
        let error = verify_initial(deadline, FOREGROUND_RETRY, || {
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

    #[cfg(feature = "bundled-herdr")]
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
            terminal: Arc::new({
                let terminal = azami_plugin_herdr::windows_foreground::WindowsTerminalHost::new(
                    &path,
                    &std::env::current_exe().unwrap(),
                )
                .unwrap();
                move |pane| {
                    let authenticated = terminal.open()?;
                    let instance = authenticated.instance();
                    let (_, running) = authenticated.observe(pane);
                    Ok(WindowsTerminal {
                        instance,
                        foreground: Box::pin(async {
                            panic!("terminal replacement must be rejected before the query")
                        }),
                        running: Box::new(running),
                    })
                }
            }),
            terminal_generation: OnceLock::from((pid, process().birth - 1)),
            window_id: OnceLock::new(),
            owner: RegisteredProcess::new(process(), image).unwrap(),
            provider: RegisteredProcess::new(process(), image).unwrap(),
            codex_tool: RegisteredProcess::new(process(), image).unwrap(),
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

    #[tokio::test]
    async fn registered_processes_require_the_same_launch_and_live_job() {
        use process_wrap::tokio::{CommandWrap, JobObject, KillOnDrop};
        use std::process::Stdio;

        let exe = std::env::current_exe().unwrap();
        let pid = std::process::id();
        let local =
            RegisteredProcess::new(Process::open(pid).unwrap(), image(&exe).unwrap()).unwrap();
        let mut wrong_generation = Process::open(pid).unwrap();
        wrong_generation.birth -= 1;
        let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap());
        let executable = system.join("System32").join("cmd.exe");
        let mut command = tokio::process::Command::new(&executable);
        command
            .args(["/D", "/Q", "/C", "set /p fixture="])
            .stdin(Stdio::piped());
        let mut child = CommandWrap::from(command)
            .wrap(KillOnDrop)
            .wrap(JobObject)
            .spawn()
            .unwrap();
        let child_pid = child.id().unwrap();
        let registered = RegisteredProcess::new(
            Process::open(child_pid).unwrap(),
            image(&executable).unwrap(),
        )
        .unwrap();
        let parents = parent_processes().unwrap();
        let parent = |pid| parents.get(&pid).copied();

        assert!(registered.process().descends_from(local.process(), parent));
        assert!(
            !registered
                .process()
                .descends_from(&wrong_generation, parent)
        );
        assert!(!local.process().descends_from(registered.process(), parent));
        assert!(
            RegisteredProcess::new(Process::open(child_pid).unwrap(), image(&exe).unwrap())
                .is_err()
        );
        assert!(Process::open(u32::MAX).is_err());

        child.start_kill().unwrap();
        timeout(Duration::from_secs(5), child.wait())
            .await
            .unwrap()
            .unwrap();
        assert!(registered.process().wait_for_exit(0).unwrap());
        assert_eq!(
            registered.verify().unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
    }

    #[test]
    #[ignore = "requires a live process in the selected Windows logon"]
    fn registered_process_logon_boundary() {
        let pid = std::env::var("AZAMI_TEST_WINDOWS_PROCESS_PID")
            .unwrap()
            .parse()
            .unwrap();
        let exe = std::env::var_os("AZAMI_TEST_WINDOWS_PROCESS_IMAGE").unwrap();
        let result = Process::open(pid)
            .and_then(|process| RegisteredProcess::new(process, image(Path::new(&exe))?));
        match std::env::var("AZAMI_TEST_WINDOWS_PROCESS_ACCESS")
            .unwrap()
            .as_str()
        {
            "allow" => assert!(result.is_ok()),
            "deny" => assert_eq!(
                result.err().unwrap().kind(),
                io::ErrorKind::PermissionDenied
            ),
            _ => panic!("expected allow or deny"),
        }
    }

    #[test]
    fn remote_pipe_paths_are_rejected_before_connection() {
        assert!(local_pipe(Path::new(r"\\remote\pipe\azami")).is_err());
        assert!(local_pipe(Path::new(r"\\.\pipe\azami")).is_ok());
    }
}
