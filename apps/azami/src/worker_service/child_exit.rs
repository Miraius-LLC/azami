//! Bounded process-exit notifications for launchd commands and owned Workers.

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

pub(super) struct ExitWatch {
    queue: Kqueue,
    event: KEvent,
}

impl ExitWatch {
    fn new(pid: u32) -> io::Result<Self> {
        let queue = Kqueue::new()?;
        let event = KEvent::new(
            pid as usize,
            EventFilter::EVFILT_PROC,
            EvFlags::EV_ADD | EvFlags::EV_ONESHOT,
            FilterFlag::NOTE_EXIT,
            0,
            0,
        );
        queue.kevent(
            &[event],
            &mut [],
            Some(*TimeSpec::from_duration(std::time::Duration::ZERO).as_ref()),
        )?;
        Ok(Self { queue, event })
    }

    pub(super) fn for_worker(pid: u32, uid: u32, birth: std::num::NonZeroU64) -> Option<Self> {
        let watch = Self::new(pid).ok()?;
        // Registration and process inspection are separate kernel calls.
        (azami_plugin::unix_process::process_stamp(pid, uid)?.0 == birth).then_some(watch)
    }

    pub(super) fn wait(&mut self, deadline: Instant) -> io::Result<bool> {
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Ok(false);
            }
            match self.queue.kevent(
                &[],
                std::slice::from_mut(&mut self.event),
                Some(*TimeSpec::from_duration(remaining).as_ref()),
            ) {
                Ok(0) => return Ok(false),
                Ok(_) if self.event.fflags().contains(FilterFlag::NOTE_EXIT) => return Ok(true),
                Ok(_) => return Err(io::ErrorKind::Other.into()),
                Err(Errno::EINTR) => continue,
                Err(error) => return Err(error.into()),
            }
        }
    }
}

pub(super) fn wait(child: &mut Child, deadline: Instant) -> io::Result<ExitStatus> {
    match ExitWatch::new(child.id()).and_then(|mut watch| watch.wait(deadline)) {
        Ok(true) => child.wait(),
        Ok(false) => child
            .try_wait()?
            .ok_or_else(|| io::ErrorKind::TimedOut.into()),
        // A short-lived command may have exited before registration.
        Err(error) => child.try_wait()?.ok_or(error),
    }
}

#[cfg(test)]
mod tests {
    use super::super::wait_for_child;
    use super::ExitWatch;
    use std::{
        io::ErrorKind,
        process::Command,
        time::{Duration, Instant},
    };

    #[test]
    fn worker_watch_checks_birth_and_observes_exit() {
        let mut child = Command::new("/bin/sleep").arg("30").spawn().unwrap();
        let pid = child.id();
        let uid = nix::unistd::Uid::effective().as_raw();
        let birth = azami_plugin::unix_process::process_stamp(pid, uid)
            .unwrap()
            .0;
        let mut watch = ExitWatch::for_worker(pid, uid, birth).unwrap();
        let wrong_birth = birth.checked_add(1).unwrap();
        assert!(ExitWatch::for_worker(pid, uid, wrong_birth).is_none());
        assert!(
            !watch
                .wait(Instant::now() + Duration::from_millis(1))
                .unwrap()
        );
        child.kill().unwrap();
        assert!(watch.wait(Instant::now() + Duration::from_secs(5)).unwrap());
        child.wait().unwrap();
    }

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
