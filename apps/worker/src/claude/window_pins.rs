//! Keep the published identity of a Claude terminal across Worker replacement.

use std::{
    fs::{self, File, OpenOptions},
    io,
    num::NonZeroU64,
    os::unix::fs::OpenOptionsExt as _,
    path::{Path, PathBuf},
};

use azami_plugin::claude_process::{process_stamp, worker_effective_uid};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use crate::hook_receipts::{check_private_path, ensure_private_directory, read_private_file};

pub(super) struct WindowPins {
    pub(super) directory: PathBuf,
    pub(super) legacy: Option<PathBuf>,
}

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
        self.directory.join(hex::encode(Sha256::digest(terminal)))
    }

    fn uid() -> io::Result<u32> {
        worker_effective_uid().ok_or_else(|| io::ErrorKind::PermissionDenied.into())
    }

    fn read(path: &Path, uid: u32) -> io::Result<Pin> {
        serde_json::from_slice(&read_private_file(path, uid, 4096)?).map_err(io::Error::other)
    }

    pub(super) fn prepare(&self) -> io::Result<Vec<Pin>> {
        let uid = Self::uid()?;
        fs::create_dir_all(self.directory.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
        ensure_private_directory(&self.directory, uid)?;
        if let Some(legacy) = self
            .legacy
            .as_deref()
            .filter(|path| *path != self.directory.as_path())
        {
            self.import_legacy(legacy, uid)?;
        }
        self.read_pins(uid, true)
    }

    fn import_legacy(&self, legacy: &Path, uid: u32) -> io::Result<()> {
        let marker = self.directory.join("runtime-pins-imported");
        if marker.try_exists()? {
            return Ok(());
        }
        match check_private_path(legacy, uid, true) {
            Ok(()) => {
                let old = Self {
                    directory: legacy.into(),
                    legacy: None,
                };
                for pin in old.read_pins(uid, false)? {
                    if self.path(&pin.terminal).try_exists()? {
                        continue;
                    }
                    if let Err(error) = self.write_pin(&pin, false)
                        && error.kind() != io::ErrorKind::AlreadyExists
                    {
                        return Err(error);
                    }
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(marker)
        {
            Ok(_) => File::open(&self.directory)?.sync_all(),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
            Err(error) => Err(error),
        }
    }

    fn read_pins(&self, uid: u32, remove_stale: bool) -> io::Result<Vec<Pin>> {
        let mut pins = Vec::new();
        for entry in fs::read_dir(&self.directory)? {
            let path = entry?.path();
            let Ok(pin) = Self::read(&path, uid) else {
                continue;
            };
            if self.path(&pin.terminal) != path {
                continue;
            }
            #[cfg(target_os = "linux")]
            let old_boot = match pin
                .terminal
                .strip_prefix("tty:")
                .and_then(|terminal| terminal.split_once(':'))
            {
                Some((boot, _)) => {
                    super::terminal::linux_boot_id().ok_or(io::ErrorKind::InvalidData)? != boot
                }
                None => false,
            };
            #[cfg(not(target_os = "linux"))]
            let old_boot = false;
            if !old_boot && !pin.leader.ended() {
                pins.push(pin);
            } else if remove_stale {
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
        self.write_pin(
            &Pin {
                terminal: terminal.into(),
                leader,
                process,
                alias: alias.cloned(),
            },
            previous.is_some(),
        )
    }

    fn write_pin(&self, pin: &Pin, replace: bool) -> io::Result<()> {
        let path = self.path(&pin.terminal);
        let mut pending = tempfile::NamedTempFile::new_in(&self.directory)?;
        serde_json::to_writer(&mut pending, pin)?;
        pending.as_file().sync_all()?;
        if replace {
            pending.persist(path)?;
        } else {
            pending.persist_noclobber(path)?;
        }
        File::open(&self.directory)?.sync_all()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn live_leader() -> Leader {
        let pid = std::process::id();
        Leader(
            pid,
            process_stamp(pid, WindowPins::uid().unwrap()).unwrap().0,
        )
    }

    #[test]
    fn imports_runtime_pins_once_without_overwriting_a_saved_address() {
        let root = tempfile::tempdir().unwrap();
        let old = WindowPins {
            directory: root.path().join("runtime"),
            legacy: None,
        };
        let directory = root.path().join("data/claude-windows");
        let saved = WindowPins {
            directory: directory.clone(),
            legacy: None,
        };
        let upgraded = WindowPins {
            directory,
            legacy: Some(old.directory.clone()),
        };
        let leader = live_leader();
        let process = (leader.0, leader.1);
        let alias = Alias {
            target: "adapter-pane".into(),
            window: "adapter-window".into(),
            binding: "adapter-session".into(),
            process,
            verified_conversation: Some("conversation".into()),
        };
        old.prepare().unwrap();
        old.save("tty:native", leader, process, None).unwrap();
        old.save("tty:adapter", leader, process, Some(&alias))
            .unwrap();
        old.save("tty:already-saved", leader, process, None)
            .unwrap();
        saved.prepare().unwrap();
        saved
            .save("tty:already-saved", leader, process, Some(&alias))
            .unwrap();

        assert_eq!(upgraded.prepare().unwrap().len(), 3);
        assert_eq!(
            upgraded.load("tty:native", leader).unwrap(),
            Some((process, None))
        );
        for terminal in ["tty:adapter", "tty:already-saved"] {
            assert_eq!(
                upgraded.load(terminal, leader).unwrap(),
                Some((process, Some(alias.clone())))
            );
        }
        assert_eq!(
            old.load("tty:already-saved", leader).unwrap(),
            Some((process, None))
        );
        old.save("tty:later", leader, process, None).unwrap();
        assert_eq!(upgraded.prepare().unwrap().len(), 3);
        assert!(upgraded.load("tty:later", leader).unwrap().is_none());
    }

    #[test]
    fn a_reused_leader_pid_does_not_restore_a_runtime_pin() {
        let root = tempfile::tempdir().unwrap();
        let old = WindowPins {
            directory: root.path().join("runtime"),
            legacy: None,
        };
        let upgraded = WindowPins {
            directory: root.path().join("data"),
            legacy: Some(old.directory.clone()),
        };
        let current = live_leader();
        let previous = Leader(current.0, current.1.checked_add(1).unwrap());
        old.prepare().unwrap();
        old.save("tty:reused", previous, (previous.0, previous.1), None)
            .unwrap();
        ensure_private_directory(&upgraded.directory, WindowPins::uid().unwrap()).unwrap();
        upgraded
            .save("tty:reused", previous, (previous.0, previous.1), None)
            .unwrap();
        assert!(upgraded.prepare().unwrap().is_empty());
        assert!(!upgraded.path("tty:reused").exists());
        assert!(old.path("tty:reused").is_file());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_pin_from_a_previous_boot_cannot_claim_the_same_linux_process_stamp() {
        let root = tempfile::tempdir().unwrap();
        let pins = WindowPins {
            directory: root.path().join("pins"),
            legacy: None,
        };
        let leader = live_leader();
        let terminal = format!(
            "tty:00000000-0000-0000-0000-000000000000:1:{:x}:{:x}",
            leader.0, leader.1
        );
        pins.prepare().unwrap();
        pins.save(&terminal, leader, (leader.0, leader.1), None)
            .unwrap();
        assert!(pins.prepare().unwrap().is_empty());
    }
}
