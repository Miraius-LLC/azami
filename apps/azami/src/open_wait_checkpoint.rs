//! Private local continuation for the coordinator's all-open wait.

use std::{
    fs,
    io::{self, Read as _, Write},
    path::{Path, PathBuf},
};

#[cfg(unix)]
use azami_cli::MemberArgs;
use azami_client::formation_entry::{OpenTaskWait, OpenTaskWaitPosition, ReadOpenTaskWait};
use serde::{Deserialize, Serialize};
#[cfg(unix)]
use sha2::{Digest as _, Sha256};
#[cfg(unix)]
use std::env;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Position {
    sequence: i64,
    history_proof: [u8; 32],
}

pub(crate) struct Checkpoint {
    path: PathBuf,
    previous: Option<Position>,
}

impl Checkpoint {
    #[cfg(unix)]
    pub(crate) fn load(
        origin: &str,
        actor: &MemberArgs,
        placement: &str,
        progress: bool,
    ) -> Option<Self> {
        let directory = env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| {
                env::var_os("HOME")
                    .map(PathBuf::from)
                    .filter(|path| path.is_absolute())
                    .map(|home| home.join(".local/state"))
            })?;
        if placement.is_empty() {
            return None;
        }
        let scope =
            serde_json::to_vec(&(origin, &actor.run, &actor.as_member, placement, progress))
                .expect("checkpoint scope serializes");
        let key: String = Sha256::digest(scope)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let path = directory
            .join("azami/open-task-wait")
            .join(format!("{key}.json"));
        let previous = read(&path);
        Some(Self { path, previous })
    }

    pub(crate) fn apply(&self, request: &mut ReadOpenTaskWait) {
        request.checkpoint = self.previous.as_ref().map_or_else(
            || OpenTaskWaitPosition::default().into(),
            |previous| {
                OpenTaskWaitPosition {
                    sequence: previous.sequence,
                    history_proof: previous.history_proof.to_vec(),
                    ..Default::default()
                }
                .into()
            },
        );
    }

    pub(crate) fn publish(self, response: &OpenTaskWait) -> Option<PendingCheckpoint> {
        let sequence = i64::try_from(response.report.as_option()?.sequence).ok()?;
        let history_proof = response.history_proof.as_slice().try_into().ok()?;
        Some(PendingCheckpoint {
            checkpoint: self,
            position: Position {
                sequence,
                history_proof,
            },
        })
    }
}

pub(crate) struct PendingCheckpoint {
    checkpoint: Checkpoint,
    position: Position,
}

pub(crate) fn check_stdout(pending: Option<&PendingCheckpoint>) -> io::Result<()> {
    #[cfg(unix)]
    if pending.is_some() {
        use rustix::fs::{OFlags, fcntl_getfl};
        // Rust's shared stdout can treat EBADF as a successful discard.
        if fcntl_getfl(io::stdout())? & OFlags::ACCMODE == OFlags::RDONLY {
            return Err(io::Error::other("stdout is read-only"));
        }
    }
    #[cfg(not(unix))]
    let _ = pending;
    Ok(())
}

impl PendingCheckpoint {
    fn save(self) -> io::Result<()> {
        let path = &self.checkpoint.path;
        let parent = path.parent().expect("checkpoint has a directory");
        let mut directories = fs::DirBuilder::new();
        directories.recursive(true);
        let mut lock_options = fs::OpenOptions::new();
        lock_options.create(true).write(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _};
            directories.mode(0o700);
            lock_options
                .mode(0o600)
                .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32);
        }
        directories.create(parent)?;
        let lock = lock_options.open(path.with_extension("lock"))?;
        lock.try_lock()?;
        if read(path) != self.checkpoint.previous {
            return Ok(());
        }
        let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
        serde_json::to_writer(&mut temporary, &self.position)?;
        temporary.persist(path)?;
        Ok(())
    }
}

fn read(path: &Path) -> Option<Position> {
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use rustix::fs::OFlags;
        use std::os::unix::fs::OpenOptionsExt as _;
        options.custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32);
    }
    let file = options.open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(513).read_to_end(&mut bytes).ok()?;
    let position: Position = serde_json::from_slice(&bytes).ok()?;
    (position.sequence > 0).then_some(position)
}

pub(crate) fn finish(mut output: impl Write, pending: Option<PendingCheckpoint>) -> io::Result<()> {
    if let Some(pending) = pending {
        output.flush()?;
        // A failed local save is safe. Another wait can replay the Report.
        let _ = pending.save();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flush_failure_keeps_the_previous_position_and_concurrent_updates_are_preserved() {
        struct Unflushable;
        impl io::Write for Unflushable {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                Ok(bytes.len())
            }

            fn flush(&mut self) -> io::Result<()> {
                Err(io::Error::other("fixture flush failure"))
            }
        }

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("wait.json");
        let pending = |sequence| PendingCheckpoint {
            checkpoint: Checkpoint {
                path: path.clone(),
                previous: read(&path),
            },
            position: Position {
                sequence,
                history_proof: [4; 32],
            },
        };
        finish(Vec::new(), Some(pending(1))).unwrap();
        assert!(finish(Unflushable, Some(pending(2))).is_err());
        assert_eq!(read(&path).unwrap().sequence, 1);

        let concurrent = pending(2);
        finish(Vec::new(), Some(pending(3))).unwrap();
        finish(Vec::new(), Some(concurrent)).unwrap();
        assert_eq!(read(&path).unwrap().sequence, 3);
    }
}
