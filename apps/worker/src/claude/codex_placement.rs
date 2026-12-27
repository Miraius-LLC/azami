//! Apply the placement requested by a managed Codex launcher to verified seats.

use std::{
    ffi::{OsStr, OsString},
    fs,
    io::{self, Write as _},
    path::{Path, PathBuf},
    sync::OnceLock,
};

use azami_client::formation_entry::FormationEntryActor;
use azami_plugin::{unix_process::MANAGED_RESUME_ARGUMENT, worker::NativeSocket};

use crate::delivery::DirectWindowError as Refusal;

use super::native_codex;

const OPTION: &str = "--azami-launch-selection=";
const PIN: &str = "placement.json";
const TEMP_PREFIX: &str = "placement.tmp-";

/// Put a requested placement on the private launcher invocation, ahead of Codex arguments.
pub fn launch_selection(team: String, member: Option<String>) -> OsString {
    format!("{OPTION}{}", serde_json::json!([team, member])).into()
}

/// Distinguish launcher selection metadata from arguments intended for Codex.
pub fn is_launch_selection(value: &OsStr) -> bool {
    value.as_encoded_bytes().starts_with(OPTION.as_bytes())
}

/// The requested scope of one live Codex launch, with its first verified seat.
pub struct LaunchSelection {
    pub(super) directory: PathBuf,
    pub team: String,
    pub member: Option<String>,
}

impl LaunchSelection {
    pub(super) fn from_guardian(args: &[OsString]) -> io::Result<Option<Self>> {
        let [_, marker, directory, _, resume, selection, ..] = args else {
            return Ok(None);
        };
        if marker != "--azami-codex-guardian"
            || !resume
                .as_encoded_bytes()
                .starts_with(MANAGED_RESUME_ARGUMENT.as_bytes())
        {
            return Ok(None);
        }
        Self::from_record(Path::new(directory), Some(selection))
    }

    pub(super) fn from_record(
        directory: &Path,
        selection: Option<&OsStr>,
    ) -> io::Result<Option<Self>> {
        let Some(selection) = selection
            .and_then(OsStr::to_str)
            .and_then(|arg| arg.strip_prefix(OPTION))
        else {
            return Ok(None);
        };
        let (team, member) = serde_json::from_str(selection)?;
        Ok(Some(Self {
            directory: directory.to_owned(),
            team,
            member,
        }))
    }

    /// Resolve placement metadata only through the caller's live launch ancestry.
    pub fn current_caller() -> io::Result<Option<&'static Self>> {
        static SELECTION: OnceLock<Result<Option<LaunchSelection>, io::ErrorKind>> =
            OnceLock::new();
        SELECTION
            .get_or_init(|| native_codex::caller_selection().map_err(|error| error.kind()))
            .as_ref()
            .map(Option::as_ref)
            .map_err(|kind| (*kind).into())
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
            let mut file = tempfile::Builder::new()
                .prefix(TEMP_PREFIX)
                .tempfile_in(&self.directory)?;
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
    for file in fs::read_dir(directory).into_iter().flatten().flatten() {
        if file
            .file_name()
            .as_encoded_bytes()
            .starts_with(TEMP_PREFIX.as_bytes())
        {
            let _ = fs::remove_file(file.path());
        }
    }
}

/// Confirm the selected placement before the Worker tries to submit any input.
pub(crate) async fn permits_offer(
    socket: &NativeSocket,
    worker: &azami_client::ConnectedWorker,
    offer: &azami_client::Delivery,
) -> Result<(), Refusal> {
    let Some(placement) =
        native_codex::socket_selection(socket).map_err(|_| Refusal::Unavailable)?
    else {
        return Ok(());
    };
    if !placement.matches(&offer.run_id, &offer.member_id) {
        return Err(Refusal::Changed);
    }
    let actor = worker
        .native_placement(&offer.run_id, &offer.pane_id, &offer.expected_session_id)
        .await
        .map_err(|_| Refusal::Unavailable)?
        .filter(|actor| actor.member_id == offer.member_id)
        .ok_or(Refusal::Changed)?;
    placement.confirm(&actor).map_err(|error| {
        if error.kind() == io::ErrorKind::PermissionDenied {
            Refusal::Changed
        } else {
            Refusal::Unavailable
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removing_a_pin_cleans_up_an_interrupted_write() {
        let directory = tempfile::tempdir().unwrap();
        let orphan = tempfile::Builder::new()
            .prefix(TEMP_PREFIX)
            .tempfile_in(directory.path())
            .unwrap()
            .keep()
            .unwrap()
            .1;
        let unrelated = directory.path().join("keep");
        fs::write(&unrelated, "").unwrap();
        remove_pin(directory.path());
        assert!(!orphan.exists());
        assert!(unrelated.exists());
    }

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
