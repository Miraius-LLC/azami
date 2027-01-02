//! Bounded managed logs. Foreground streams retain their existing behavior.
//!
//! A pipe drain never waits for disk: its bounded queue drops diagnostic chunks
//! when full. Delivery does not wait for the disk writer. Shutdown allows a
//! bounded drain interval; blocked writers cannot hold the process open.
use super::*;
use std::{
    io::{self, Seek, SeekFrom},
    sync::{OnceLock, mpsc},
    thread,
};

const LIMIT: u64 = 1024 * 1024;
const CHUNK: usize = 4096;
const QUEUE: usize = 32;
static MANAGED: OnceLock<Paths> = OnceLock::new();

fn open_log(path: &Path, uid: u32) -> Result<File, Error> {
    let exists = safe_path(path, uid, false, true)?;
    let before = exists
        .then(|| fs::symlink_metadata(path))
        .transpose()
        .map_err(|_| Error::OperationFailed)?;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(!exists)
        .custom_flags(nix::libc::O_NOFOLLOW)
        .mode(0o600)
        .open(path)
        .map_err(|_| Error::OperationFailed)?;
    let metadata = file.metadata().map_err(|_| Error::OperationFailed)?;
    if metadata.uid() != uid
        || metadata.mode() & 0o077 != 0
        || metadata.nlink() != 1
        || !metadata.is_file()
        || before
            .is_some_and(|before| before.ino() != metadata.ino() || before.dev() != metadata.dev())
    {
        return Err(Error::DefinitionConflict);
    }
    Ok(file)
}

struct RotatingLog {
    current: File,
    previous: File,
    limit: u64,
    length: u64,
}

impl RotatingLog {
    fn open(paths: &Paths, stream: &str, limit: u64) -> Result<Self, Error> {
        let current = open_log(&paths.log(stream), paths.uid)?;
        let previous = open_log(&paths.state.join(format!("{stream}.log.1")), paths.uid)?;
        let mut log = Self {
            current,
            previous,
            limit,
            length: 0,
        };
        // Bound preexisting logs too. Operate on verified open files, never
        // rename over an independently replaced path during live rotation.
        for file in [&mut log.current, &mut log.previous] {
            let length = file.metadata().map_err(|_| Error::OperationFailed)?.len();
            if length > limit {
                file.seek(SeekFrom::End(-(limit as i64)))
                    .map_err(|_| Error::OperationFailed)?;
                let mut tail = Vec::new();
                file.take(limit)
                    .read_to_end(&mut tail)
                    .map_err(|_| Error::OperationFailed)?;
                file.set_len(0).map_err(|_| Error::OperationFailed)?;
                file.seek(SeekFrom::Start(0))
                    .map_err(|_| Error::OperationFailed)?;
                file.write_all(&tail).map_err(|_| Error::OperationFailed)?;
            }
        }
        log.length = log
            .current
            .seek(SeekFrom::End(0))
            .map_err(|_| Error::OperationFailed)?;
        Ok(log)
    }

    fn write(&mut self, mut bytes: &[u8]) -> io::Result<()> {
        while !bytes.is_empty() {
            if self.length == self.limit {
                self.current.seek(SeekFrom::Start(0))?;
                self.previous.set_len(0)?;
                self.previous.seek(SeekFrom::Start(0))?;
                io::copy(
                    &mut (&mut self.current).take(self.limit),
                    &mut self.previous,
                )?;
                self.current.set_len(0)?;
                self.current.seek(SeekFrom::Start(0))?;
                self.length = 0;
            }
            let count = bytes.len().min((self.limit - self.length) as usize);
            self.current.write_all(&bytes[..count])?;
            self.length += count as u64;
            bytes = &bytes[count..];
        }
        Ok(())
    }
}

fn drain(mut input: impl Read, output: mpsc::SyncSender<Vec<u8>>) {
    let mut buffer = [0_u8; CHUNK];
    let mut dropped = 0_u64;
    loop {
        let count = match input.read(&mut buffer) {
            Ok(0) => return,
            Ok(count) => count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return,
        };
        if dropped != 0 {
            let message = format!(
                "\n[azami: {dropped} diagnostic bytes omitted while log writer was busy]\n"
            );
            if output.try_send(message.into_bytes()).is_ok() {
                dropped = 0;
            }
        }
        if output.try_send(buffer[..count].to_vec()).is_err() {
            dropped = dropped.saturating_add(count as u64);
        }
    }
}

fn redirect(paths: &Paths, stream: &str) -> Result<mpsc::Receiver<()>, Error> {
    let mut log = RotatingLog::open(paths, stream, LIMIT)?;
    let (reader, writer) = rustix::pipe::pipe().map_err(|_| Error::OperationFailed)?;
    for fd in [&reader, &writer] {
        rustix::io::fcntl_setfd(fd, rustix::io::FdFlags::CLOEXEC)
            .map_err(|_| Error::OperationFailed)?;
    }
    let (sender, receiver) = mpsc::sync_channel::<Vec<u8>>(QUEUE);
    let (done, completed) = mpsc::channel();
    thread::Builder::new()
        .name(format!("worker-{stream}-disk"))
        .spawn(move || {
            let mut failed = false;
            for chunk in receiver {
                // If disk fails, continue draining the queue. Diagnostics must not
                // stop a Worker that can still deliver work.
                if !failed && log.write(&chunk).is_err() {
                    failed = true;
                }
            }
            let _ = done.send(());
        })
        .map_err(|_| Error::OperationFailed)?;
    thread::Builder::new()
        .name(format!("worker-{stream}-drain"))
        .spawn(move || {
            drain(File::from(reader), sender);
        })
        .map_err(|_| Error::OperationFailed)?;
    if stream == "stderr" {
        rustix::stdio::dup2_stderr(&writer)
    } else {
        rustix::stdio::dup2_stdout(&writer)
    }
    .map_err(|_| Error::OperationFailed)?;
    Ok(completed)
}

const STARTUP_LIMIT: u64 = 64 * 1024;
const FLUSH_BUDGET: Duration = Duration::from_millis(500);

pub(super) fn prepare_startup(paths: &Paths) -> Result<File, Error> {
    let mut file = open_log(&paths.log("startup"), paths.uid)?;
    if file.metadata().map_err(|_| Error::OperationFailed)?.len() > STARTUP_LIMIT {
        file.set_len(0).map_err(|_| Error::OperationFailed)?;
    }
    file.seek(SeekFrom::End(0))
        .map_err(|_| Error::OperationFailed)?;
    Ok(file)
}

pub(crate) struct LogGuard {
    startup: File,
    null: File,
    completed: Vec<mpsc::Receiver<()>>,
    shutdown: Option<(Instant, bool)>,
}

impl LogGuard {
    pub(crate) fn use_shutdown_deadline(&mut self, deadline: Instant, writer_finished: bool) {
        self.shutdown = Some((deadline, writer_finished));
    }
}

fn finish(completed: &[mpsc::Receiver<()>], deadline: Instant) {
    for receiver in completed {
        let _ = receiver.recv_timeout(deadline.saturating_duration_since(Instant::now()));
    }
}

impl Drop for LogGuard {
    fn drop(&mut self) {
        let (deadline, writer_finished) = self
            .shutdown
            .unwrap_or_else(|| (Instant::now() + FLUSH_BUDGET, true));
        if !writer_finished || deadline <= Instant::now() {
            return;
        }
        // Closing the pipe writers lets their readers drain to EOF. Never join
        // disk threads: a child holding a pipe or stuck disk has a fixed budget.
        let _ = rustix::stdio::dup2_stdout(&self.null);
        let _ = rustix::stdio::dup2_stderr(&self.startup);
        #[cfg(test)]
        crate::worker_output::process_tests::mark("managed-drain");
        finish(&self.completed, deadline);
    }
}

pub(crate) fn start_from_environment() -> Result<Option<LogGuard>, Error> {
    #[cfg(test)]
    if std::env::var_os("AZAMI_TEST_DIAGNOSTIC_MANAGED").is_some() {
        let (done, blocked) = mpsc::channel();
        // Owned only by the disposable process, like a stalled disk thread.
        thread::spawn(move || {
            let _done = done;
            loop {
                thread::park();
            }
        });
        return Ok(Some(LogGuard {
            startup: tempfile::tempfile().unwrap(),
            null: OpenOptions::new().write(true).open("/dev/null").unwrap(),
            completed: vec![blocked],
            shutdown: None,
        }));
    }
    let Some(state) = std::env::var_os("AZAMI_WORKER_SERVICE_STATE").map(PathBuf::from) else {
        return Ok(None);
    };
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or(Error::ConfigurationInvalid)?;
    let label = state
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or(Error::ConfigurationInvalid)?;
    let paths = Paths::new(home, nix::unistd::Uid::effective().as_raw(), label.into());
    if state != paths.state {
        return Err(Error::ConfigurationInvalid);
    }
    validate_paths(&paths)?;
    let startup = prepare_startup(&paths)?;
    rustix::stdio::dup2_stderr(&startup).map_err(|_| Error::OperationFailed)?;
    let mut guard = LogGuard {
        startup,
        null: OpenOptions::new()
            .write(true)
            .open("/dev/null")
            .map_err(|_| Error::OperationFailed)?,
        completed: Vec::new(),
        shutdown: None,
    };
    // launchctl can take longer than its budget while the machine boots, and
    // nothing would start this process again.
    systemd::validate_managed_start(&paths)?;
    guard.completed.push(redirect(&paths, "stdout")?);
    guard.completed.push(redirect(&paths, "stderr")?);
    MANAGED.set(paths).map_err(|_| Error::OperationFailed)?;
    Ok(Some(guard))
}

pub(crate) fn save_identity(record: &str) {
    let Some(paths) = MANAGED.get() else {
        return;
    };
    if let Err(error) = super::write_identity(paths, record) {
        eprintln!("Worker startup identity was not saved: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn managed_exit_child() {
        let Some(home) = std::env::var_os("AZAMI_TEST_LOG_HOME") else {
            return;
        };
        let paths = Paths::new(
            home.into(),
            nix::unistd::Uid::effective().as_raw(),
            "test-logs".into(),
        );
        if std::env::var_os("AZAMI_TEST_EARLY_FAILURE").is_some() {
            // No owned definition exists: initialization must leave the reason
            // in startup.log, even though no managed pipe has been installed.
            let failure = start_from_environment();
            assert!(failure.is_err());
            eprintln!("fixture early initialization failure");
            return;
        }
        let mut guard = LogGuard {
            startup: prepare_startup(&paths).unwrap(),
            null: OpenOptions::new().write(true).open("/dev/null").unwrap(),
            completed: Vec::new(),
            shutdown: None,
        };
        guard.completed.push(redirect(&paths, "stdout").unwrap());
        guard.completed.push(redirect(&paths, "stderr").unwrap());
        eprintln!("fixture final failure or graceful stop line");
        println!("fixture final stdout line");
        drop(guard);
    }

    #[test]
    fn subprocess_preserves_early_failure_and_final_lines() {
        let home = tempfile::Builder::new()
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir()
            .unwrap();
        let paths = Paths::new(
            home.path().to_owned(),
            nix::unistd::Uid::effective().as_raw(),
            "test-logs".into(),
        );
        let _lock = lock(&paths).unwrap();
        for early in [false, true] {
            let mut child = std::process::Command::new(std::env::current_exe().unwrap());
            child
                .env_clear()
                .env("PATH", "/usr/bin:/bin")
                .env("HOME", home.path())
                .env("AZAMI_TEST_LOG_HOME", home.path())
                .env("AZAMI_WORKER_SERVICE_STATE", &paths.state)
                .args([
                    "--exact",
                    "worker_service::logging::tests::managed_exit_child",
                    "--nocapture",
                ]);
            if early {
                child.env("AZAMI_TEST_EARLY_FAILURE", "1");
            }
            let output = child.output().unwrap();
            assert!(output.status.success(), "child failed: {:?}", output.status);
        }
        assert!(
            fs::read_to_string(paths.log("startup"))
                .unwrap()
                .contains("fixture early initialization failure")
        );
        assert!(
            fs::read_to_string(paths.log("stderr"))
                .unwrap()
                .contains("fixture final failure or graceful stop line")
        );
        assert!(
            fs::read_to_string(paths.log("stdout"))
                .unwrap()
                .contains("fixture final stdout line")
        );
    }

    #[test]
    fn managed_start_child() {
        if std::env::var_os("AZAMI_TEST_MANAGED_START").is_some() {
            drop(start_from_environment().expect("the owned files are valid"));
        }
    }

    #[test]
    fn managed_start_needs_only_its_owned_files() {
        let (_temp, paths, plan) = super::super::tests::fixture();
        let _lock = lock(&paths).unwrap();
        prepare_files(&paths, &plan).unwrap();
        // launchd does not know this job. A busy launchctl must not matter either.
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", &paths.home)
            .env("AZAMI_TEST_MANAGED_START", "1")
            .env("AZAMI_WORKER_SERVICE_STATE", &paths.state)
            .args([
                "--exact",
                "worker_service::logging::tests::managed_start_child",
                "--nocapture",
            ])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            fs::read_to_string(paths.log("startup")).unwrap()
        );
    }

    #[test]
    fn startup_log_is_bounded_before_normal_logging() {
        let (_temp, paths, _) = super::super::tests::fixture();
        let _lock = lock(&paths).unwrap();
        let mut file = prepare_startup(&paths).unwrap();
        file.write_all(&vec![b'x'; STARTUP_LIMIT as usize + 1])
            .unwrap();
        drop(file);
        let mut file = prepare_startup(&paths).unwrap();
        file.write_all(b"early failure\n").unwrap();
        assert_eq!(fs::read(paths.log("startup")).unwrap(), b"early failure\n");
    }

    #[test]
    fn completion_wait_drains_final_lines_and_has_a_shared_deadline() {
        let (_temp, paths, _) = super::super::tests::fixture();
        let _lock = lock(&paths).unwrap();
        let mut log = RotatingLog::open(&paths, "stderr", 1024).unwrap();
        let (sender, receiver) = mpsc::sync_channel::<Vec<u8>>(QUEUE);
        let (done, completed) = mpsc::channel();
        let writer = thread::spawn(move || {
            for bytes in receiver {
                log.write(&bytes).unwrap();
            }
            done.send(()).unwrap();
        });
        sender
            .send(b"last failure or shutdown line\n".to_vec())
            .unwrap();
        drop(sender);
        finish(&[completed], Instant::now() + FLUSH_BUDGET);
        assert_eq!(
            fs::read(paths.log("stderr")).unwrap(),
            b"last failure or shutdown line\n"
        );
        writer.join().unwrap();
        let (_held, blocked) = mpsc::channel();
        finish(&[blocked], Instant::now());
    }

    #[test]
    fn rotation_is_bounded_without_replacing_an_independent_path() {
        let (_temp, paths, _) = super::super::tests::fixture();
        let _lock = lock(&paths).unwrap();
        let mut log = RotatingLog::open(&paths, "stderr", 16).unwrap();
        log.write(b"abcdefghijklmnop0123456789ABCDEFnext").unwrap();
        assert_eq!(fs::read(paths.log("stderr")).unwrap(), b"next");
        assert_eq!(
            fs::read(paths.state.join("stderr.log.1")).unwrap(),
            b"0123456789ABCDEF"
        );
        let old = paths.state.join("old-log");
        fs::rename(paths.log("stderr"), &old).unwrap();
        fs::write(paths.log("stderr"), b"independent").unwrap();
        log.write(&[b'x'; 64]).unwrap();
        assert_eq!(fs::read(paths.log("stderr")).unwrap(), b"independent");
        assert!(fs::metadata(old).unwrap().len() <= 16);
        assert!(
            fs::metadata(paths.state.join("stderr.log.1"))
                .unwrap()
                .len()
                <= 16
        );
    }

    #[test]
    fn saturated_disk_queue_does_not_block_pipe_drain() {
        let (reader, writer) = rustix::pipe::pipe().unwrap();
        let (sender, _blocked_disk) = mpsc::sync_channel(1);
        let drain = thread::spawn(move || drain(File::from(reader), sender));
        let (done, completed) = mpsc::channel();
        thread::spawn(move || {
            File::from(writer)
                .write_all(&vec![b'x'; 2 * 1024 * 1024])
                .unwrap();
            done.send(()).unwrap();
        });
        completed
            .recv_timeout(Duration::from_secs(5))
            .expect("pipe drain must not wait for the disk queue");
        drain.join().unwrap();
    }
}
