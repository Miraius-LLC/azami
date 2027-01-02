//! Remember which process held each published conversation, across Worker restarts.

use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    sync::Mutex,
};

use azami_formation::PlainClaudeSession;
use azami_plugin::{
    claude_process::worker_effective_uid,
    unix_process::LaunchState,
    worker::{EndedWindow, RecordedProcess, RecordedWindow, WindowOccupant},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use crate::claude::recorded_leader;
use crate::hook_receipts::{ensure_private_directory, read_private_file};

/// Terminals to remember before the unused ones are removed.
const MAX_RECORDS: usize = 512;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
struct Record {
    /// The operating system's name for the terminal, which includes its session leader.
    terminal: String,
    occupant: WindowOccupant,
    /// Claude Code's own conversation ID, which every source of its windows shares.
    conversation: Option<String>,
}

/// What each terminal's foreground has shown, whichever agent ran there.
#[derive(Default)]
pub(crate) struct WindowRecords {
    directory: Option<PathBuf>,
    known: Mutex<Option<HashMap<String, Record>>>,
}

impl WindowRecords {
    pub(crate) fn new(directory: PathBuf) -> Self {
        Self {
            directory: Some(directory),
            known: Mutex::default(),
        }
    }

    fn path(directory: &Path, terminal: &str) -> PathBuf {
        directory.join(hex::encode(Sha256::digest(terminal)))
    }

    fn read(directory: &Path, uid: u32) -> io::Result<HashMap<String, Record>> {
        let entries = match fs::read_dir(directory) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(HashMap::new()),
            entries => entries?,
        };
        let mut records = HashMap::new();
        for entry in entries {
            let path = entry?.path();
            // A record this Worker cannot read says nothing about its window.
            let Ok(record) = read_private_file(&path, uid, 64 * 1024).and_then(|bytes| {
                serde_json::from_slice::<Record>(&bytes).map_err(io::Error::other)
            }) else {
                continue;
            };
            if Self::path(directory, &record.terminal) == path {
                records.insert(record.terminal.clone(), record);
            }
        }
        Ok(records)
    }

    fn with_known<T>(
        &self,
        read: impl FnOnce(&mut HashMap<String, Record>, u32) -> T,
    ) -> Option<T> {
        let uid = worker_effective_uid()?;
        let mut known = self.known.lock().expect("window records");
        let records = known.get_or_insert_with(|| {
            self.directory
                .as_deref()
                .map(|directory| Self::read(directory, uid))
                .transpose()
                .unwrap_or_else(|error| {
                    store_error(&error);
                    None
                })
                .unwrap_or_default()
        });
        Some(read(records, uid))
    }

    /// Save what this terminal's foreground has shown, and the agent's own conversation ID.
    pub(crate) fn save(
        &self,
        terminal: &str,
        occupant: &WindowOccupant,
        conversation: Option<&str>,
    ) {
        let Some(directory) = self.directory.as_deref() else {
            return;
        };
        let mut record = Record {
            terminal: terminal.into(),
            occupant: occupant.clone(),
            conversation: conversation.map(str::to_owned),
        };
        self.with_known(|records, uid| {
            if let Some(saved) = records.get(terminal) {
                // A brief fallback view reports the same conversation without its own ID.
                if record.conversation.is_none()
                    && saved.occupant.process == occupant.process
                    && saved.occupant.conversation.session_id == occupant.conversation.session_id
                {
                    record.conversation.clone_from(&saved.conversation);
                }
                if *saved == record {
                    return;
                }
            }
            match Self::write(directory, &record, uid) {
                Ok(()) => {
                    records.insert(terminal.into(), record);
                }
                // The next observation tries again.
                Err(error) => store_error(&error),
            }
        });
    }

    fn write(directory: &Path, record: &Record, uid: u32) -> io::Result<()> {
        fs::create_dir_all(directory.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
        ensure_private_directory(directory, uid)?;
        let mut pending = tempfile::NamedTempFile::new_in(directory)?;
        serde_json::to_writer(&mut pending, record)?;
        // These records matter most after a power loss.
        pending.as_file().sync_all()?;
        pending.persist(Self::path(directory, &record.terminal))?;
        Ok(())
    }

    /// The agents last recorded in terminals that are still open.
    pub(crate) fn occupants(&self) -> HashMap<String, WindowOccupant> {
        self.with_known(|records, uid| {
            records
                .values()
                .filter(|record| {
                    recorded_leader(&record.terminal, uid)
                        .is_some_and(|(_, state)| state == LaunchState::Alive)
                })
                .map(|record| (record.terminal.clone(), record.occupant.clone()))
                .collect()
        })
        .unwrap_or_default()
    }

    /// Forget the oldest ended terminals without a seat once there are too many records.
    fn prune(&self, records: &mut HashMap<String, Record>, seats: &[RecordedWindow], uid: u32) {
        let Some(directory) = self.directory.as_deref() else {
            return;
        };
        let excess = records.len().saturating_sub(MAX_RECORDS);
        if excess == 0 {
            return;
        }
        let mut unused: Vec<_> = records
            .values()
            .filter(|record| {
                !seats.iter().any(|seat| {
                    [&record.occupant.conversation.window_id, &record.terminal]
                        .contains(&&seat.window.window_id)
                }) && recorded_leader(&record.terminal, uid)
                    .is_some_and(|(_, state)| state == LaunchState::Ended)
            })
            .map(|record| {
                let path = Self::path(directory, &record.terminal);
                let saved = fs::metadata(&path).and_then(|file| file.modified()).ok();
                (saved, path, record.terminal.clone())
            })
            .collect();
        unused.sort_unstable();
        for (_, path, terminal) in unused.into_iter().take(excess) {
            if let Err(error) = fs::remove_file(path) {
                store_error(&error);
            }
            records.remove(&terminal);
        }
    }

    /// State what is known about the window of each seat that the Server holds.
    pub(crate) fn identify(&self, seats: Vec<RecordedWindow>) -> Vec<RecordedWindow> {
        self.with_known(|records, uid| {
            self.prune(records, &seats, uid);
            seats
                .into_iter()
                .map(|seat| Self::identify_one(records, seat.window, uid))
                .collect()
        })
        .unwrap_or_default()
    }

    fn identify_one(
        records: &HashMap<String, Record>,
        window: EndedWindow,
        uid: u32,
    ) -> RecordedWindow {
        let same_window: Vec<_> = records
            .values()
            .filter(|record| {
                record.occupant.conversation.window_id == window.window_id
                    || record.terminal == window.window_id
            })
            .collect();
        let held = same_window.iter().find(|record| {
            let held = &record.occupant.conversation;
            held.session_id == window.session_id && held.pane_id == window.pane_id
        });
        let plain = PlainClaudeSession::parse(&window.session_id);
        let conversation = held
            .and_then(|record| record.conversation.clone())
            .or_else(|| Some(plain.as_ref()?.conversation.to_owned()));
        // A terminal window names its own leader. Others need a record of their terminal.
        let leaders: Vec<_> = if window.window_id.starts_with("tty:") {
            vec![recorded_leader(&window.window_id, uid)]
        } else {
            same_window
                .iter()
                .map(|record| recorded_leader(&record.terminal, uid))
                .collect()
        };
        let ended =
            |leader: &Option<(_, LaunchState)>| matches!(leader, Some((_, LaunchState::Ended)));
        let process = if !leaders.is_empty() && leaders.iter().all(ended) {
            RecordedProcess::Ended
        } else if let Some(record) = held {
            RecordedProcess::Started(record.occupant.process)
        } else if let Some(plain) = plain {
            RecordedProcess::Started((plain.pid.get(), plain.start))
        } else if let [Some((shell, LaunchState::Alive))] = leaders.as_slice()
            && window.window_id.starts_with("tty:")
        {
            // Only the shell that hosts the agent is known, so its exit decides.
            RecordedProcess::Started(*shell)
        } else {
            RecordedProcess::Unknown
        };
        RecordedWindow {
            window,
            process,
            conversation,
        }
    }
}

fn store_error(error: &io::Error) {
    crate::diagnostics::emit(
        crate::diagnostics::Priority::Cause,
        format_args!("Window records are unavailable: {}", error.kind()),
    );
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU64;

    use super::*;
    use azami_plugin::claude_process::process_stamp;

    fn launch(pid: u32) -> (u32, NonZeroU64) {
        let uid = worker_effective_uid().unwrap();
        (pid, process_stamp(pid, uid).unwrap().0)
    }

    fn own_launch() -> (u32, NonZeroU64) {
        launch(std::process::id())
    }

    /// Name a terminal as the operating system does, led by the given launch.
    fn terminal(device: u32, (pid, start): (u32, NonZeroU64)) -> String {
        #[cfg(target_os = "linux")]
        let boot = crate::claude::linux_boot_id().unwrap();
        #[cfg(target_os = "macos")]
        let boot = "";
        format!("tty:{boot}:{device:x}:{pid:x}:{start:x}")
    }

    fn open_terminal(device: u32) -> String {
        terminal(device, own_launch())
    }

    fn ended_terminal(device: u32) -> String {
        let (pid, start) = own_launch();
        terminal(device, (pid, start.checked_add(1).unwrap()))
    }

    fn address(name: &str) -> EndedWindow {
        EndedWindow {
            destination_alias: None,
            pane_id: format!("pane-{name}"),
            session_id: format!("session-{name}"),
            window_id: format!("window-{name}"),
        }
    }

    fn occupant(process: (u32, NonZeroU64), conversation: &EndedWindow) -> WindowOccupant {
        WindowOccupant::new(process, conversation.clone())
    }

    fn seat(name: &str) -> RecordedWindow {
        RecordedWindow {
            window: address(name),
            process: RecordedProcess::Unknown,
            conversation: None,
        }
    }

    fn identified(records: &WindowRecords, names: &[&str]) -> Vec<RecordedProcess> {
        let seats = names.iter().map(|name| seat(name)).collect();
        let identified = records.identify(seats);
        identified.iter().map(|seat| seat.process).collect()
    }

    #[test]
    fn a_later_worker_learns_what_held_each_adapter_window() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("data/window-records");
        let process = own_launch();
        let records = WindowRecords::new(directory.clone());
        records.save(
            &open_terminal(1),
            &occupant(process, &address("open")),
            None,
        );
        records.save(
            &ended_terminal(2),
            &occupant(process, &address("ended")),
            Some("one"),
        );

        // Reading again shows that the first restart did not use the records up.
        for _ in 0..2 {
            let later = WindowRecords::new(directory.clone());
            assert_eq!(
                identified(&later, &["open", "ended", "never-seen"]),
                [
                    RecordedProcess::Started(process),
                    RecordedProcess::Ended,
                    RecordedProcess::Unknown,
                ]
            );
            let conversations: Vec<_> = later
                .identify(vec![seat("open"), seat("ended")])
                .into_iter()
                .map(|seat| seat.conversation)
                .collect();
            assert_eq!(conversations, [None, Some("one".to_owned())]);
            let open: Vec<_> = later.occupants().into_keys().collect();
            assert_eq!(open, [open_terminal(1)]);
        }
    }

    #[test]
    fn another_conversation_in_an_open_window_proves_nothing_about_the_seat() {
        let root = tempfile::tempdir().unwrap();
        let records = WindowRecords::new(root.path().join("window-records"));
        let mut next = address("one");
        next.session_id = "session-two".into();
        records.save(&open_terminal(1), &occupant(own_launch(), &next), None);
        assert_eq!(identified(&records, &["one"]), [RecordedProcess::Unknown]);

        // Once the terminal is gone, no conversation can still be there.
        let root = tempfile::tempdir().unwrap();
        let records = WindowRecords::new(root.path().join("window-records"));
        records.save(&ended_terminal(1), &occupant(own_launch(), &next), None);
        assert_eq!(identified(&records, &["one"]), [RecordedProcess::Ended]);
    }

    /// Observe one conversation in a terminal, save it, and return what had ended there.
    fn observe(
        records: &WindowRecords,
        terminal: &str,
        process: (u32, NonZeroU64),
        name: &str,
    ) -> Vec<(String, bool)> {
        let mut occupants = records.occupants();
        let ended = azami_plugin::worker::replaced_conversations(
            &mut occupants,
            terminal.into(),
            process,
            address(name),
            (true, |_: &str, _: &str| false),
            worker_effective_uid().unwrap(),
        );
        records.save(terminal, &occupants[terminal], None);
        let named = |old: azami_plugin::worker::ReplacedConversation| {
            (old.window.session_id, old.launch_ended)
        };
        ended.into_iter().map(named).collect()
    }

    #[test]
    fn a_later_worker_still_knows_that_an_agent_was_opened_inside_another() {
        let root = tempfile::tempdir().unwrap();
        let worker = || WindowRecords::new(root.path().join("window-records"));
        let mut outer = std::process::Command::new("/bin/sleep")
            .arg("60")
            .spawn()
            .unwrap();
        let (outer_process, inner_process) = (launch(outer.id()), own_launch());
        let terminal = open_terminal(1);
        assert!(observe(&worker(), &terminal, outer_process, "outer").is_empty());
        let nested = observe(&worker(), &terminal, inner_process, "inner");
        let held = identified(&worker(), &["outer", "inner"]);

        // The outer agent ends while no Worker runs.
        outer.kill().unwrap();
        outer.wait().unwrap();
        let after = observe(&worker(), &terminal, inner_process, "inner");
        assert!(
            nested.is_empty() && after.is_empty(),
            "{nested:?} {after:?}"
        );
        assert_eq!(
            held,
            [
                RecordedProcess::Started(outer_process),
                RecordedProcess::Unknown,
            ]
        );
    }

    #[test]
    fn a_later_worker_still_knows_every_conversation_that_ended_in_a_terminal() {
        let root = tempfile::tempdir().unwrap();
        let worker = || WindowRecords::new(root.path().join("window-records"));
        let terminal = open_terminal(1);
        let (pid, start) = own_launch();
        let ended = (pid, start.checked_add(1).unwrap());
        let old = |name: &str, launch_ended| (format!("session-{name}"), launch_ended);
        assert!(observe(&worker(), &terminal, ended, "first").is_empty());
        for _ in 0..2 {
            assert_eq!(
                observe(&worker(), &terminal, own_launch(), "second"),
                [old("first", true)]
            );
        }
        // The running agent changed its conversation, so its own launch goes on.
        for _ in 0..2 {
            assert_eq!(
                observe(&worker(), &terminal, own_launch(), "third"),
                [old("first", true), old("second", false)]
            );
        }
        assert_eq!(
            identified(&worker(), &["second", "third"]),
            [
                RecordedProcess::Unknown,
                RecordedProcess::Started(own_launch()),
            ]
        );
    }

    #[test]
    fn a_seat_keeps_its_record_however_old_it_is() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("window-records");
        let records = WindowRecords::new(directory.clone());
        let process = own_launch();
        records.save(
            &ended_terminal(0),
            &occupant(process, &address("seated")),
            None,
        );
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
        fs::File::open(WindowRecords::path(&directory, &ended_terminal(0)))
            .unwrap()
            .set_modified(old)
            .unwrap();
        for device in 1..=8 {
            let name = format!("unused-{device}");
            records.save(
                &ended_terminal(device),
                &occupant(process, &address(&name)),
                None,
            );
        }
        for device in 9..=u32::try_from(MAX_RECORDS).unwrap() + 8 {
            let name = format!("open-{device}");
            records.save(
                &open_terminal(device),
                &occupant(process, &address(&name)),
                None,
            );
        }
        let count = || fs::read_dir(&directory).unwrap().count();
        let saved = MAX_RECORDS + 9;
        assert_eq!(count(), saved);

        let worker = WindowRecords::new(directory.clone());
        assert_eq!(identified(&worker, &["seated"]), [RecordedProcess::Ended]);
        assert_eq!(count(), MAX_RECORDS + 1);
        let restarted = WindowRecords::new(directory.clone());
        assert_eq!(
            identified(&restarted, &["seated"]),
            [RecordedProcess::Ended]
        );
    }

    #[test]
    fn a_brief_fallback_view_keeps_the_known_conversation_id() {
        let root = tempfile::tempdir().unwrap();
        let records = WindowRecords::new(root.path().join("window-records"));
        let (terminal, process) = (open_terminal(1), own_launch());
        let conversation = || records.identify(vec![seat("one")])[0].conversation.clone();
        records.save(
            &terminal,
            &occupant(process, &address("one")),
            Some("known"),
        );
        records.save(&terminal, &occupant(process, &address("one")), None);
        assert_eq!(conversation().as_deref(), Some("known"));

        // Another conversation in the same process has its own ID.
        let mut next = address("one");
        next.session_id = "session-two".into();
        records.save(&terminal, &occupant(process, &next), None);
        let mut two = seat("one");
        two.window = next;
        assert_eq!(records.identify(vec![two])[0].conversation, None);
    }

    #[test]
    fn a_failed_write_is_tried_again() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("window-records");
        fs::write(&directory, "not a directory").unwrap();
        let records = WindowRecords::new(directory.clone());
        let save = || {
            records.save(
                &open_terminal(1),
                &occupant(own_launch(), &address("one")),
                None,
            )
        };
        save();
        fs::remove_file(&directory).unwrap();
        save();
        let later = WindowRecords::new(directory);
        assert_eq!(
            identified(&later, &["one"]),
            [RecordedProcess::Started(own_launch())]
        );
    }

    #[test]
    fn a_machine_without_seats_still_forgets_ended_terminals() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("window-records");
        let records = WindowRecords::new(directory.clone());
        for device in 0..=u32::try_from(MAX_RECORDS).unwrap() {
            let name = format!("unused-{device}");
            records.save(
                &ended_terminal(device),
                &occupant(own_launch(), &address(&name)),
                None,
            );
        }
        assert!(identified(&records, &[]).is_empty());
        assert_eq!(fs::read_dir(&directory).unwrap().count(), MAX_RECORDS);
    }
}
