use std::{
    fs::{self, File},
    io::{self, Read},
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
};

#[cfg(test)]
use std::{fs::DirBuilder, io::Write, os::unix::fs::DirBuilderExt};

use azami_formation::FormationDefinition;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::Placement;

const MAX_RECORD: u64 = 256 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Operator {
    pub origin: String,
    pub id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Intent {
    pub formation: FormationDefinition,
    pub name: String,
    pub seats: Vec<Placement>,
}

#[derive(Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Pending {
    pub operator: Operator,
    pub team_id: String,
    pub command_id: String,
    pub intent: Intent,
}

impl Pending {
    #[cfg(test)]
    pub fn new(operator: Operator, command_id: String, intent: Intent) -> Self {
        Self {
            operator,
            team_id: azami_client::start_run_id(&command_id),
            command_id,
            intent,
        }
    }

    fn valid(&self) -> bool {
        !self.operator.id.is_empty()
            && !self.command_id.is_empty()
            && self.team_id == azami_client::start_run_id(&self.command_id)
            && self.intent.complete()
            && azami_config::CredentialTarget::new(
                &self.operator.origin,
                azami_config::CredentialScope::Client,
            )
            .is_ok_and(|target| {
                target.origin().origin().ascii_serialization() == self.operator.origin
            })
    }
}

#[derive(Debug, Error)]
pub(super) enum Error {
    #[error("the pending create directory or record is not private")]
    Private,
    #[cfg(test)]
    #[error("there is already a pending create")]
    Occupied,
    #[error("the pending create cannot be saved or read completely")]
    Unreadable,
    #[error("the pending create contains credential material")]
    ContainsSecret,
    #[error("the pending create storage operation failed")]
    Io(#[from] io::Error),
}

pub(super) struct Slot(pub PathBuf);

#[cfg(test)]
pub(super) fn screened_record(value: &impl Serialize) -> Result<serde_json::Value, Error> {
    let record = serde_json::to_value(value).map_err(|_| Error::Unreadable)?;
    check_record(&record)?;
    Ok(record)
}

fn check_record(record: &serde_json::Value) -> Result<(), Error> {
    if azami_storage::contains_ledger_secret(record) {
        return Err(Error::ContainsSecret);
    }
    Ok(())
}

impl Slot {
    pub fn load(&self) -> Result<Option<Pending>, Error> {
        if !self.directory()? {
            return Ok(None);
        }
        let result = rustix::fs::open(
            self.path(),
            rustix::fs::OFlags::RDONLY
                | rustix::fs::OFlags::NOFOLLOW
                | rustix::fs::OFlags::NONBLOCK,
            rustix::fs::Mode::empty(),
        )
        .map(File::from)
        .map_err(io::Error::from);
        let file = match result {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let metadata = file.metadata()?;
        if !metadata.is_file() || !private(&metadata) {
            return Err(Error::Private);
        }
        let mut bytes = Vec::new();
        file.take(MAX_RECORD + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_RECORD {
            return Err(Error::Unreadable);
        }
        let record = serde_json::from_slice(&bytes).map_err(|_| Error::Unreadable)?;
        check_record(&record)?;
        let pending: Pending = serde_json::from_value(record).map_err(|_| Error::Unreadable)?;
        if !pending.valid() {
            return Err(Error::Unreadable);
        }
        Ok(Some(pending))
    }

    #[cfg(test)]
    pub fn save(&self, pending: &Pending) -> Result<(), Error> {
        if !pending.valid() {
            return Err(Error::Unreadable);
        }
        let bytes =
            serde_json::to_vec(&screened_record(pending)?).map_err(|_| Error::Unreadable)?;
        if bytes.len() as u64 > MAX_RECORD {
            return Err(Error::Unreadable);
        }
        if !self.directory()? {
            match DirBuilder::new()
                .mode(0o700)
                .recursive(true)
                .create(&self.0)
            {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error.into()),
            }
        }
        if !self.directory()? {
            return Err(Error::Private);
        }
        let mut temporary = tempfile::NamedTempFile::new_in(&self.0)?;
        temporary.write_all(&bytes)?;
        temporary.as_file().sync_all()?;
        temporary.persist_noclobber(self.path()).map_err(|error| {
            if error.error.kind() == io::ErrorKind::AlreadyExists {
                Error::Occupied
            } else {
                Error::Io(error.error)
            }
        })?;
        File::open(&self.0)?.sync_all()?;
        // The first save also has to make the directory entry durable.
        if let Some(parent) = self.0.parent() {
            File::open(parent)?.sync_all()?;
            if let Some(state) = parent.parent() {
                File::open(state)?.sync_all()?;
            }
        }
        Ok(())
    }

    fn directory(&self) -> Result<bool, Error> {
        match fs::symlink_metadata(&self.0) {
            Ok(metadata) if metadata.is_dir() && private(&metadata) => Ok(true),
            Ok(_) => Err(Error::Private),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error.into()),
        }
    }

    fn path(&self) -> PathBuf {
        Path::join(&self.0, "pending-create.json")
    }
}

fn private(metadata: &fs::Metadata) -> bool {
    metadata.uid() == nix::unistd::geteuid().as_raw() && metadata.permissions().mode() & 0o077 == 0
}
