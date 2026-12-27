//! Saved Worker registration and cancellable enrollment prompts.

use std::{fs::File, path::Path};

#[cfg(not(windows))]
use std::fs::OpenOptions;
#[cfg(unix)]
use std::{
    io::{self, Write as _},
    os::unix::fs::OpenOptionsExt as _,
};

use azami_cli::{Failure, Language};
use azami_config::{CredentialStore, load_worker_origin, remove_worker_origin};

pub(crate) async fn delete(
    json: bool,
    language: Language,
    output: impl std::io::Write,
) -> Result<(), Failure> {
    #[cfg(not(windows))]
    Failure::require_local_protected_state("azami node delete --help")?;
    let xdg = std::env::var_os("XDG_CONFIG_HOME").map(std::path::PathBuf::from);
    let home = azami_config::user_home_from(|key| std::env::var_os(key));
    let path = super::worker_origin_path(xdg.as_deref(), home.as_deref())
        .ok_or(Failure::WorkerCredentialStore)?;
    let _lock = lock_enrollment(&path)?;
    let origin = match load_worker_origin(&path) {
        Ok(origin) => Some(origin),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(_) => return Err(Failure::WorkerCredentialStore),
    };

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    let retained = super::worker_service::remove_for_node().await?;
    #[cfg(windows)]
    let retained = {
        super::windows_worker_service::remove_for_node()
            .await
            .map_err(Failure::Service)?;
        Vec::new()
    };
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    return Err(Failure::InvalidArguments);

    if let Some(origin) = &origin {
        forget_registration(&CredentialStore::from_environment(), &path, origin)?;
    }
    azami_cli::write_node_deleted(output, json, language, origin.as_deref(), &retained)
        .map_err(Failure::OutputFailed)
}

fn forget_registration(
    store: &CredentialStore<impl azami_config::CredentialKeyring>,
    path: &Path,
    origin: &str,
) -> Result<(), Failure> {
    store
        .forget_worker(origin)
        .map_err(|_| Failure::WorkerCredentialStore)?;
    if store
        .pending_enrollment(origin)
        .map_err(|_| Failure::WorkerCredentialStore)?
        .is_some()
    {
        store
            .lock_pending_enrollment(origin)
            .and_then(|slot| slot.clear())
            .map_err(|_| Failure::WorkerCredentialStore)?;
    }
    remove_worker_origin(path).map_err(|_| Failure::WorkerCredentialStore)?;
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use azami_config::{CredentialScope, CredentialTarget, OsKeyring, save_worker_origin};

    #[test]
    fn removes_only_the_selected_credential_and_origin() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("worker-origin");
        let store = CredentialStore::new(Some(directory.path().join("credentials")), OsKeyring);
        let origin = "https://selected.example";
        let selected = CredentialTarget::new(origin, CredentialScope::Worker).unwrap();
        let other =
            CredentialTarget::new("https://other.example", CredentialScope::Worker).unwrap();
        save_worker_origin(&path, origin).unwrap();
        store
            .save_enrollment(&selected, Ok("selected-fixture".into()))
            .unwrap();
        store
            .save_enrollment(&other, Ok("other-fixture".into()))
            .unwrap();

        forget_registration(&store, &path, origin).unwrap();

        assert!(!path.exists());
        assert!(store.resolve(&selected).unwrap().is_none());
        assert!(store.resolve(&other).unwrap().is_some());
    }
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
    azami_config::create_private_directories(directory)
        .map_err(|_| Failure::WorkerCredentialStore)?;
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
