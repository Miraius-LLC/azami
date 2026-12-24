//! Bounded process-exit notification for launchd command children.

use std::{
    io,
    process::{Child, ExitStatus},
    time::Instant,
};

use nix::{
    errno::Errno,
    sys::{
        event::{EvFlags, EventFilter, FilterFlag, KEvent, Kqueue},
        time::TimeSpec,
    },
};

pub(super) fn wait(child: &mut Child, deadline: Instant) -> io::Result<ExitStatus> {
    let queue = Kqueue::new()?;
    let watch = KEvent::new(
        child.id() as usize,
        EventFilter::EVFILT_PROC,
        EvFlags::EV_ADD | EvFlags::EV_ONESHOT,
        FilterFlag::NOTE_EXIT,
        0,
        0,
    );
    // A short-lived command may have exited before registration.
    if let Err(error) = queue.kevent(
        &[watch],
        &mut [],
        Some(*TimeSpec::from_duration(std::time::Duration::ZERO).as_ref()),
    ) {
        return child.try_wait()?.ok_or_else(|| error.into());
    }
    let mut events = [watch];
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return child
                .try_wait()?
                .ok_or_else(|| io::ErrorKind::TimedOut.into());
        }
        match queue.kevent(
            &[],
            &mut events,
            Some(*TimeSpec::from_duration(remaining).as_ref()),
        ) {
            Ok(0) => {
                return child
                    .try_wait()?
                    .ok_or_else(|| io::ErrorKind::TimedOut.into());
            }
            Ok(_) if events[0].fflags().contains(FilterFlag::NOTE_EXIT) => return child.wait(),
            Ok(_) => return child.try_wait()?.ok_or_else(|| io::ErrorKind::Other.into()),
            Err(Errno::EINTR) => continue,
            Err(error) => return Err(error.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::wait_for_child;
    use std::{io::ErrorKind, process::Command, time::Duration};

    #[test]
    fn observes_a_short_lived_child_and_returns_its_status() {
        let mut child = Command::new("/usr/bin/false").spawn().unwrap();
        let status = wait_for_child(&mut child, Duration::from_secs(5)).unwrap();
        assert_eq!(status.code(), Some(1));
    }

    #[test]
    fn timeout_kills_and_reaps_the_child() {
        let mut child = Command::new("/bin/sleep").arg("30").spawn().unwrap();
        let error = wait_for_child(&mut child, Duration::from_millis(25)).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::TimedOut);
        assert!(child.try_wait().unwrap().is_some());
    }
}
