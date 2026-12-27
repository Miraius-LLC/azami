//! Apply the placement requested by a managed Codex launcher to verified seats.

use std::{
    ffi::OsString,
    fs,
    io::{self, Write as _},
    os::unix::fs::MetadataExt as _,
    path::{Path, PathBuf},
    sync::OnceLock,
};

use azami_client::formation_entry::FormationEntryActor;
use azami_plugin::{
    claude_process::{parent_process, process_arguments, process_stamp},
    worker::NativeSocket,
};

const OPTION: &str = "--azami-launch-selection=";
const PIN: &str = "placement.json";
const GUARDIAN: &str = "--azami-codex-guardian";

/// Put a requested placement on the private launcher invocation, ahead of Codex arguments.
pub fn launch_selection(team: String, member: Option<String>) -> OsString {
    format!("{OPTION}{}", serde_json::json!([team, member])).into()
}

/// Distinguish launcher selection metadata from arguments intended for Codex.
pub fn is_launch_selection(value: &std::ffi::OsStr) -> bool {
    value.as_encoded_bytes().starts_with(OPTION.as_bytes())
}

/// The requested scope of one live Codex launch, with its first verified seat.
pub struct LaunchSelection {
    directory: PathBuf,
    pub team: String,
    pub member: Option<String>,
}

impl LaunchSelection {
    fn from_guardian(parent: u32, child: u32) -> io::Result<Option<Self>> {
        let Some(args) = process_arguments(parent) else {
            return Ok(None);
        };
        if args.get(1).is_none_or(|arg| arg != GUARDIAN) {
            return Ok(None);
        }
        let Some(encoded) = args
            .get(4)
            .and_then(|argument| argument.to_str())
            .and_then(|argument| argument.strip_prefix(OPTION))
        else {
            return Ok(None);
        };
        let directory = PathBuf::from(&args[2]);
        let address = format!("unix://{}", directory.join("app.sock").display());
        let child_args = process_arguments(child).ok_or(io::ErrorKind::NotFound)?;
        let matches = match child_args.as_slice() {
            [_, mode, listen, endpoint, ..] if mode == "app-server" => {
                listen == "--listen" && endpoint == address.as_str()
            }
            [_, mode, endpoint, ..] if mode == "--remote" => endpoint == address.as_str(),
            _ => false,
        };
        let uid = rustix::process::geteuid().as_raw();
        if !matches
            || !fs::symlink_metadata(&directory).is_ok_and(|info| {
                info.is_dir() && info.uid() == uid && info.mode() & 0o777 == 0o700
            })
        {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let (team, member) = serde_json::from_str(encoded)?;
        Ok(Some(Self {
            directory,
            team,
            member,
        }))
    }

    /// Resolve placement metadata only through the caller's live launch ancestry.
    pub fn current_caller() -> io::Result<Option<&'static Self>> {
        static SELECTION: OnceLock<Result<Option<LaunchSelection>, io::ErrorKind>> =
            OnceLock::new();
        SELECTION
            .get_or_init(|| Self::for_caller(std::process::id()).map_err(|error| error.kind()))
            .as_ref()
            .map(Option::as_ref)
            .map_err(|kind| (*kind).into())
    }

    fn for_caller(mut caller: u32) -> io::Result<Option<Self>> {
        for _ in 0..12 {
            let Some(parent) = parent_process(caller) else {
                break;
            };
            if let Some(selection) = Self::from_guardian(parent, caller)? {
                return Ok(Some(selection));
            }
            caller = parent;
        }
        Ok(None)
    }

    pub(crate) fn for_socket(socket: &NativeSocket) -> io::Result<Option<Self>> {
        let Some(parent) = parent_process(socket.process_id) else {
            return Err(io::ErrorKind::NotFound.into());
        };
        let scope = Self::from_guardian(parent, socket.process_id)?;
        if scope.as_ref().is_some_and(|scope| {
            socket.path != scope.directory.join("app.sock")
                || process_stamp(socket.process_id, rustix::process::geteuid().as_raw())
                    != Some((socket.process_generation, parent))
        }) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(scope)
    }

    pub(crate) fn matches(&self, team: &str, member: &str) -> bool {
        self.team == team
            && self
                .member
                .as_deref()
                .is_none_or(|selected| selected == member)
    }

    /// Pin only a seat that the Server verified for this window and conversation.
    pub fn confirm(&self, actor: &FormationEntryActor) -> io::Result<()> {
        if actor.placement_event_id.is_empty() || !self.matches(&actor.team_id, &actor.member_id) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let seat = (&actor.member_id, &actor.placement_event_id);
        let path = self.directory.join(PIN);
        if !path.exists() {
            let mut file = tempfile::NamedTempFile::new_in(&self.directory)?;
            file.write_all(&serde_json::to_vec(&seat)?)?;
            if let Err(error) = file.persist_noclobber(&path)
                && error.error.kind() != io::ErrorKind::AlreadyExists
            {
                return Err(error.error);
            }
        }
        let bytes = fs::read(path)?;
        let previous = serde_json::from_slice::<(String, String)>(&bytes)?;
        if (&previous.0, &previous.1) != seat {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(())
    }
}

/// Forget the placement only when its launch owner reaps the listener.
pub fn remove_pin(directory: &Path) {
    let _ = fs::remove_file(directory.join(PIN));
}

/// Confirm the selected placement before the Worker tries to submit any input.
pub(crate) async fn permits_offer(
    socket: &NativeSocket,
    worker: &azami_client::ConnectedWorker,
    offer: &azami_client::Delivery,
) -> bool {
    let placement = match LaunchSelection::for_socket(socket) {
        Ok(Some(placement)) => placement,
        Ok(None) => return true,
        Err(_) => return false,
    };
    if !placement.matches(&offer.run_id, &offer.member_id) {
        return false;
    }
    worker
        .native_placement(&offer.run_id, &offer.pane_id, &offer.expected_session_id)
        .await
        .is_ok_and(|actor| actor.member_id == offer.member_id && placement.confirm(&actor).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_launch_keeps_its_first_verified_placement() {
        let directory = tempfile::tempdir().unwrap();
        let selection = LaunchSelection {
            directory: directory.path().to_owned(),
            team: "run:test".into(),
            member: Some("reviewer".into()),
        };
        let mut actor = FormationEntryActor {
            team_id: selection.team.clone(),
            member_id: "other".into(),
            placement_event_id: "event:first".into(),
            ..Default::default()
        };
        assert!(selection.confirm(&actor).is_err());
        actor.member_id = "reviewer".into();
        selection.confirm(&actor).unwrap();
        selection.confirm(&actor).unwrap();
        actor.placement_event_id = "event:replacement".into();
        assert!(selection.confirm(&actor).is_err());
    }
}
