//! Keep the published identity of a Claude terminal across Worker replacement.

use std::{
    fs::{self, File},
    io,
    num::NonZeroU64,
    path::{Path, PathBuf},
};

use azami_plugin::claude_process::{process_stamp, worker_effective_uid};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use crate::hook_receipts::{ensure_private_directory, read_private_file};

pub(super) struct WindowPins(pub(super) PathBuf);

pub(super) type Process = (u32, NonZeroU64);

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(super) struct Leader(pub(super) u32, pub(super) NonZeroU64);

impl Leader {
    pub(super) fn ended(self) -> bool {
        let Some(uid) = worker_effective_uid() else {
            return false;
        };
        if let Some((start, _)) = process_stamp(self.0, uid) {
            return start != self.1;
        }
        i32::try_from(self.0)
            .ok()
            .and_then(rustix::process::Pid::from_raw)
            .is_some_and(|pid| {
                rustix::process::test_kill_process(pid) == Err(rustix::io::Errno::SRCH)
            })
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(super) struct Alias {
    pub(super) target: String,
    pub(super) window: String,
    pub(super) binding: String,
    pub(super) process: Process,
    // Earlier pins did not require agreement between both sources.
    pub(super) verified_conversation: Option<String>,
}

#[derive(Deserialize, Serialize)]
pub(super) struct Pin {
    pub(super) terminal: String,
    pub(super) leader: Leader,
    pub(super) process: Process,
    pub(super) alias: Option<Alias>,
}

impl WindowPins {
    fn path(&self, terminal: &str) -> PathBuf {
        self.0.join(hex::encode(Sha256::digest(terminal)))
    }

    fn uid() -> io::Result<u32> {
        worker_effective_uid().ok_or_else(|| io::ErrorKind::PermissionDenied.into())
    }

    fn read(path: &Path, uid: u32) -> io::Result<Pin> {
        serde_json::from_slice(&read_private_file(path, uid, 4096)?).map_err(io::Error::other)
    }

    pub(super) fn prepare(&self) -> io::Result<Vec<Pin>> {
        let uid = Self::uid()?;
        ensure_private_directory(&self.0, uid)?;
        let mut pins = Vec::new();
        for entry in fs::read_dir(&self.0)? {
            let path = entry?.path();
            let Ok(pin) = Self::read(&path, uid) else {
                continue;
            };
            if self.path(&pin.terminal) != path {
                continue;
            }
            if !pin.leader.ended() {
                pins.push(pin);
            } else {
                match fs::remove_file(path) {
                    Ok(()) => {}
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                    Err(error) => return Err(error),
                }
            }
        }
        Ok(pins)
    }

    pub(super) fn load(
        &self,
        terminal: &str,
        leader: Leader,
    ) -> io::Result<Option<(Process, Option<Alias>)>> {
        match Self::read(&self.path(terminal), Self::uid()?) {
            Ok(pin) if pin.terminal == terminal && pin.leader == leader => {
                Ok(Some((pin.process, pin.alias)))
            }
            Ok(_) => Err(io::ErrorKind::InvalidData.into()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub(super) fn save(
        &self,
        terminal: &str,
        leader: Leader,
        process: Process,
        alias: Option<&Alias>,
    ) -> io::Result<()> {
        let path = self.path(terminal);
        let previous = match Self::read(&path, Self::uid()?) {
            Ok(pin) if pin.terminal == terminal && pin.leader == leader => Some(pin),
            Ok(_) => return Err(io::ErrorKind::InvalidData.into()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        };
        if previous
            .as_ref()
            .is_some_and(|pin| pin.process == process && pin.alias.as_ref() == alias)
        {
            return Ok(());
        }
        let mut pending = tempfile::NamedTempFile::new_in(&self.0)?;
        serde_json::to_writer(
            &mut pending,
            &Pin {
                terminal: terminal.into(),
                leader,
                process,
                alias: alias.cloned(),
            },
        )?;
        pending.as_file().sync_all()?;
        if previous.is_some() {
            pending.persist(path)?;
        } else {
            pending.persist_noclobber(path)?;
        }
        File::open(&self.0)?.sync_all()
    }
}
