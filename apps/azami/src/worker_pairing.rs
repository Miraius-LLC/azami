//! Terminal input policy for Worker join. Operator input stays in main.

use std::io::{self, IsTerminal as _, Write as _};

use azami_cli::{Failure, Language};
use secrecy::SecretString;

pub(crate) async fn enroll(
    origin: &str,
    deadline_ms: u64,
    json: bool,
    language: Language,
) -> Result<azami_client::WorkerEnrollment, Failure> {
    if !io::stdin().is_terminal() {
        return azami_client::Client::enroll_worker(
            origin,
            deadline_ms,
            super::input_credential()?,
        )
        .await
        .map_err(super::worker_failure);
    }
    #[cfg(unix)]
    {
        // Tokio signal handlers remain installed for the process lifetime.
        // Keep their receivers alive through input and the enrollment request.
        let mut cancellation = Cancellation::new()?;
        let pairing = terminal_input(json, language, &mut cancellation).await?;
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
        })
    }

    async fn cancelled(&mut self) {
        tokio::select! {
            biased;
            _ = self.interrupt.recv() => {},
            _ = self.terminate.recv() => {},
            _ = self.hangup.recv() => {},
            _ = self.quit.recv() => {},
        }
    }
}

#[cfg(unix)]
async fn terminal_input(
    json: bool,
    language: Language,
    cancellation: &mut Cancellation,
) -> Result<SecretString, Failure> {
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
    if !json {
        let mut stderr = io::stderr().lock();
        writeln!(stderr, "{}", azami_cli::worker_join_prompt(language))
            .map_err(|_| Failure::WorkerInputFailed)?;
        stderr.flush().map_err(|_| Failure::WorkerInputFailed)?;
    }
    let mut bytes = Zeroizing::new([0u8; 4_097]);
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
    let text = text.trim_end_matches(['\r', '\n']);
    if text.is_empty() || text.len() > 4_096 {
        return Err(super::worker_failure(
            azami_client::ClientError::AuthenticationFailed,
        ));
    }
    Ok(SecretString::from(text))
}

#[cfg(test)]
mod tests {
    use secrecy::ExposeSecret as _;

    #[test]
    fn redirected_input_preserves_first_line_and_size_contract() {
        for (input, expected) in [
            ("fixture\n".to_owned(), Some("fixture".to_owned())),
            ("fixture\r\n".to_owned(), Some("fixture".to_owned())),
            ("fixture".to_owned(), Some("fixture".to_owned())),
            ("".to_owned(), None),
            ("\n".to_owned(), None),
            ("\r\n".to_owned(), None),
            ("  \n".to_owned(), Some("  ".to_owned())),
            (" first \nsecond\n".to_owned(), Some(" first ".to_owned())),
            ("x".repeat(4096), Some("x".repeat(4096))),
            (format!("{}\n", "x".repeat(4096)), Some("x".repeat(4096))),
            (format!("{}\r\n", "x".repeat(4095)), Some("x".repeat(4095))),
            (format!("{}\r\n", "x".repeat(4096)), Some("x".repeat(4096))),
            ("x".repeat(4097), None),
            (format!("{}\n", "x".repeat(4097)), None),
        ] {
            let actual = crate::read_credential(std::io::Cursor::new(input));
            assert_eq!(
                actual.as_ref().ok().map(|v| v.expose_secret()),
                expected.as_deref()
            );
        }
    }
}
