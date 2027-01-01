//! Launches the Worker verified on this Windows logon.
//!
//! A launcher names the processes it started. The Worker opens each one itself and
//! requires it to descend from the launcher at the other end of the pipe.

use std::{collections::BTreeMap, io, path::PathBuf, sync::Arc, time::Duration};

use azami_plugin::{
    NonSubmissionReason,
    windows_process::{LocalPipe, Process},
};
use azami_worker::launched_codex::{CodexSubmission, LaunchedCodexInput, submit_to_launched_codex};
use serde::{Deserialize, Serialize};
use tokio::{
    io::AsyncReadExt as _,
    sync::watch,
    time::{error::Elapsed, sleep, timeout},
};

use crate::windows_launch::{parent_processes, read_frame};

const EXIT_CHECK: Duration = Duration::from_secs(1);

const CLAIM_LIMIT: Duration = Duration::from_secs(2);

/// A process named by its launcher, with the image the launcher started.
///
/// The launcher holds the process open until the Worker answers, so Windows cannot
/// give its ID to another process in between.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub(crate) struct NamedProcess {
    pub(crate) pid: u32,
    pub(crate) image: (u64, u64),
}

/// What a launcher asks the Worker to register.
#[derive(Serialize, Deserialize)]
pub(crate) struct LaunchClaim {
    /// The agent process that later callers must descend from.
    pub(crate) agent: NamedProcess,
    pub(crate) provider: Provider,
}

/// Evidence that only one provider has. A variant cannot omit what it requires.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) enum Provider {
    /// The conversation reported at startup. `/clear` and `/resume` can replace it
    /// without another report, so it does not identify the current conversation.
    Claude { startup_conversation: [u8; 16] },
    /// The app server is the agent. Its conversation can change at any time, so a
    /// delivery asks the server instead of reading it here.
    Codex {
        /// The terminal that shows the server's conversation.
        terminal: NamedProcess,
        /// The socket that the launcher chose for this server alone.
        socket: PathBuf,
    },
}

/// The PID and creation time of an agent process.
pub(crate) type LaunchKey = (u32, u64);

/// The launcher, the agent and every process the provider requires. The open handles
/// keep Windows from reusing their process IDs.
type Processes = Arc<[Process]>;

fn running(processes: &Processes) -> bool {
    processes.iter().all(Process::running)
}

/// A verified launch.
#[derive(Clone)]
pub(crate) struct Launch {
    processes: Processes,
    provider: Provider,
}

/// Verified launches by their agent process.
pub(crate) type Launches = BTreeMap<LaunchKey, Launch>;

#[derive(Debug, thiserror::Error)]
pub(crate) enum RegistrationError {
    #[error("a launch process could not be verified")]
    Process(#[from] io::Error),
    #[error("a launch process runs a different executable")]
    Image,
    #[error("a launch process was not started by this launcher")]
    Ancestry,
    #[error("the launcher did not name its processes in time")]
    Timeout(#[from] Elapsed),
    #[error("this agent process is already registered")]
    Duplicate,
}

/// The launches one Worker currently holds.
pub(crate) struct LaunchRegistry {
    azami_image: (u64, u64),
    launches: watch::Sender<Launches>,
}

impl LaunchRegistry {
    pub(crate) fn new(azami_image: (u64, u64)) -> Self {
        Self {
            azami_image,
            launches: watch::Sender::default(),
        }
    }

    /// Verify the launcher at the other end of the pipe and every process it names.
    ///
    /// Executables are compared only here. An agent can replace its own executable
    /// while it runs, so a held registration checks the pinned processes instead.
    pub(crate) fn register(
        &self,
        launcher: &LocalPipe,
        claim: &LaunchClaim,
    ) -> Result<Registration<'_>, RegistrationError> {
        let launcher = Process::peer(launcher)?;
        if launcher.image()? != self.azami_image {
            return Err(RegistrationError::Image);
        }
        let terminal = match &claim.provider {
            Provider::Claude { .. } => None,
            Provider::Codex { terminal, .. } => Some(terminal),
        };
        let mut processes = vec![launcher];
        for named in std::iter::once(&claim.agent).chain(terminal) {
            let process = Process::open(named.pid)?;
            if process.image()? != named.image {
                return Err(RegistrationError::Image);
            }
            processes.push(process);
        }
        // Read the process list only after every process is held open.
        let parents = parent_processes()?;
        if !processes[1..]
            .iter()
            .all(|process| process.descends_from(&processes[0], |pid| parents.get(&pid).copied()))
        {
            return Err(RegistrationError::Ancestry);
        }
        let key = (processes[1].pid, processes[1].birth);
        let processes = Processes::from(processes);
        let launch = Launch {
            processes: Arc::clone(&processes),
            provider: claim.provider.clone(),
        };
        if !self.launches.send_if_modified(|launches| {
            if launches.contains_key(&key) {
                return false;
            }
            launches.insert(key, launch);
            true
        }) {
            return Err(RegistrationError::Duplicate);
        }
        Ok(Registration {
            registry: self,
            key,
            processes,
        })
    }

    /// Hold the launch its launcher names until either side ends.
    pub(crate) async fn serve(&self, mut launcher: LocalPipe) -> Result<(), RegistrationError> {
        let claim = timeout(CLAIM_LIMIT, read_frame(&mut launcher)).await??;
        let registration = self.register(&launcher, &claim)?;
        tokio::select! {
            _ = launcher.read_u8() => {}
            () = registration.ended() => {}
        }
        Ok(())
    }

    /// Follow the registered launches.
    pub(crate) fn launches(&self) -> watch::Receiver<Launches> {
        self.launches.subscribe()
    }

    /// Submit to the Codex launch if it is still the one registered under this key.
    pub(crate) async fn submit_codex(
        &self,
        key: LaunchKey,
        input: LaunchedCodexInput<'_>,
    ) -> CodexSubmission {
        let Some(launch) = self.launches.borrow().get(&key).cloned() else {
            return CodexSubmission::NotSubmitted(NonSubmissionReason::AgentMissing);
        };
        let Provider::Codex { socket, .. } = &launch.provider else {
            return CodexSubmission::NotSubmitted(NonSubmissionReason::RejectedBeforeInput);
        };
        submit_to_launched_codex(
            socket,
            || self.launches.borrow().contains_key(&key) && running(&launch.processes),
            input,
        )
        .await
    }
}

/// Keeps one launch registered. Dropping it removes the launch.
pub(crate) struct Registration<'a> {
    registry: &'a LaunchRegistry,
    key: LaunchKey,
    processes: Processes,
}

impl Registration<'_> {
    /// Wait until the launcher, the agent or another required process exits.
    pub(crate) async fn ended(&self) {
        // The launcher closes its pipe as soon as the agent exits. This check covers a
        // launcher that stops without closing it.
        while running(&self.processes) {
            sleep(EXIT_CHECK).await;
        }
    }
}

impl Drop for Registration<'_> {
    fn drop(&mut self) {
        self.registry.launches.send_modify(|launches| {
            launches.remove(&self.key);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        windows_launch::{connect, listen},
        windows_socket,
    };
    use azami_plugin::windows_process::image;
    use futures_util::{SinkExt as _, StreamExt as _};
    use serde_json::json;
    use socket2::Socket;
    use std::{
        path::Path,
        process::{Child, Command, Stdio},
    };
    use tokio_tungstenite::tungstenite::Message;
    use uuid::Uuid;

    /// The body of a stand-in agent. It exits when its input closes.
    #[test]
    fn stand_in_agent() {
        if std::env::var_os("AZAMI_TEST_STAND_IN").is_some() {
            let _ = io::copy(&mut io::stdin().lock(), &mut io::sink());
        }
    }

    fn start_agent(executable: &Path) -> Child {
        Command::new(executable)
            .args(["--exact", "windows_registration::tests::stand_in_agent"])
            .env("AZAMI_TEST_STAND_IN", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap()
    }

    fn stop(mut agent: Child) {
        drop(agent.stdin.take());
        agent.wait().unwrap();
    }

    struct Fixture {
        registry: LaunchRegistry,
        executable: PathBuf,
        /// The Worker's end. This test process is the launcher at the other end.
        launcher: LocalPipe,
        _client: LocalPipe,
    }

    impl Fixture {
        async fn new() -> Self {
            let executable = std::env::current_exe().unwrap();
            let azami = image(&executable).unwrap();
            let path = PathBuf::from(format!(r"\\.\pipe\azami-registration-{}", Uuid::new_v4()));
            let listener = listen(&path).unwrap();
            let (client, launcher) = tokio::join!(
                async { connect(&path, azami).await.unwrap() },
                listener.accept()
            );
            Self {
                registry: LaunchRegistry::new(azami),
                executable,
                launcher: launcher.unwrap(),
                _client: client,
            }
        }

        fn claim(&self, pid: u32) -> LaunchClaim {
            LaunchClaim {
                agent: NamedProcess {
                    pid,
                    image: image(&self.executable).unwrap(),
                },
                provider: Provider::Claude {
                    startup_conversation: *Uuid::new_v4().as_bytes(),
                },
            }
        }

        fn registered(&self) -> usize {
            self.registry.launches().borrow().len()
        }

        /// Prove that the refusal left the registry able to accept a valid claim.
        fn accepts_a_valid_claim(&self) {
            assert_eq!(self.registered(), 0);
            let agent = start_agent(&self.executable);
            let registration = self
                .registry
                .register(&self.launcher, &self.claim(agent.id()));
            assert!(registration.is_ok());
            assert_eq!(self.registered(), 1);
            drop(registration);
            stop(agent);
        }
    }

    /// A registered Codex launch whose stand-in server answers from this process.
    struct Codex {
        fixture: Fixture,
        server: Option<Child>,
        terminal: Option<Child>,
        listener: Socket,
        claim: LaunchClaim,
        _directory: tempfile::TempDir,
    }

    const CONVERSATION: &str = "a0000000-0000-0000-0000-000000000000";

    impl Codex {
        async fn new() -> Self {
            let fixture = Fixture::new().await;
            let directory = tempfile::tempdir().unwrap();
            let socket = directory.path().join("app.sock");
            let listener = windows_socket::listen(&socket);
            let server = start_agent(&fixture.executable);
            let terminal = start_agent(&fixture.executable);
            let mut claim = fixture.claim(server.id());
            claim.provider = Provider::Codex {
                terminal: NamedProcess {
                    pid: terminal.id(),
                    image: claim.agent.image,
                },
                socket,
            };
            Self {
                fixture,
                server: Some(server),
                terminal: Some(terminal),
                listener,
                claim,
                _directory: directory,
            }
        }

        fn register(&self) -> Registration<'_> {
            self.fixture
                .registry
                .register(&self.fixture.launcher, &self.claim)
                .unwrap()
        }

        /// Submit once and return the outcome with the number of inputs that arrived.
        async fn submit(&self, key: LaunchKey) -> (CodexSubmission, usize) {
            self.submit_while(key, || {}).await
        }

        /// Submit once and call `after_conversation` before the server confirms it.
        async fn submit_while(
            &self,
            key: LaunchKey,
            after_conversation: impl FnMut(),
        ) -> (CodexSubmission, usize) {
            let limit = Duration::from_secs(5);
            let submission = self.fixture.registry.submit_codex(
                key,
                LaunchedCodexInput {
                    conversation: CONVERSATION,
                    text: "hello",
                    message_id: "message",
                    deadline: std::time::Instant::now() + limit,
                    suspend_deadline: Duration::MAX,
                },
            );
            timeout(limit * 2, async {
                tokio::join!(submission, answer(&self.listener, after_conversation))
            })
            .await
            .unwrap()
        }
    }

    impl Drop for Codex {
        fn drop(&mut self) {
            self.server
                .take()
                .into_iter()
                .chain(self.terminal.take())
                .for_each(stop);
        }
    }

    async fn answer(listener: &Socket, mut after_conversation: impl FnMut()) -> usize {
        let stream = windows_socket::accept(listener).await;
        let mut wire = tokio_tungstenite::accept_async(stream).await.unwrap();
        let mut inputs = 0;
        while let Some(Ok(Message::Text(request))) = wire.next().await {
            let request: serde_json::Value = serde_json::from_str(&request).unwrap();
            let result = match request["method"].as_str().unwrap() {
                "initialized" => continue,
                "thread/loaded/list" => json!({"data": [CONVERSATION]}),
                "thread/read" => {
                    after_conversation();
                    json!({"thread": {"id": CONVERSATION}})
                }
                "thread/queue/add" => {
                    inputs += 1;
                    json!({})
                }
                _ => json!({}),
            };
            let reply = json!({"id": request["id"], "result": result});
            wire.send(Message::text(reply.to_string())).await.unwrap();
        }
        inputs
    }

    #[tokio::test]
    async fn a_codex_launch_takes_input_while_all_its_processes_run() {
        let codex = Codex::new().await;
        let registration = codex.register();
        assert_eq!(
            codex.submit(registration.key).await,
            (CodexSubmission::Queued, 1)
        );
    }

    #[tokio::test]
    async fn a_codex_launch_that_ends_during_the_checks_receives_nothing() {
        let codex = Codex::new().await;
        let registration = codex.register();
        let key = registration.key;
        // Every process still runs. Only the registration ends.
        let mut registration = Some(registration);
        assert_eq!(
            codex.submit_while(key, || drop(registration.take())).await,
            (
                CodexSubmission::NotSubmitted(NonSubmissionReason::AgentMissing),
                0
            )
        );
    }

    #[tokio::test]
    async fn another_server_at_the_same_socket_receives_nothing() {
        let mut codex = Codex::new().await;
        let (server, terminal) = (codex.server.take(), codex.terminal.take());
        let registration = codex.register();
        // The listener keeps answering in place of the server that exits.
        stop(server.unwrap());
        assert_eq!(codex.fixture.registered(), 1);
        assert_eq!(
            codex.submit(registration.key).await,
            (
                CodexSubmission::NotSubmitted(NonSubmissionReason::AgentMissing),
                0
            )
        );
        stop(terminal.unwrap());
    }

    #[tokio::test]
    async fn a_codex_server_without_its_terminal_receives_nothing() {
        let mut codex = Codex::new().await;
        let terminal = codex.terminal.take();
        let registration = codex.register();
        stop(terminal.unwrap());
        assert_eq!(
            codex.submit(registration.key).await,
            (
                CodexSubmission::NotSubmitted(NonSubmissionReason::AgentMissing),
                0
            )
        );
        timeout(Duration::from_secs(5), registration.ended())
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn a_codex_terminal_the_launcher_did_not_start_is_refused() {
        let mut codex = Codex::new().await;
        let parent = parent_processes().unwrap()[&std::process::id()];
        let Provider::Codex { terminal, .. } = &mut codex.claim.provider else {
            unreachable!();
        };
        *terminal = NamedProcess {
            pid: parent,
            image: Process::open(parent).unwrap().image().unwrap(),
        };
        assert!(matches!(
            codex
                .fixture
                .registry
                .register(&codex.fixture.launcher, &codex.claim),
            Err(RegistrationError::Ancestry)
        ));
        assert_eq!(codex.fixture.registered(), 0);
    }

    #[tokio::test]
    async fn a_launch_is_registered_until_its_agent_exits() {
        let fixture = Fixture::new().await;
        let (first, second) = (
            start_agent(&fixture.executable),
            start_agent(&fixture.executable),
        );
        let first_registration = fixture
            .registry
            .register(&fixture.launcher, &fixture.claim(first.id()))
            .unwrap();
        let second_registration = fixture
            .registry
            .register(&fixture.launcher, &fixture.claim(second.id()))
            .unwrap();
        assert_eq!(fixture.registered(), 2);
        // Another claim for the same agent process is refused, whatever it carries.
        assert!(matches!(
            fixture
                .registry
                .register(&fixture.launcher, &fixture.claim(first.id())),
            Err(RegistrationError::Duplicate)
        ));

        stop(first);
        timeout(Duration::from_secs(5), first_registration.ended())
            .await
            .unwrap();
        drop(first_registration);
        assert_eq!(fixture.registered(), 1);
        assert!(
            timeout(EXIT_CHECK * 2, second_registration.ended())
                .await
                .is_err()
        );
        stop(second);
    }

    #[tokio::test]
    async fn a_process_the_launcher_did_not_start_is_refused() {
        let fixture = Fixture::new().await;
        let parent = parent_processes().unwrap()[&std::process::id()];
        let mut claim = fixture.claim(parent);
        claim.agent.image = Process::open(parent).unwrap().image().unwrap();
        assert!(matches!(
            fixture.registry.register(&fixture.launcher, &claim),
            Err(RegistrationError::Ancestry)
        ));
        fixture.accepts_a_valid_claim();
    }

    #[tokio::test]
    async fn a_different_executable_is_refused() {
        let fixture = Fixture::new().await;
        let agent = start_agent(&fixture.executable);
        let mut claim = fixture.claim(agent.id());
        claim.agent.image.1 ^= 1;
        assert!(matches!(
            fixture.registry.register(&fixture.launcher, &claim),
            Err(RegistrationError::Image)
        ));
        stop(agent);
        fixture.accepts_a_valid_claim();
    }

    #[tokio::test]
    async fn a_launcher_other_than_azami_is_refused() {
        let fixture = Fixture::new().await;
        let agent = start_agent(&fixture.executable);
        let mut other = image(&fixture.executable).unwrap();
        other.1 ^= 1;
        let registry = LaunchRegistry::new(other);
        assert!(matches!(
            registry.register(&fixture.launcher, &fixture.claim(agent.id())),
            Err(RegistrationError::Image)
        ));
        assert!(registry.launches().borrow().is_empty());
        stop(agent);
    }

    #[tokio::test]
    async fn an_agent_updated_before_its_registration_is_accepted() {
        let fixture = Fixture::new().await;
        let directory = tempfile::tempdir().unwrap();
        let executable = directory.path().join("claude.exe");
        std::fs::copy(&fixture.executable, &executable).unwrap();
        // The launcher reads the image before it starts the agent.
        let started = image(&executable).unwrap();
        let agent = start_agent(&executable);
        std::fs::rename(&executable, directory.path().join("claude.old")).unwrap();
        std::fs::write(&executable, b"updated").unwrap();
        let mut claim = fixture.claim(agent.id());
        claim.agent.image = started;
        assert!(fixture.registry.register(&fixture.launcher, &claim).is_ok());
        stop(agent);
    }

    #[tokio::test]
    async fn an_agent_that_updates_its_own_executable_stays_registered() {
        let fixture = Fixture::new().await;
        let directory = tempfile::tempdir().unwrap();
        let executable = directory.path().join("claude.exe");
        std::fs::copy(&fixture.executable, &executable).unwrap();
        let agent = start_agent(&executable);
        let mut claim = fixture.claim(agent.id());
        claim.agent.image = image(&executable).unwrap();
        let registration = fixture
            .registry
            .register(&fixture.launcher, &claim)
            .unwrap();

        std::fs::rename(&executable, directory.path().join("claude.old")).unwrap();
        std::fs::write(&executable, b"updated").unwrap();
        assert!(timeout(EXIT_CHECK * 2, registration.ended()).await.is_err());
        assert_eq!(fixture.registered(), 1);
        drop(registration);
        stop(agent);
    }
}
