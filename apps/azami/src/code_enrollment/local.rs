//! Active credential and origin stores used by the registration workflow.

use std::{
    io,
    path::{Path, PathBuf},
};

use azami_cli::Failure;
use azami_client::{Client, ClientError, Credential};
use azami_config::{
    CredentialKeyring, CredentialScope, CredentialStore, CredentialTarget, Environment, Invocation,
    Origin, PendingEnrollmentSlot, ResolveInputs, load_worker_origin, remove_worker_origin,
    resolve, save_worker_origin, user_config_path,
};
use secrecy::ExposeSecret as _;

use super::{Error, LocalError, Pending, Result};

pub(super) struct Paths {
    pub(super) config: PathBuf,
    pub(super) worker: Option<PathBuf>,
    pub(super) environment: Environment,
    pub(super) budget: u64,
}

impl Paths {
    pub(super) fn capture() -> Result<Self> {
        let ((config, local), environment) = crate::capture_config_environment(|xdg, home| {
            let config = user_config_path(xdg.as_deref(), home.as_deref())
                .ok_or(Failure::InvalidArguments)?;
            let local = azami_cli::LocalConfig::load(xdg.as_deref(), home.as_deref())
                .map_err(crate::formation_configuration_failure)?;
            Ok((config, local))
        })
        .map_err(|_| LocalError::Origin)?;
        let settings = resolve(local.inputs(), &environment, &Invocation::default())
            .map_err(|_| LocalError::Origin)?;
        #[cfg(windows)]
        let worker = crate::worker_origin_path(None, None);
        #[cfg(not(windows))]
        let worker = Some(config.with_file_name("worker-origin"));
        Ok(Self {
            worker,
            config,
            environment,
            budget: settings.non_replayable_unary_deadline_ms().get(),
        })
    }

    pub(super) fn worker(&self) -> Result<&Path> {
        self.worker
            .as_deref()
            .ok_or_else(|| LocalError::Store.into())
    }

    pub(super) fn check_registration_origin(&self, origin: &str) -> Result<Option<String>> {
        self.check_worker_origin(origin)?;
        self.check_scope_origin(origin)
    }

    fn check_scope_origin(&self, origin: &str) -> Result<Option<String>> {
        let xdg = self
            .config
            .parent()
            .and_then(Path::parent)
            .ok_or(LocalError::Origin)?;
        let local =
            azami_cli::LocalConfig::load(Some(xdg), None).map_err(|_| LocalError::Origin)?;
        check_scope_origin(local.inputs(), &self.environment, origin)
    }

    fn check_worker_origin(&self, origin: &str) -> Result<()> {
        match load_worker_origin(self.worker()?) {
            Ok(saved) if saved != origin => Err(LocalError::WorkerOrigin.into()),
            Ok(_) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err(LocalError::Store.into()),
        }
    }
}

fn check_scope_origin(
    inputs: ResolveInputs<'_>,
    environment: &Environment,
    origin: &str,
) -> Result<Option<String>> {
    let configured =
        resolve(inputs, environment, &Invocation::default()).map_err(|_| LocalError::Origin)?;
    let saved = resolve(inputs, &Environment::default(), &Invocation::default())
        .map_err(|_| LocalError::Origin)?
        .server_url;
    let saved_origin = saved
        .as_ref()
        .map(|url| url.value.origin().ascii_serialization());
    let mut sources = Vec::new();
    if let Some(url) = configured.server_url
        && let Origin::Environment(variable) = url.origin
        && url.value.origin().ascii_serialization() != origin
    {
        sources.push(variable.to_owned());
    }
    if saved_origin.as_deref().is_some_and(|bound| bound != origin)
        && let Some(Origin::File(_, path)) = saved.map(|url| url.origin)
    {
        sources.push(format!("server_url ({})", path.display()));
    }
    if !sources.is_empty() {
        return Err(LocalError::ConfiguredOrigin {
            sources: sources.join(", "),
        }
        .into());
    }
    Ok(saved_origin)
}

pub(super) struct LocalStores<'a, K> {
    pub(super) store: &'a CredentialStore<K>,
    pub(super) paths: &'a Paths,
    pub(super) origin: &'a str,
}

impl<K: CredentialKeyring> LocalStores<'_, K> {
    pub(super) fn check_origin(&self) -> Result<Option<String>> {
        self.check_worker_origin()?;
        self.paths.check_scope_origin(self.origin)
    }

    pub(super) fn active(&self) -> Result<Option<azami_config::ResolvedCredential>> {
        let target = CredentialTarget::new(self.origin, CredentialScope::Worker)?;
        Ok(self.store.resolve(&target)?)
    }

    fn check_worker_origin(&self) -> Result<()> {
        self.paths
            .check_worker_origin(self.origin)
            .map_err(|error| {
                if matches!(error, Error::Local(LocalError::WorkerOrigin)) {
                    self.origin_switch()
                } else {
                    error
                }
            })
    }

    fn origin_switch(&self) -> Error {
        let sources = match self.paths.check_scope_origin(self.origin) {
            Err(Error::Local(LocalError::ConfiguredOrigin { sources })) => Some(sources),
            _ => None,
        };
        LocalError::WorkerOriginSwitch { sources }.into()
    }

    pub(super) async fn replacement(&self, replace: bool) -> Result<Option<String>> {
        let Some(previous) = self.active()? else {
            return if replace {
                Err(LocalError::WorkerIdentity.into())
            } else {
                Ok(None)
            };
        };
        if !replace {
            return Err(LocalError::Replacement.into());
        }
        let worker = trusted_client(
            self.origin,
            self.paths.budget,
            Credential::Worker(previous.secret),
        )?;
        match worker.inspect_worker_enrollment().await {
            Ok(enrollment) => Ok(Some(enrollment.node_id)),
            Err(ClientError::RemoteAuthenticationRejected) => Err(Error::SavedCredentialRejected),
            Err(error) => Err(error.into()),
        }
    }

    pub(super) async fn reuse_worker(&self) -> Result<bool> {
        let Some(previous) = self.active()? else {
            return Ok(false);
        };
        let worker = trusted_client(
            self.origin,
            self.paths.budget,
            Credential::Worker(previous.secret),
        )?;
        worker.member_credential_exchange().await?;
        let path = self.paths.worker()?;
        match load_worker_origin(path) {
            Ok(origin) if origin == self.origin => {}
            Ok(_) => return Err(self.origin_switch()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                save_worker_origin(path, self.origin).map_err(|_| LocalError::Store)?;
            }
            Err(_) => return Err(LocalError::Store.into()),
        }
        Ok(true)
    }

    pub(super) fn prepare(&self, pending: &Pending) -> Result<()> {
        let configured = self.check_origin()?;
        let worker = self.paths.worker()?;
        #[cfg(windows)]
        azami_config::prepare_worker_origin(worker)?;
        #[cfg(not(windows))]
        {
            let parent = worker.parent().ok_or(LocalError::Store)?;
            azami_config::create_private_directories(parent).map_err(|_| LocalError::Store)?;
            tempfile::NamedTempFile::new_in(parent).map_err(|_| LocalError::Store)?;
        }
        let secret = pending.bearer()?;
        if !self.selects(&secret)? {
            let target = CredentialTarget::new(self.origin, CredentialScope::Worker)?;
            self.check_promotion(&target, &secret)?;
        }
        if self.check_origin()? != configured {
            return Err(LocalError::Origin.into());
        }
        // Node deletion finds an interrupted registration through this origin.
        if load_worker_origin(worker).is_err() {
            save_worker_origin(worker, self.origin).map_err(|_| LocalError::Store)?;
        }
        Ok(())
    }

    /// End an attempt that granted no credential, so another Server can be selected.
    pub(super) fn release(&self, slot: &PendingEnrollmentSlot) -> Result<()> {
        let worker = self.paths.worker()?;
        if matches!(self.active(), Ok(None))
            && load_worker_origin(worker).is_ok_and(|saved| saved == self.origin)
        {
            remove_worker_origin(worker).map_err(|_| LocalError::Store)?;
        }
        Ok(slot.clear()?)
    }

    fn check_promotion(
        &self,
        target: &CredentialTarget,
        secret: &secrecy::SecretString,
    ) -> Result<()> {
        self.store
            .check_enrollment_promotion(target, secret)
            .map_err(enrollment_save_error)
    }

    fn selects(&self, secret: &secrecy::SecretString) -> Result<bool> {
        Ok(self
            .active()?
            .is_some_and(|value| value.secret.expose_secret() == secret.expose_secret()))
    }

    pub(super) fn promote(&self, secret: secrecy::SecretString) -> Result<()> {
        self.check_origin()?;
        if !self.selects(&secret)? {
            let target = CredentialTarget::new(self.origin, CredentialScope::Worker)?;
            #[cfg(not(windows))]
            self.check_promotion(&target, &secret)?;
            self.store
                .save_enrollment(&target, Ok(secret.clone()))
                .map_err(enrollment_save_error)?;
            if !self.selects(&secret)? {
                return Err(LocalError::Store.into());
            }
        }
        self.check_worker_origin()?;
        let worker = self.paths.worker()?;
        save_worker_origin(worker, self.origin).map_err(|_| LocalError::Store)?;
        let configured = self.paths.check_scope_origin(self.origin)?;
        let saved = load_worker_origin(worker).map_err(|_| LocalError::Store)?;
        let effective = if cfg!(windows) {
            &saved
        } else {
            configured.as_ref().unwrap_or(&saved)
        };
        if effective != self.origin || !self.selects(&secret)? {
            return Err(LocalError::Origin.into());
        }
        Ok(())
    }
}

fn enrollment_save_error(error: azami_config::CredentialError) -> super::Error {
    if cfg!(windows)
        && matches!(
            error,
            azami_config::CredentialError::Keyring(azami_config::KeyringError::WriteUnconfirmed)
        )
    {
        return LocalError::WorkerCredentialSave.into();
    }
    error.into()
}

fn trusted_client(origin: &str, budget: u64, credential: Credential) -> Result<Client> {
    Ok(Client::new(origin, budget, credential)?)
}

pub(super) async fn verify_credential(
    origin: &str,
    budget: u64,
    secret: secrecy::SecretString,
    expected_node: Option<&str>,
) -> Result<()> {
    let actual = trusted_client(origin, budget, Credential::Worker(secret))?
        .inspect_worker_enrollment()
        .await?
        .node_id;
    if expected_node != Some(actual.as_str()) {
        return Err(LocalError::WorkerIdentity.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registration_conflict_names_the_system_config_file() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("system.toml");
        std::fs::write(
            &path,
            "version = 1\nserver_url = 'https://previous.example'\n",
        )
        .unwrap();
        let system = azami_config::load_system_config(&path).unwrap().unwrap();
        let error = check_scope_origin(
            ResolveInputs {
                system: Some(&system),
                ..ResolveInputs::default()
            },
            &Environment::default(),
            "https://requested.example",
        )
        .unwrap_err();
        let failure = error.failure("azami node add https://requested.example".into());
        let report = failure.report();
        assert_eq!(report.code, "enrollment_origin_mismatch");
        assert!(
            report
                .message
                .contains(&format!("server_url ({})", path.display()))
        );
    }
}
