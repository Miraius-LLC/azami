//! Cancellable optional output. Never change stderr's flags or take its lock.
use std::io;

/// Implementations must never block a poll and must allow a pending write to be
/// cancelled without later emitting bytes. Accepted terminal bytes cannot be
/// retracted, so no suffix is retried after a partial write.
pub(crate) trait NoticeSink {
    async fn write_notice(&mut self, bytes: &[u8]) -> io::Result<()>;
}

#[derive(Default)]
pub(crate) struct TerminalSink {
    #[cfg(unix)]
    fd: Option<std::os::fd::OwnedFd>,
}
impl TerminalSink {
    pub(super) fn open() -> io::Result<Self> {
        #[cfg(unix)]
        {
            Self::open_terminal(&io::stderr())
        }
        #[cfg(not(unix))]
        {
            Err(io::ErrorKind::Unsupported.into())
        }
    }
    #[cfg(unix)]
    pub(super) fn open_terminal(terminal: &impl std::os::fd::AsFd) -> io::Result<Self> {
        use rustix::{
            fs::{Mode, OFlags, fstat, open},
            termios::ttyname,
        };
        let name = ttyname(terminal, Vec::new())?;
        // Reopen this terminal, not /dev/tty or dup: the latter shares flags.
        let fd = open(
            &name,
            OFlags::WRONLY | OFlags::NONBLOCK | OFlags::NOCTTY | OFlags::CLOEXEC,
            Mode::empty(),
        )?;
        let expected = fstat(terminal)?;
        let actual = fstat(&fd)?;
        if (expected.st_dev, expected.st_ino, expected.st_rdev)
            != (actual.st_dev, actual.st_ino, actual.st_rdev)
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        Ok(Self { fd: Some(fd) })
    }
}
impl NoticeSink for TerminalSink {
    async fn write_notice(&mut self, bytes: &[u8]) -> io::Result<()> {
        #[cfg(unix)]
        {
            let Some(fd) = &self.fd else {
                return Ok(());
            };
            write_terminal_notice(|| rustix::io::write(fd, bytes)).await
        }
        #[cfg(not(unix))]
        {
            let _ = bytes;
            Ok(())
        }
    }
}

#[cfg(unix)]
async fn write_terminal_notice(
    mut write: impl FnMut() -> rustix::io::Result<usize>,
) -> io::Result<()> {
    loop {
        match write() {
            Err(rustix::io::Errno::INTR) => tokio::task::yield_now().await,
            Err(rustix::io::Errno::AGAIN) => {
                // Bounded-rate retry of optional output only. Sleep is
                // cancellable, unlike a blocking terminal write.
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
            result => return result.map(|_| ()).map_err(io::Error::from),
        }
    }
}

#[cfg(test)]
impl NoticeSink for Vec<u8> {
    async fn write_notice(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.extend_from_slice(bytes);
        Ok(())
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    #[tokio::test]
    async fn interrupted_write_retries_but_partial_write_stops() {
        let mut writes = [Err(rustix::io::Errno::INTR), Ok(1)].into_iter();
        write_terminal_notice(|| writes.next().expect("unexpected extra write"))
            .await
            .unwrap();
        assert_eq!(writes.len(), 0);
    }

    #[tokio::test]
    async fn full_pty_is_cancellable_without_changing_original_flags() {
        use rustix::{
            fs::{Mode, OFlags, fcntl_getfl, open},
            pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt},
        };
        let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
        grantpt(&master).unwrap();
        unlockpt(&master).unwrap();
        let slave = open(
            ptsname(&master, Vec::new()).unwrap(),
            OFlags::WRONLY | OFlags::NOCTTY,
            Mode::empty(),
        )
        .unwrap();
        let original = fcntl_getfl(&slave).unwrap();
        let mut sink = TerminalSink::open_terminal(&slave).unwrap();
        assert_eq!(fcntl_getfl(&slave).unwrap(), original);
        let fd = sink.fd.as_ref().unwrap();
        let mut full = false;
        for _ in 0..16_384 {
            match rustix::io::write(fd, &[b'x'; 4096]) {
                Err(rustix::io::Errno::AGAIN) => {
                    full = true;
                    break;
                }
                Ok(_) => (),
                Err(e) => panic!("fill PTY: {e}"),
            }
        }
        assert!(full, "disposable PTY did not reach backpressure");
        // Linux moves queued bytes to the line discipline after reporting a full
        // PTY, so a later write can still fit. Each accepted write uses up that
        // room; stop at the first write that stays pending.
        let mut pending = false;
        for _ in 0..64 {
            let write = sink.write_notice(&[b'y'; 4096]);
            if tokio::time::timeout(std::time::Duration::from_millis(100), write)
                .await
                .is_err()
            {
                pending = true;
                break;
            }
        }
        assert!(pending, "full PTY never left a notice pending");
        assert_eq!(fcntl_getfl(&slave).unwrap(), original);
    }
}
