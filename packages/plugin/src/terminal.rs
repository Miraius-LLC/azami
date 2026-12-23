use std::{io, os::fd::AsFd};

use rustix::event::{PollFd, PollFlags, Timespec, poll};

/// Check whether the input descriptor has closed without waiting for data.
///
/// # Errors
///
/// Returns a polling error other than an interruption.
pub fn input_closed(input: impl AsFd) -> io::Result<bool> {
    // Darwin only reports a PTY hangup when polled for input.
    let mut fds = [PollFd::new(&input, PollFlags::IN)];
    input_hung_up(|| {
        poll(&mut fds, Some(&Timespec::default()))?;
        Ok(fds[0].revents())
    })
}

fn input_hung_up(readiness: impl FnMut() -> rustix::io::Result<PollFlags>) -> io::Result<bool> {
    let flags = rustix::io::retry_on_intr(readiness)?;
    Ok(flags.intersects(PollFlags::HUP | PollFlags::ERR | PollFlags::NVAL))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interrupted_input_probe_uses_the_next_terminal_state() {
        for (flags, closed) in [(PollFlags::IN, false), (PollFlags::HUP, true)] {
            let mut readiness = [Err(rustix::io::Errno::INTR), Ok(flags)].into_iter();
            assert_eq!(input_hung_up(|| readiness.next().unwrap()).unwrap(), closed);
        }
    }
}
