//! Launches the Worker verified on this Windows logon.
//!
//! A launcher names the processes it started. The Worker opens each one itself and
//! requires it to descend from the launcher at the other end of the pipe.

use std::{collections::BTreeMap, io};

use azami_plugin::windows_process::{LocalPipe, Process};
use tokio::sync::watch;
use uuid::Uuid;

/// A launch ID chosen once by its launcher.
pub(crate) type LaunchId = [u8; 16];

/// A process named by its launcher, with the image the launcher started.
///
/// The launcher holds the process open until the Worker answers, so Windows cannot
/// give its ID to another process in between.
pub(crate) struct NamedProcess {
    pub(crate) pid: u32,
    pub(crate) image: (u64, u64),
}

/// What a launcher asks the Worker to register.
pub(crate) struct LaunchClaim {
    pub(crate) id: LaunchId,
    /// The agent process that later callers must descend from.
    pub(crate) agent: NamedProcess,
    pub(crate) provider: ProviderClaim,
}

/// Evidence that only one provider has. A variant cannot omit what it requires.
pub(crate) enum ProviderClaim {
    /// The conversation reported at startup. `/clear` and `/resume` can replace it
    /// without another report, so it does not identify the current conversation.
    Claude { startup_conversation: Uuid },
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
    Claude { startup_conversation: Uuid },
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum RegistrationError {
    #[error("a launch process could not be verified")]
    Process(#[from] io::Error),
    #[error("a launch process runs a different executable")]
    Image,
    #[error("a launch process was not started by this launcher")]
    Ancestry,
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
        let _ = (launcher, claim);
        Err(io::Error::from(io::ErrorKind::Unsupported).into())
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
        std::future::pending().await
    }
}
