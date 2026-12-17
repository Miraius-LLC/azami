//! Private local continuation for the coordinator's all-open wait.

use std::io::{self, Write};
#[cfg(unix)]
use std::{fs::File, io::Read as _, os::fd::OwnedFd, path::Path};

#[cfg(unix)]
use crate::private_state::{
    FILE_FLAGS, check_directory, check_file, check_private_file, open_directory, writable_stdout,
};
#[cfg(unix)]
use azami_cli::MemberArgs;
use azami_client::formation_entry::{OpenTaskWait, OpenTaskWaitPosition, ReadOpenTaskWait};
#[cfg(unix)]
use rustix::fs::{self, AtFlags, Mode, OFlags};
use serde::{Deserialize, Serialize};
#[cfg(unix)]
use sha2::{Digest as _, Sha256};

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Position {
    sequence: i64,
    history_proof: [u8; 32],
}

pub(crate) struct Checkpoint {
    #[cfg(unix)]
    directory: OwnedFd,
    #[cfg(unix)]
    key: String,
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
        let directory = crate::private_state::state_home()?;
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
        Self::open(&directory, key).ok()
    }

    #[cfg(unix)]
    fn open(state_home: &Path, key: String) -> io::Result<Self> {
        let directory = open_directory(state_home, "open-task-wait")?;
        let previous = read_position(&directory, &format!("{key}.json"))?;
        check_file(&directory, &format!("{key}.lock"))?;
        Ok(Self {
            directory,
            key,
            previous,
        })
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
        writable_stdout()?;
    }
    #[cfg(not(unix))]
    let _ = pending;
    Ok(())
}

#[cfg(unix)]
impl PendingCheckpoint {
    fn save(self) -> io::Result<()> {
        let directory = &self.checkpoint.directory;
        check_directory(directory, true)?;
        let name = format!("{}.json", self.checkpoint.key);
        let lock_name = format!("{}.lock", self.checkpoint.key);
        check_file(directory, &lock_name)?;
        let lock = File::from(fs::openat(
            directory,
            lock_name.as_str(),
            OFlags::CREATE | OFlags::WRONLY | FILE_FLAGS,
            Mode::RUSR | Mode::WUSR,
        )?);
        check_private_file(&fs::fstat(&lock)?)?;
        lock.try_lock()?;
        if read_position(directory, &name)? != self.checkpoint.previous {
            return Ok(());
        }

        let temporary = format!(".{}.tmp", uuid::Uuid::new_v4());
        let mut file = File::from(fs::openat(
            directory,
            temporary.as_str(),
            OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY | FILE_FLAGS,
            Mode::RUSR | Mode::WUSR,
        )?);
        let result = (|| {
            serde_json::to_writer(&mut file, &self.position)?;
            fs::renameat(directory, temporary.as_str(), directory, name.as_str())?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::unlinkat(directory, temporary.as_str(), AtFlags::empty());
        }
        result
    }
}

#[cfg(unix)]
fn read_position(directory: &OwnedFd, name: &str) -> io::Result<Option<Position>> {
    if !check_file(directory, name)? {
        return Ok(None);
    }
    let file = File::from(fs::openat(
        directory,
        name,
        OFlags::RDONLY | FILE_FLAGS,
        Mode::empty(),
    )?);
    check_private_file(&fs::fstat(&file)?)?;
    let mut bytes = Vec::new();
    file.take(513).read_to_end(&mut bytes)?;
    if bytes.len() > 512 {
        return Ok(None);
    }
    Ok(serde_json::from_slice::<Position>(&bytes)
        .ok()
        .filter(|position| position.sequence > 0))
}

pub(crate) fn finish(mut output: impl Write, pending: Option<PendingCheckpoint>) -> io::Result<()> {
    if let Some(pending) = pending {
        output.flush()?;
        // The output already carries an explicit continuation if this save fails.
        #[cfg(unix)]
        let _ = pending.save();
        #[cfg(not(unix))]
        let _ = pending;
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests;
