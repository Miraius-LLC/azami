//! Disposable PTYs for Worker enrollment checks; no controlling terminal access.

use std::{
    fs::File,
    io::Write as _,
    os::fd::AsFd,
    process::{Child, Output},
    thread,
    time::{Duration, Instant},
};

use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    fs::{OFlags, fcntl_getfl, fcntl_setfl},
    termios::{LocalModes, Termios, tcgetattr},
};

#[path = "../../../../tests/support/pty.rs"]
mod pty;

pub struct Terminal {
    pub master: File,
    pub slave: File,
    original: Termios,
    flags: OFlags,
}

impl Terminal {
    pub fn new() -> Self {
        let (master, slave) = pty::open_pty().unwrap();
        let original = tcgetattr(&slave).unwrap();
        let flags = fcntl_getfl(&slave).unwrap();
        fcntl_setfl(&master, OFlags::RDWR | OFlags::NONBLOCK).unwrap();
        Self {
            master,
            slave,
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

    pub(super) fn read_output(&mut self, bytes: &mut Vec<u8>, until: Instant) -> bool {
        read_available(&mut self.master, bytes, until) != Drain::Deadline
    }

    pub fn finish(&mut self, child: Child) -> Output {
        let mut bytes = Vec::new();
        finish_with(child, |until| self.read_output(&mut bytes, until))
    }

    pub fn finish_capturing(&mut self, child: Child) -> (Output, String) {
        let mut bytes = Vec::new();
        let output = finish_with(child, |until| self.read_output(&mut bytes, until));
        (
            output,
            String::from_utf8_lossy(&bytes).replace("\r\n", "\n"),
        )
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
                let _ = child.try_wait();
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

#[allow(dead_code)] // Only the setup suite waits for a pipe-only child here.
pub fn finish_pipe(child: Child) -> Output {
    finish_with(child, |_| true)
}

fn finish_with(mut child: Child, mut drain: impl FnMut(Instant) -> bool) -> Output {
    let until = Instant::now() + Duration::from_secs(10);
    drop(child.stdin.take());
    let mut stdout = child.stdout.take().map(nonblocking);
    let mut stderr = child.stderr.take().map(nonblocking);
    let mut output = Vec::new();
    let mut errors = Vec::new();
    loop {
        if !drain(until)
            || !read_pipe(&mut stdout, &mut output, until)
            || !read_pipe(&mut stderr, &mut errors, until)
            || Instant::now() >= until
        {
            finish_timeout(&mut child);
        }
        if let Some(status) = child.try_wait().unwrap()
            && stdout.is_none()
            && stderr.is_none()
        {
            if !drain(until) {
                finish_timeout(&mut child);
            }
            return Output {
                status,
                stdout: output,
                stderr: errors,
            };
        }
        thread::sleep(Duration::from_millis(10));
    }
}

fn finish_timeout(child: &mut Child) -> ! {
    let _ = child.kill();
    // A killed process may still be closing its terminal. Do not wait here.
    let _ = child.try_wait();
    panic!("CLI did not finish after first-line input or cancellation");
}

fn nonblocking<T: AsFd>(pipe: T) -> T {
    let flags = fcntl_getfl(&pipe).unwrap();
    fcntl_setfl(&pipe, flags | OFlags::NONBLOCK).unwrap();
    pipe
}

fn read_pipe<T: std::io::Read>(pipe: &mut Option<T>, bytes: &mut Vec<u8>, until: Instant) -> bool {
    match pipe.as_mut().map(|pipe| read_available(pipe, bytes, until)) {
        Some(Drain::Eof) => *pipe = None,
        Some(Drain::Deadline) => return false,
        _ => {}
    }
    true
}

#[derive(PartialEq, Eq)]
enum Drain {
    Eof,
    Pending,
    Deadline,
}

fn read_available(mut reader: impl std::io::Read, bytes: &mut Vec<u8>, until: Instant) -> Drain {
    let mut chunk = [0u8; 4096];
    while Instant::now() < until {
        match reader.read(&mut chunk) {
            Ok(0) => return Drain::Eof,
            Ok(size) => bytes.extend_from_slice(&chunk[..size]),
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => return Drain::Pending,
            Err(error) => panic!("fixture output read failed: {error}"),
        }
    }
    Drain::Deadline
}
