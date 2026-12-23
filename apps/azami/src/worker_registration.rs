//! Saved Worker registration and cancellable enrollment prompts.

use std::{fs::File, path::Path};

#[cfg(not(windows))]
use std::fs::{self, OpenOptions};
#[cfg(unix)]
use std::{
    io::{self, IsTerminal as _, Write as _},
    os::unix::fs::OpenOptionsExt as _,
};

use azami_cli::Failure;
use azami_client::{Client, ClientError, Credential};
use azami_config::{CredentialScope, CredentialStore, CredentialTarget};

pub(crate) fn forget(server: &str) -> Result<String, Failure> {
    #[cfg(not(windows))]
    Failure::require_local_protected_state("azami worker forget --help")?;
    Client::validate_endpoint(server).map_err(super::worker_failure)?;
    let target = CredentialTarget::new(server, CredentialScope::Worker)
        .map_err(super::worker_config_failure)?;
    let xdg = std::env::var_os("XDG_CONFIG_HOME").map(std::path::PathBuf::from);
    let home = azami_config::user_home_from(|key| std::env::var_os(key));
    let origin_path = super::worker_origin_path(xdg.as_deref(), home.as_deref())
        .ok_or(Failure::WorkerCredentialStore)?;
    let _lock = lock_enrollment(&origin_path)?;
    let origin = target.origin().origin().ascii_serialization();
    CredentialStore::from_environment()
        .forget_worker(&origin)
        .map_err(|_| Failure::WorkerCredentialStore)?;
    Ok(origin)
}

pub(crate) async fn revoke(origin: &str, node: &str, deadline_ms: u64) -> Result<(), Failure> {
    let target = CredentialTarget::new(origin, CredentialScope::Client)
        .map_err(super::worker_config_failure)?;
    let token = CredentialStore::from_environment()
        .resolve(&target)
        .map_err(super::worker_config_failure)?
        .ok_or(Failure::MissingOperatorCredential)?
        .secret;
    let client = super::worker_trust::client(origin, deadline_ms, Credential::Client(token))?;
    if !Client::is_worker_node_id(node) {
        return Err(Failure::InvalidWorkerNodeId);
    }
    let revoke = async {
        client
            .revoke_worker(node)
            .await
            .map_err(|error| match error {
                ClientError::OutcomeUnknown => Failure::WorkerRevocationOutcomeUnknown,
                other => super::worker_failure(other),
            })
    };
    #[cfg(unix)]
    if io::stdin().is_terminal() {
        let mut cancellation = Cancellation::new()?;
        return tokio::select! {
            biased;
            () = cancellation.cancelled() => Err(Failure::WorkerRevocationInterrupted),
            result = revoke => result,
        };
    }
    revoke.await
}

#[cfg(windows)]
pub(crate) fn lock_enrollment(origin_path: &Path) -> Result<File, Failure> {
    azami_config::lock_worker_origin(origin_path).map_err(|error| match error {
        azami_config::CredentialError::EnrollmentBusy => Failure::WorkerEnrollmentBusy,
        _ => Failure::WorkerCredentialStore,
    })
}

#[cfg(not(windows))]
pub(crate) fn lock_enrollment(origin_path: &Path) -> Result<File, Failure> {
    let directory = origin_path.parent().ok_or(Failure::WorkerCredentialStore)?;
    fs::create_dir_all(directory).map_err(|_| Failure::WorkerCredentialStore)?;
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    options
        .mode(0o600)
        .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32);
    let file = options
        .open(directory.join("worker-enrollment.lock"))
        .map_err(|_| Failure::WorkerCredentialStore)?;
    if !file.metadata().is_ok_and(|metadata| metadata.is_file()) {
        return Err(Failure::WorkerCredentialStore);
    }
    file.try_lock().map_err(|error| match error {
        std::fs::TryLockError::WouldBlock => Failure::WorkerEnrollmentBusy,
        std::fs::TryLockError::Error(_) => Failure::WorkerCredentialStore,
    })?;
    Ok(file)
}

#[cfg(unix)]
pub(crate) struct Cancellation {
    interrupt: tokio::signal::unix::Signal,
    terminate: tokio::signal::unix::Signal,
    hangup: tokio::signal::unix::Signal,
    quit: tokio::signal::unix::Signal,
    suspend: tokio::signal::unix::Signal,
}

#[cfg(unix)]
impl Cancellation {
    pub(crate) fn new() -> Result<Self, Failure> {
        use tokio::signal::unix::{SignalKind, signal};
        Ok(Self {
            interrupt: signal(SignalKind::interrupt()).map_err(|_| Failure::WorkerInputFailed)?,
            terminate: signal(SignalKind::terminate()).map_err(|_| Failure::WorkerInputFailed)?,
            hangup: signal(SignalKind::hangup()).map_err(|_| Failure::WorkerInputFailed)?,
            quit: signal(SignalKind::quit()).map_err(|_| Failure::WorkerInputFailed)?,
            // Suspending with echo disabled would leave the shell terminal hidden.
            suspend: signal(SignalKind::from_raw(rustix::process::Signal::TSTP.as_raw()))
                .map_err(|_| Failure::WorkerInputFailed)?,
        })
    }

    async fn cancelled(&mut self) {
        tokio::select! {
            biased;
            _ = self.interrupt.recv() => {},
            _ = self.terminate.recv() => {},
            _ = self.hangup.recv() => {},
            _ = self.quit.recv() => {},
            _ = self.suspend.recv() => {},
        }
    }
}

#[cfg(unix)]
pub(crate) async fn terminal_line(
    prompt: Option<&str>,
    cancellation: &mut Cancellation,
) -> Result<zeroize::Zeroizing<String>, Failure> {
    use rustix::{
        fs::{OFlags, fcntl_getfl, fcntl_setfl},
        termios::{LocalModes, OptionalActions, QueueSelector, tcflush, tcgetattr, tcsetattr},
    };
    use zeroize::Zeroizing;

    // Cancellation receivers were installed before changing echo, so handled
    // signals unwind through the restoration guard. No controlling TTY is opened.
    let stdin = io::stdin();
    let original = tcgetattr(&stdin).map_err(|_| Failure::WorkerInputFailed)?;
    let flags = fcntl_getfl(&stdin).map_err(|_| Failure::WorkerInputFailed)?;
    let mut hidden = original.clone();
    hidden
        .local_modes
        .remove(LocalModes::ECHO | LocalModes::ECHONL);
    hidden
        .local_modes
        .insert(LocalModes::ICANON | LocalModes::ISIG);
    let restore = || {
        // Attempt both restorations even if one fails. The guard retries failures.
        // Discard any unfinished secret before returning stdin to the shell.
        let discarded = tcflush(&stdin, QueueSelector::IFlush);
        let terminal = tcsetattr(&stdin, OptionalActions::Now, &original);
        let flags = fcntl_setfl(&stdin, flags);
        if discarded.is_ok() && terminal.is_ok() && flags.is_ok() {
            Ok(())
        } else {
            Err(Failure::WorkerInputFailed)
        }
    };
    let restore = core::mem::DropGuard::new(restore, |restore| {
        let _ = restore();
    });
    tcsetattr(&stdin, OptionalActions::Now, &hidden).map_err(|_| Failure::WorkerInputFailed)?;
    fcntl_setfl(&stdin, flags | OFlags::NONBLOCK).map_err(|_| Failure::WorkerInputFailed)?;
    if let Some(prompt) = prompt {
        let mut stderr = io::stderr().lock();
        writeln!(stderr, "{prompt}").map_err(|_| Failure::WorkerInputFailed)?;
        stderr.flush().map_err(|_| Failure::WorkerInputFailed)?;
    }
    const MAX_APPROVAL_INPUT_BYTES: usize = 4096;
    let mut bytes = Zeroizing::new([0u8; MAX_APPROVAL_INPUT_BYTES + 1]);
    let read = async {
        loop {
            match rustix::io::read(&stdin, &mut bytes[..]) {
                Ok(size) => return Ok(size),
                Err(rustix::io::Errno::AGAIN | rustix::io::Errno::INTR) => {
                    // Keep cancellation responsive without blocking a runtime
                    // thread or registering a borrowed descriptor with unsafe I/O.
                    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                }
                Err(_) => return Err(Failure::WorkerInputFailed),
            }
        }
    };
    let result = tokio::select! {
        biased;
        () = cancellation.cancelled() => Err(Failure::WorkerInputCancelled),
        result = read => result,
    };
    restore()?;
    let _ = core::mem::DropGuard::dismiss(restore);
    let size = result?;
    let text = std::str::from_utf8(&bytes[..size]).map_err(|_| Failure::WorkerInputFailed)?;
    Ok(Zeroizing::new(
        text.trim_end_matches(['\r', '\n']).to_owned(),
    ))
}
