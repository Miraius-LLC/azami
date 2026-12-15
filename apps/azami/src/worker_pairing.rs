//! Worker enrollment and pairing with cancellable hidden terminal input.

use std::{
    fs::{self, File, OpenOptions},
    io::{self, IsTerminal as _, Write as _},
    path::Path,
};

#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt as _;

use azami_cli::{EnrollmentImpact, Failure, Language, WorkerRegistrationStatus};
use azami_client::{Client, ClientError, Credential, WorkerPairing};
use azami_config::{
    CredentialScope, CredentialStore, CredentialTarget, load_worker_origin, save_worker_origin,
};

const JOIN_HELP: &str = "azami worker join --help";
const PAIRING_HELP: &str = "azami worker pairing --help";

pub(crate) async fn grant_pairing(
    origin: &str,
    deadline_ms: u64,
    language: Language,
) -> Result<WorkerPairing, Failure> {
    if !io::stdin().is_terminal() {
        return request_pairing(origin, deadline_ms, super::input_credential(PAIRING_HELP)?).await;
    }

    #[cfg(unix)]
    {
        let mut cancellation =
            Cancellation::new().map_err(|_| Failure::PairingOperatorInputFailed)?;
        let prompt = azami_cli::worker_pairing_operator_prompt(language);
        let input = terminal_line(Some(&prompt), &mut cancellation)
            .await
            .map_err(|error| match error {
                Failure::WorkerInputCancelled => Failure::PairingOperatorInputCancelled,
                _ => Failure::PairingOperatorInputFailed,
            })?;
        let token = super::validate_credential(input.as_str(), PAIRING_HELP)?;
        tokio::select! {
            biased;
            () = cancellation.cancelled() => Err(Failure::WorkerPairingInterrupted),
            result = request_pairing(origin, deadline_ms, token) => result,
        }
    }
    #[cfg(not(unix))]
    {
        let _ = language;
        Err(Failure::PairingOperatorInputFailed)
    }
}

async fn request_pairing(
    origin: &str,
    deadline_ms: u64,
    token: secrecy::SecretString,
) -> Result<WorkerPairing, Failure> {
    use secrecy::ExposeSecret as _;

    let reference = token.expose_secret().starts_with("op://");
    let client = Client::new(origin, deadline_ms, Credential::Client(token))
        .map_err(super::worker_failure)?;
    client
        .grant_worker_pairing()
        .await
        .map_err(|error| match error {
            ClientError::RemoteAuthenticationRejected => Failure::PairingOperatorTokenRejected,
            ClientError::AuthenticationFailed => Failure::PairingOperatorTokenInvalid { reference },
            other => super::worker_failure(other),
        })
}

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

pub(crate) async fn join(
    origin_path: &Path,
    origin: String,
    configured_origin: Option<String>,
    deadline_ms: u64,
    (replace, json, language): (bool, bool, Language),
) -> Result<(), Failure> {
    let _lock = lock_enrollment(origin_path)?;
    let saved_origin = match load_worker_origin(origin_path) {
        Ok(origin) => Some(origin),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(super::worker_config_failure(error)),
    };
    let store = CredentialStore::from_environment();
    let mut origins = [
        saved_origin.clone(),
        configured_origin,
        Some(origin.clone()),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>();
    origins.sort();
    origins.dedup();
    let mut previous = Vec::new();
    for old_origin in origins {
        let target = CredentialTarget::new(&old_origin, CredentialScope::Worker)
            .map_err(super::worker_config_failure)?;
        let credential = store
            .resolve(&target, None, None, false)
            .map_err(|_| Failure::WorkerCredentialStore)?;
        if credential.is_none() && saved_origin.as_ref() != Some(&old_origin) {
            continue;
        }
        let inspection = match credential {
            Some(credential) => Client::new(
                &old_origin,
                deadline_ms,
                Credential::Worker(credential.secret),
            )
            .map_err(super::worker_failure)?
            .inspect_worker_enrollment()
            .await
            .ok(),
            None => None,
        };
        let mut impact = EnrollmentImpact {
            origin: old_origin,
            node_id: None,
            team_seat_counts: Default::default(),
        };
        if let Some(inspection) = inspection {
            impact.node_id = Some(inspection.node_id);
            impact.team_seat_counts = inspection
                .teams
                .into_iter()
                .map(|team| (team.run_id, team.seat_count))
                .collect();
        }
        previous.push(impact);
    }

    let confirmation = !previous.is_empty() && !replace;
    if confirmation && (json || !io::stdin().is_terminal() || !io::stderr().is_terminal()) {
        return Err(Failure::WorkerReplacementRequired { previous });
    }
    let target = CredentialTarget::new(&origin, CredentialScope::Worker)
        .map_err(super::worker_config_failure)?;
    let issued = enroll(
        &origin,
        deadline_ms,
        json,
        language,
        confirmation.then_some(previous.as_slice()),
    )
    .await?;
    store
        .save_enrollment(&target, Ok(issued.credential))
        .map_err(|_| Failure::WorkerEnrollmentCredentialSaveFailed {
            node_id: issued.node_id.clone(),
            revoke_command: format!(
                "azami worker revoke {} {}",
                azami_cli::quote_shell_word(&origin),
                azami_cli::quote_shell_word(&issued.node_id),
            ),
        })?;
    save_worker_origin(origin_path, &origin).map_err(|error| {
        Failure::WorkerEnrollmentOriginSaveFailed {
            node_id: issued.node_id.clone(),
            recover_command: format!(
                "azami worker recover {}",
                azami_cli::quote_shell_word(&origin)
            ),
            error,
        }
    })?;
    WorkerRegistrationStatus::Enrolled
        .write(
            io::stdout().lock(),
            json,
            language,
            &issued.node_id,
            &origin,
            &previous,
        )
        .map_err(Failure::OutputFailed)?;
    if !json && !previous.is_empty() {
        writeln!(
            io::stderr().lock(),
            "{}",
            azami_cli::replacement_completed(language, &previous)
        )
        .map_err(Failure::OutputFailed)?;
    }
    Ok(())
}

async fn enroll(
    origin: &str,
    deadline_ms: u64,
    json: bool,
    language: Language,
    confirmation: Option<&[EnrollmentImpact]>,
) -> Result<azami_client::WorkerEnrollment, Failure> {
    if !io::stdin().is_terminal() {
        return azami_client::Client::enroll_worker(
            origin,
            deadline_ms,
            super::input_credential(JOIN_HELP)?,
        )
        .await
        .map_err(super::worker_failure);
    }
    #[cfg(unix)]
    {
        // Tokio signal handlers remain installed for the process lifetime.
        // Keep their receivers alive through input and the enrollment request.
        let mut cancellation = Cancellation::new()?;
        if let Some(previous) = confirmation {
            let prompt = azami_cli::replacement_prompt(language, previous);
            let answer = terminal_line(Some(&prompt), &mut cancellation).await?;
            if answer.as_str() != "yes" {
                return Err(Failure::WorkerReplacementRequired {
                    previous: previous.to_vec(),
                });
            }
        }
        let prompt = (!json).then(|| azami_cli::worker_join_prompt(language));
        let input = terminal_line(prompt.as_deref(), &mut cancellation).await?;
        let pairing = super::validate_credential(input.as_str(), JOIN_HELP)?;
        tokio::select! {
            biased;
            () = cancellation.cancelled() => Err(Failure::WorkerEnrollmentInterrupted),
            result = azami_client::Client::enroll_worker(origin, deadline_ms, pairing) => {
                result.map_err(super::worker_failure)
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (json, language);
        // Never fall back to visible input on an unsupported terminal platform.
        Err(Failure::WorkerInputFailed)
    }
}

#[cfg(unix)]
struct Cancellation {
    interrupt: tokio::signal::unix::Signal,
    terminate: tokio::signal::unix::Signal,
    hangup: tokio::signal::unix::Signal,
    quit: tokio::signal::unix::Signal,
    suspend: tokio::signal::unix::Signal,
}

#[cfg(unix)]
impl Cancellation {
    fn new() -> Result<Self, Failure> {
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
async fn terminal_line(
    prompt: Option<&str>,
    cancellation: &mut Cancellation,
) -> Result<zeroize::Zeroizing<String>, Failure> {
    use rustix::{
        fs::{OFlags, fcntl_getfl, fcntl_setfl},
        termios::{
            LocalModes, OptionalActions, QueueSelector, Termios, tcflush, tcgetattr, tcsetattr,
        },
    };
    use zeroize::Zeroizing;

    struct Restore<'a> {
        stdin: &'a io::Stdin,
        termios: Termios,
        flags: OFlags,
        restored: bool,
    }
    impl Restore<'_> {
        fn restore(&mut self) -> Result<(), Failure> {
            // Attempt both restorations even if one fails. Drop retries failures.
            // Discard any unfinished secret before returning stdin to the shell.
            let discarded = tcflush(self.stdin, QueueSelector::IFlush);
            let terminal = tcsetattr(self.stdin, OptionalActions::Now, &self.termios);
            let flags = fcntl_setfl(self.stdin, self.flags);
            self.restored = discarded.is_ok() && terminal.is_ok() && flags.is_ok();
            if self.restored {
                Ok(())
            } else {
                Err(Failure::WorkerInputFailed)
            }
        }
    }
    impl Drop for Restore<'_> {
        fn drop(&mut self) {
            if !self.restored {
                let _ = self.restore();
            }
        }
    }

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
    let mut restore = Restore {
        stdin: &stdin,
        termios: original,
        flags,
        restored: false,
    };
    tcsetattr(&stdin, OptionalActions::Now, &hidden).map_err(|_| Failure::WorkerInputFailed)?;
    fcntl_setfl(&stdin, flags | OFlags::NONBLOCK).map_err(|_| Failure::WorkerInputFailed)?;
    if let Some(prompt) = prompt {
        let mut stderr = io::stderr().lock();
        writeln!(stderr, "{prompt}").map_err(|_| Failure::WorkerInputFailed)?;
        stderr.flush().map_err(|_| Failure::WorkerInputFailed)?;
    }
    let mut bytes = Zeroizing::new([0u8; super::MAX_WORKER_INPUT_BYTES + 1]);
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
    restore.restore()?;
    let size = result?;
    let text = std::str::from_utf8(&bytes[..size]).map_err(|_| Failure::WorkerInputFailed)?;
    Ok(Zeroizing::new(
        text.trim_end_matches(['\r', '\n']).to_owned(),
    ))
}

#[cfg(test)]
mod tests {
    use secrecy::ExposeSecret as _;

    #[test]
    fn redirected_input_keeps_legacy_failure_precedence_at_the_read_limit() {
        for (input, code, exit, retry_safe) in [
            (" ".repeat(4097), "worker_input_empty", 2, true),
            (
                format!("{}é", "x".repeat(4096)),
                "invalid_configuration",
                78,
                false,
            ),
            ("x".repeat(4097), "client_authentication_failed", 12, false),
        ] {
            let failure =
                crate::read_credential(std::io::Cursor::new(input), super::JOIN_HELP).unwrap_err();
            let report = failure.report();
            assert_eq!(report.code, code);
            assert_eq!(report.exit_code, exit);
            assert_eq!(report.retry_safe, retry_safe);
            assert_eq!(report.next_commands, [super::JOIN_HELP]);
        }
    }

    #[test]
    fn unreadable_redirected_input_keeps_legacy_classification() {
        struct Unreadable;

        impl std::io::Read for Unreadable {
            fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("private reader detail"))
            }
        }

        let failure = crate::read_credential(std::io::BufReader::new(Unreadable), super::JOIN_HELP)
            .unwrap_err();
        assert!(matches!(
            failure,
            azami_cli::Failure::WorkerStdinUnreadable { .. }
        ));
        let report = failure.report();
        assert_eq!(report.code, "invalid_configuration");
        assert_eq!(report.exit_code, 78);
        assert!(!report.retry_safe);
        assert_eq!(report.next_commands, [super::JOIN_HELP]);
        assert!(!report.message.contains("private reader detail"));
    }

    #[test]
    fn redirected_input_preserves_first_line_and_size_contract() {
        for (input, expected) in [
            ("fixture\n".to_owned(), Some("fixture".to_owned())),
            ("fixture\r\n".to_owned(), Some("fixture".to_owned())),
            ("fixture".to_owned(), Some("fixture".to_owned())),
            ("".to_owned(), None),
            ("\n".to_owned(), None),
            ("\r\n".to_owned(), None),
            ("  \n".to_owned(), None),
            (" first \nsecond\n".to_owned(), Some(" first ".to_owned())),
            ("x".repeat(4096), Some("x".repeat(4096))),
            (format!("{}\n", "x".repeat(4096)), Some("x".repeat(4096))),
            (format!("{}\r\n", "x".repeat(4095)), Some("x".repeat(4095))),
            (format!("{}\r\n", "x".repeat(4096)), Some("x".repeat(4096))),
            ("x".repeat(4097), None),
            (format!("{}\n", "x".repeat(4097)), None),
        ] {
            let actual = crate::read_credential(std::io::Cursor::new(input), super::JOIN_HELP);
            assert_eq!(
                actual.as_ref().ok().map(|v| v.expose_secret()),
                expected.as_deref()
            );
        }
    }
}
