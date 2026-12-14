//! Bounded managed logs. Foreground streams retain their existing behavior.
//!
//! A pipe drain never waits for disk: its bounded queue drops diagnostic chunks
//! when full. Delivery does not wait for the disk writer. Shutdown does not join
//! potentially blocked writers, so queued diagnostics are best effort.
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

fn redirect(paths: &Paths, stream: &str) -> Result<(), Error> {
    let mut log = RotatingLog::open(paths, stream, LIMIT)?;
    let (reader, writer) = rustix::pipe::pipe().map_err(|_| Error::OperationFailed)?;
    for fd in [&reader, &writer] {
        rustix::io::fcntl_setfd(fd, rustix::io::FdFlags::CLOEXEC)
            .map_err(|_| Error::OperationFailed)?;
    }
    let (sender, receiver) = mpsc::sync_channel::<Vec<u8>>(QUEUE);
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
    .map_err(|_| Error::OperationFailed)
}

pub(crate) fn start_from_environment() -> Result<(), Error> {
    let Some(state) = std::env::var_os("AZAMI_WORKER_SERVICE_STATE").map(PathBuf::from) else {
        return Ok(());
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
    let (manifest, job) = owned(&paths, &Launchctl)?;
    // launchd can publish its new PID after exec has reached this function.
    // Validate the loaded definition; reject a different published process.
    if manifest.is_none()
        || job.is_none_or(|job| job.pid.is_some_and(|pid| pid != std::process::id()))
    {
        return Err(Error::DefinitionConflict);
    }
    redirect(&paths, "stdout")?;
    redirect(&paths, "stderr")?;
    MANAGED.set(paths).map_err(|_| Error::OperationFailed)
}

pub(crate) fn save_identity(record: &str) {
    let Some(paths) = MANAGED.get() else {
        return;
    };
    let save = || -> Result<(), Error> {
        if record.len() >= 4096 {
            return Err(Error::ConfigurationInvalid);
        }
        let path = paths.state.join("running-build.json");
        if let Some(previous) = read_private(&path, paths.uid)? {
            let previous_record: Startup =
                serde_json::from_slice(&previous).map_err(|_| Error::DefinitionConflict)?;
            if previous_record.event != "build_identity" || previous_record.role != "worker" {
                return Err(Error::DefinitionConflict);
            }
            remove_owned_file(paths, &path, &previous)?;
        }
        // Written once before delivery. No queue or log-retention dependency.
        create_new_file(&path, record.as_bytes())
    };
    if let Err(error) = save() {
        eprintln!("Worker startup identity was not saved: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
