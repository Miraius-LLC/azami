//! Disposable PTYs for Worker enrollment checks; no controlling terminal access.

#[cfg(unix)]
use std::{
    fs::File,
    io::{Read as _, Write as _},
};
use std::{
    process::{Child, Output},
    thread,
    time::{Duration, Instant},
};

#[cfg(unix)]
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    fs::{Mode, OFlags, fcntl_getfl, fcntl_setfl, open},
    io::{FdFlags, fcntl_setfd},
    pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt},
    termios::{LocalModes, Termios, tcgetattr},
};

#[cfg(unix)]
pub struct Terminal {
    pub master: File,
    pub slave: File,
    original: Termios,
    flags: OFlags,
}

#[cfg(unix)]
impl Terminal {
    pub fn new() -> Self {
        let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
        // The child must not inherit the master: otherwise closing it in the
        // harness cannot simulate a terminal disappearing.
        fcntl_setfd(&master, FdFlags::CLOEXEC).unwrap();
        grantpt(&master).unwrap();
        unlockpt(&master).unwrap();
        let path = ptsname(&master, Vec::new()).unwrap();
        let slave = open(
            &path,
            OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .unwrap();
        let original = tcgetattr(&slave).unwrap();
        let flags = fcntl_getfl(&slave).unwrap();
        fcntl_setfl(&master, OFlags::RDWR | OFlags::NONBLOCK).unwrap();
        Self {
            master: master.into(),
            slave: slave.into(),
            original,
            flags,
        }
    }

    pub fn wait_hidden(&self, child: &mut Child) {
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            let mode = tcgetattr(&self.slave).unwrap();
            if !mode
                .local_modes
                .intersects(LocalModes::ECHO | LocalModes::ECHONL)
                && fcntl_getfl(&self.slave).unwrap().contains(OFlags::NONBLOCK)
            {
                return;
            }
            if child.try_wait().unwrap().is_some() || Instant::now() >= until {
                let _ = child.kill();
                panic!("join did not establish hidden input");
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    pub fn send(&mut self, bytes: &[u8]) {
        self.master.write_all(bytes).unwrap();
    }

    pub fn output(&mut self) -> String {
        let mut bytes = Vec::new();
        let until = Instant::now() + Duration::from_secs(10);
        assert!(
            self.read_output(&mut bytes, until),
            "PTY output did not drain before the deadline"
        );
        String::from_utf8(bytes).unwrap().replace("\r\n", "\n")
    }

    pub(super) fn read_output(&mut self, bytes: &mut Vec<u8>, until: Instant) -> bool {
        let mut chunk = [0u8; 4096];
        loop {
            match self.master.read(&mut chunk) {
                Ok(0) => return true,
                Ok(size) => bytes.extend_from_slice(&chunk[..size]),
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => return true,
                Err(error) => panic!("PTY read failed: {error}"),
            }
            if Instant::now() >= until {
                return false;
            }
        }
    }

    pub fn wait_output(&mut self, child: &mut Child, expected: &str) -> String {
        self.wait_output_for(child, expected, Duration::from_secs(10))
    }

    pub fn wait_output_for(
        &mut self,
        child: &mut Child,
        expected: &str,
        timeout: Duration,
    ) -> String {
        self.wait_output_for_with_status(child, expected, timeout, Child::try_wait)
    }

    pub(super) fn wait_output_for_with_status(
        &mut self,
        child: &mut Child,
        expected: &str,
        timeout: Duration,
        mut check_status: impl FnMut(&mut Child) -> std::io::Result<Option<std::process::ExitStatus>>,
    ) -> String {
        let until = Instant::now() + timeout;
        let mut bytes = Vec::new();
        loop {
            self.read_output(&mut bytes, until);
            let output = String::from_utf8_lossy(&bytes);
            if output.contains(expected) {
                return output.replace("\r\n", "\n");
            }
            if let Some(status) = check_status(child).unwrap() {
                // The child can print its diagnostic after the read and before exiting.
                self.read_output(&mut bytes, until);
                let output = String::from_utf8_lossy(&bytes);
                if output.contains(expected) {
                    return output.replace("\r\n", "\n");
                }
                panic!("join did not print {expected:?} before exiting ({status}): {output}");
            }
            if Instant::now() >= until {
                let _ = child.kill();
                let _ = child.wait();
                panic!("join did not print {expected:?}: {output}");
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    pub fn assert_restored(&self) {
        self.assert_modes_restored();
        assert_eq!(fcntl_getfl(&self.slave).unwrap(), self.flags);
    }

    pub fn assert_modes_restored(&self) {
        // Darwin sets PENDIN when canonical mode is restored. Observing
        // readability lets the kernel process that transient flag.
        let mut fds = [PollFd::new(&self.slave, PollFlags::IN)];
        rustix::io::retry_on_intr(|| poll(&mut fds, Some(&Timespec::default()))).unwrap();
        let restored = tcgetattr(&self.slave).unwrap();
        assert_eq!(restored.local_modes, self.original.local_modes);
        assert_eq!(restored.input_modes, self.original.input_modes);
        assert_eq!(restored.output_modes, self.original.output_modes);
        assert_eq!(restored.control_modes, self.original.control_modes);
    }
}

pub fn finish(child: Child) -> Output {
    finish_with(child, |_| {})
}

pub(super) fn finish_with(mut child: Child, mut drain: impl FnMut(Instant)) -> Output {
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        drain(until);
        if child.try_wait().unwrap().is_some() {
            break;
        }
        if Instant::now() >= until {
            let _ = child.kill();
            let _ = child.wait();
            panic!("CLI did not finish after first-line input or cancellation");
        }
        thread::sleep(Duration::from_millis(10));
    }
    drain(until);
    child.wait_with_output().unwrap()
}
