#![forbid(unsafe_code)]

use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::AsFd;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::net::UnixListener;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{self, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const HOOK_LIMIT: u64 = 8192;

fn event(root: &Path, name: &str, inode: u64) -> io::Result<()> {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let mut events = OpenOptions::new()
        .create(true)
        .append(true)
        .open(root.join("events"))?;
    writeln!(events, "{name} {timestamp} {} {inode}", process::id())
}

fn receive(root: &Path, listener: &UnixListener, phase: &str, expired: bool) -> io::Result<()> {
    let deadline = Instant::now() + Duration::from_secs(3);
    listener.set_nonblocking(true)?;
    for number in 0..6 {
        let mut peer = loop {
            match listener.accept() {
                Ok((peer, _)) => break peer,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    if Instant::now() >= deadline {
                        if expired {
                            return Ok(());
                        }
                        return Err(io::Error::from(io::ErrorKind::TimedOut));
                    }
                    thread::sleep(Duration::from_millis(1));
                }
                Err(error) if expired && error.kind() == io::ErrorKind::ConnectionAborted => {
                    continue;
                }
                Err(error) => return Err(error),
            }
        };
        let read = (|| {
            if !expired {
                peer.set_nonblocking(false)?;
                peer.set_read_timeout(Some(Duration::from_millis(900)))?;
            }
            let mut payload = Vec::new();
            (&mut peer).take(HOOK_LIMIT + 1).read_to_end(&mut payload)?;
            if payload.is_empty() || payload.len() as u64 > HOOK_LIMIT {
                return Err(io::Error::from(io::ErrorKind::InvalidData));
            }
            Ok(payload)
        })();
        let payload = match read {
            Ok(payload) => payload,
            Err(error) if expired => {
                eprintln!("expired peer read: {error}");
                continue;
            }
            Err(error) => return Err(error),
        };

        let spool = root.join("spool");
        let mut record = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(spool.join(format!("{phase}-{number:02}")))?;
        record.write_all(&payload)?;
        record.sync_all()?;
        File::open(&spool)?.sync_all()?;
        // A hook can expire after writing evidence and before reading its ACK.
        match peer.write_all(b"saved\n") {
            Ok(()) => {}
            Err(error) if expired => eprintln!("expired peer ack: {error}"),
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

fn replace(mut command: Command, listener: &UnixListener, lock: &File) -> io::Result<()> {
    Err(command
        .stdin(Stdio::from(listener.as_fd().try_clone_to_owned()?))
        .stdout(Stdio::from(lock.as_fd().try_clone_to_owned()?))
        .exec())
}

fn main() -> io::Result<()> {
    let mut args = env::args_os().skip(1);
    let root = PathBuf::from(args.next().unwrap());
    let mode = args.next().unwrap();
    let path = root.join("runtime/azami-hooks/receipt.sock");
    if mode == "resume" || mode == "recover" {
        assert_eq!(cfg!(candidate_image), mode == "resume");
        let delay = args.next().unwrap().to_string_lossy().parse().unwrap();
        let candidate = args.next().unwrap();
        let previous = PathBuf::from(args.next().unwrap());
        let listener = UnixListener::from(io::stdin().as_fd().try_clone_to_owned()?);
        let lock = File::from(io::stdout().as_fd().try_clone_to_owned()?);
        assert_eq!(listener.local_addr()?.as_pathname(), Some(path.as_path()));
        let inode = fs::symlink_metadata(&path)?.ino();
        let entry = if mode == "recover" {
            "old_reentered"
        } else {
            "entered"
        };
        event(&root, entry, inode)?;
        thread::sleep(Duration::from_millis(delay));
        if candidate == "fail" {
            process::exit(42);
        }
        if candidate == "fallback" {
            let mut old = Command::new(previous);
            old.arg(&root)
                .args(["recover", "0", "ok"])
                .arg(env::current_exe()?);
            return replace(old, &listener, &lock);
        }
        event(&root, "accepting", inode)?;
        receive(&root, &listener, "during", delay >= 900)?;
        event(&root, "drained", inode)?;
        receive(&root, &listener, "after", false)?;
        event(&root, "complete", inode)?;
        // Keep the final memory observable until the test harness closes control.
        let mut control = std::os::unix::net::UnixStream::connect(root.join("control.sock"))?;
        control.read_exact(&mut [0])?;
        return Ok(());
    }

    assert!(!cfg!(candidate_image));
    let replacement = args.next().unwrap();
    let delay = args.next().unwrap();
    let candidate = args.next().unwrap();
    let lock = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(root.join("receipt.lock"))?;
    lock.try_lock()?;
    let listener = UnixListener::bind(&path)?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    let inode = fs::symlink_metadata(&path)?.ino();
    event(&root, "steady", inode)?;
    receive(&root, &listener, "before", false)?;
    let mut control = std::os::unix::net::UnixStream::connect(root.join("control.sock"))?;
    control.read_exact(&mut [0])?;
    event(&root, "exec", inode)?;
    let mut next = Command::new(replacement);
    next.arg(&root)
        .arg("resume")
        .arg(delay)
        .arg(candidate)
        .arg(env::current_exe()?);
    replace(next, &listener, &lock)
}
