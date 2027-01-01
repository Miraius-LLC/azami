//! Keep the published identity of a Claude terminal across Worker replacement.

use std::{
    collections::HashMap,
    fs::{self, File},
    io,
    num::NonZeroU64,
    path::{Path, PathBuf},
};

use azami_plugin::{
    claude_process::{process_stamp, worker_effective_uid},
    worker::EndedWindow,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use crate::hook_receipts::{ensure_private_directory, read_private_file};

/// Ended conversations to keep for a later Worker start. The Worker follows at most 512 at once.
const ENDED_CONVERSATIONS: usize = 128;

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

/// What the previous Worker published, split by whether each terminal is still open.
pub(super) struct Restored {
    pub(super) open: Vec<Pin>,
    /// The last ended adapter window of each conversation.
    pub(super) ended: HashMap<String, EndedWindow>,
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

    fn remove(path: &Path) -> io::Result<()> {
        match fs::remove_file(path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    /// Read the saved windows and drop the records that nothing can use again.
    ///
    /// An ended window stays until its conversation has a newer record, so that it can
    /// still be followed if the Worker restarts again first.
    pub(super) fn prepare(&self) -> io::Result<Restored> {
        let uid = Self::uid()?;
        fs::create_dir_all(self.0.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
        ensure_private_directory(&self.0, uid)?;
        let mut pins = Vec::new();
        let mut newest_open = HashMap::new();
        let mut ended = Vec::new();
        for entry in fs::read_dir(&self.0)? {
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
            let conversation = pin
                .alias
                .as_ref()
                .and_then(|alias| alias.verified_conversation.clone());
            let saved = fs::metadata(&path).and_then(|file| file.modified()).ok();
            if !old_boot && !pin.leader.ended() {
                if let Some(conversation) = conversation {
                    let newest = newest_open.entry(conversation).or_insert(saved);
                    *newest = saved.max(*newest);
                }
                pins.push(pin);
            } else if let Some((alias, conversation)) = pin.alias.zip(conversation) {
                let window = EndedWindow {
                    destination_alias: None,
                    pane_id: alias.target,
                    session_id: alias.binding,
                    window_id: alias.window,
                };
                ended.push((saved, conversation, window, path));
            } else {
                Self::remove(&path)?;
            }
        }
        ended.sort_by_key(|(saved, ..)| std::cmp::Reverse(*saved));
        let mut last = HashMap::new();
        for (saved, conversation, window, path) in ended {
            let replaced = newest_open
                .get(&conversation)
                .is_some_and(|open| *open > saved);
            let known = last.contains_key(&conversation);
            if replaced || known || last.len() >= ENDED_CONVERSATIONS {
                Self::remove(&path)?;
            }
            if !known && last.len() < ENDED_CONVERSATIONS {
                last.insert(conversation, window);
            }
        }
        Ok(Restored {
            open: pins,
            ended: last,
        })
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
    fn reads_a_pin_copied_unchanged_to_the_data_directory() {
        use std::os::unix::fs::PermissionsExt as _;

        let root = tempfile::tempdir().unwrap();
        let old = WindowPins(root.path().join("runtime"));
        let saved = WindowPins(root.path().join("data/claude-windows"));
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
        fs::create_dir_all(saved.0.parent().unwrap()).unwrap();
        ensure_private_directory(&saved.0, WindowPins::uid().unwrap()).unwrap();
        assert_eq!(
            fs::metadata(&saved.0).unwrap().permissions().mode() & 0o777,
            0o700
        );
        for (terminal, alias) in [("tty:native", None), ("tty:adapter", Some(alias))] {
            let source = old.path(terminal);
            let destination = saved.0.join(source.file_name().unwrap());
            fs::copy(&source, &destination).unwrap();
            assert_eq!(fs::read(source).unwrap(), fs::read(&destination).unwrap());
            assert_eq!(
                fs::metadata(destination).unwrap().permissions().mode() & 0o777,
                0o600
            );
            assert_eq!(
                saved.load(terminal, leader).unwrap(),
                Some((process, alias))
            );
        }
        assert_eq!(saved.prepare().unwrap().open.len(), 2);
    }

    #[test]
    fn removes_a_pin_for_a_reused_leader_pid() {
        let root = tempfile::tempdir().unwrap();
        let pins = WindowPins(root.path().join("data"));
        let current = live_leader();
        let previous = Leader(current.0, current.1.checked_add(1).unwrap());
        pins.prepare().unwrap();
        pins.save("tty:reused", previous, (previous.0, previous.1), None)
            .unwrap();
        assert!(pins.prepare().unwrap().open.is_empty());
        assert!(!pins.path("tty:reused").exists());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_pin_from_a_previous_boot_cannot_claim_the_same_linux_process_stamp() {
        let root = tempfile::tempdir().unwrap();
        let pins = WindowPins(root.path().join("pins"));
        let leader = live_leader();
        let terminal = format!(
            "tty:00000000-0000-0000-0000-000000000000:1:{:x}:{:x}",
            leader.0, leader.1
        );
        pins.prepare().unwrap();
        pins.save(&terminal, leader, (leader.0, leader.1), None)
            .unwrap();
        assert!(pins.prepare().unwrap().open.is_empty());
    }

    #[test]
    fn an_ended_terminal_returns_only_its_last_adapter_window() {
        let root = tempfile::tempdir().unwrap();
        let pins = WindowPins(root.path().join("pins"));
        let live = live_leader();
        let ended = Leader(live.0, live.1.checked_add(1).unwrap());
        let alias = |pane: &str, conversation: Option<&str>| Alias {
            target: pane.into(),
            window: format!("window-{pane}"),
            binding: "adapter-session".into(),
            process: (ended.0, ended.1),
            verified_conversation: conversation.map(str::to_owned),
        };
        pins.prepare().unwrap();
        for (age, terminal, leader, alias) in [
            (30, "tty:first", ended, Some(alias("first", Some("one")))),
            (10, "tty:last", ended, Some(alias("last", Some("one")))),
            (20, "tty:open", live, Some(alias("open", Some("one")))),
            (0, "tty:old-format", ended, Some(alias("old", None))),
            (0, "tty:native", ended, None),
        ] {
            pins.save(terminal, leader, (leader.0, leader.1), alias.as_ref())
                .unwrap();
            let saved = std::time::SystemTime::now() - std::time::Duration::from_secs(age);
            File::open(pins.path(terminal))
                .unwrap()
                .set_modified(saved)
                .unwrap();
        }

        pins.prepare().unwrap();
        assert!(
            !pins.path("tty:first").exists(),
            "a later window replaced it"
        );
        // Nothing reopened the conversation, so a second restart can still follow it.
        fs::remove_file(pins.path("tty:open")).unwrap();
        let restored = pins.prepare().unwrap();
        assert!(restored.open.is_empty());
        assert_eq!(
            restored.ended,
            HashMap::from([(
                "one".to_owned(),
                EndedWindow {
                    destination_alias: None,
                    pane_id: "last".into(),
                    session_id: "adapter-session".into(),
                    window_id: "window-last".into(),
                },
            )])
        );
        pins.save(
            "tty:reopened",
            live,
            (live.0, live.1),
            Some(&alias("reopened", Some("one"))),
        )
        .unwrap();
        assert_eq!(pins.prepare().unwrap().ended.len(), 1);
        assert!(pins.prepare().unwrap().ended.is_empty());
    }
}
