//! Launches the Worker verified on this Windows logon.
//!
//! A launcher names the processes it started. The Worker opens each one itself and
//! requires it to descend from the launcher at the other end of the pipe.

use std::{collections::BTreeMap, io, time::Duration};

use azami_plugin::windows_process::{LocalPipe, Process};
use serde::{Deserialize, Serialize};
use tokio::{
    io::AsyncReadExt as _,
    sync::watch,
    time::{error::Elapsed, sleep, timeout},
};

use crate::windows_launch::{parent_processes, read_frame};

const EXIT_CHECK: Duration = Duration::from_secs(1);

const CLAIM_LIMIT: Duration = Duration::from_secs(2);

/// A launch ID chosen once by its launcher.
pub(crate) type LaunchId = [u8; 16];

/// A process named by its launcher, with the image the launcher started.
///
/// The launcher holds the process open until the Worker answers, so Windows cannot
/// give its ID to another process in between.
#[derive(Serialize, Deserialize)]
pub(crate) struct NamedProcess {
    pub(crate) pid: u32,
    pub(crate) image: (u64, u64),
}

/// What a launcher asks the Worker to register.
#[derive(Serialize, Deserialize)]
pub(crate) struct LaunchClaim {
    pub(crate) id: LaunchId,
    /// The agent process that later callers must descend from.
    pub(crate) agent: NamedProcess,
    pub(crate) provider: ProviderClaim,
}

/// Evidence that only one provider has. A variant cannot omit what it requires.
#[derive(Serialize, Deserialize)]
pub(crate) enum ProviderClaim {
    /// The conversation reported at startup. `/clear` and `/resume` can replace it
    /// without another report, so it does not identify the current conversation.
    Claude { startup_conversation: [u8; 16] },
}

/// A verified launch, visible while its registration is held.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RegisteredLaunch {
    /// The PID and creation time of the agent process.
    pub(crate) agent: (u32, u64),
    pub(crate) provider: RegisteredProvider,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum RegisteredProvider {
    Claude { startup_conversation: [u8; 16] },
}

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
    #[error("this launch is already registered")]
    Duplicate,
}

/// The launches one Worker currently holds.
pub(crate) struct LaunchRegistry {
    azami_image: (u64, u64),
    launches: watch::Sender<BTreeMap<LaunchId, RegisteredLaunch>>,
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
        let agent = Process::open(claim.agent.pid)?;
        if launcher.image()? != self.azami_image || agent.image()? != claim.agent.image {
            return Err(RegistrationError::Image);
        }
        // Read the process list only after both processes are held open.
        let parents = parent_processes()?;
        if !agent.descends_from(&launcher, |pid| parents.get(&pid).copied()) {
            return Err(RegistrationError::Ancestry);
        }
        let launch = RegisteredLaunch {
            agent: (agent.pid, agent.birth),
            provider: match claim.provider {
                ProviderClaim::Claude {
                    startup_conversation,
                } => RegisteredProvider::Claude {
                    startup_conversation,
                },
            },
        };
        if !self.launches.send_if_modified(|launches| {
            if launches.contains_key(&claim.id) {
                return false;
            }
            launches.insert(claim.id, launch);
            true
        }) {
            return Err(RegistrationError::Duplicate);
        }
        Ok(Registration {
            registry: self,
            id: claim.id,
            launcher,
            agent,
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
    pub(crate) fn launches(&self) -> watch::Receiver<BTreeMap<LaunchId, RegisteredLaunch>> {
        self.launches.subscribe()
    }
}

/// Keeps one launch registered. Dropping it removes the launch.
pub(crate) struct Registration<'a> {
    registry: &'a LaunchRegistry,
    id: LaunchId,
    launcher: Process,
    agent: Process,
}

impl Registration<'_> {
    /// Wait until the launcher, the agent or another required process exits.
    pub(crate) async fn ended(&self) {
        // The launcher closes its pipe as soon as the agent exits. This check covers a
        // launcher that stops without closing it.
        while self.launcher.running() && self.agent.running() {
            sleep(EXIT_CHECK).await;
        }
    }
}

impl Drop for Registration<'_> {
    fn drop(&mut self) {
        self.registry.launches.send_modify(|launches| {
            launches.remove(&self.id);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::windows_launch::{connect, listen};
    use azami_plugin::windows_process::image;
    use std::{
        path::{Path, PathBuf},
        process::{Child, Command, Stdio},
    };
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
                id: *Uuid::new_v4().as_bytes(),
                agent: NamedProcess {
                    pid,
                    image: image(&self.executable).unwrap(),
                },
                provider: ProviderClaim::Claude {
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

    #[tokio::test]
    async fn a_launch_is_registered_until_its_agent_exits() {
        let fixture = Fixture::new().await;
        let (first, second) = (
            start_agent(&fixture.executable),
            start_agent(&fixture.executable),
        );
        let claim = fixture.claim(first.id());
        let first_registration = fixture
            .registry
            .register(&fixture.launcher, &claim)
            .unwrap();
        let second_registration = fixture
            .registry
            .register(&fixture.launcher, &fixture.claim(second.id()))
            .unwrap();
        assert_eq!(fixture.registered(), 2);
        assert!(matches!(
            fixture.registry.register(&fixture.launcher, &claim),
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
