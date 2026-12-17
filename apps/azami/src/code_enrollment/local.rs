//! Active credential and origin stores used by the registration workflow.

use std::{
    ffi::OsString,
    io::{self, Write as _},
    path::{Path, PathBuf},
};

use azami_cli::Failure;
use azami_client::{
    Client, ClientError, Credential, ListActiveTeamsRequest, code_enrollment::EnrollmentScope,
};
use azami_config::{
    CLIENT_TOKEN_ENV, CredentialKeyring, CredentialScope, CredentialStore, CredentialTarget,
    Environment, Invocation, load_worker_origin, resolve, save_worker_origin, user_config_path,
};
use secrecy::ExposeSecret as _;

use super::{LocalError, Pending, Result, Scopes, local_scope};

pub(super) struct Paths {
    pub(super) config: PathBuf,
    pub(super) worker: PathBuf,
    pub(super) environment: Environment,
    pub(super) budget: u64,
    pub(super) token: Option<OsString>,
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
        Ok(Self {
            worker: config.with_file_name("worker-origin"),
            config,
            environment,
            budget: settings.non_replayable_unary_deadline_ms().get(),
            token: std::env::var_os(CLIENT_TOKEN_ENV),
        })
    }

    pub(super) fn configured(&self) -> Result<Option<String>> {
        self.resolve_origin(&self.environment)
    }

    fn resolve_origin(&self, environment: &Environment) -> Result<Option<String>> {
        let xdg = self
            .config
            .parent()
            .and_then(Path::parent)
            .ok_or(LocalError::Origin)?;
        let local =
            azami_cli::LocalConfig::load(Some(xdg), None).map_err(|_| LocalError::Origin)?;
        let settings = resolve(local.inputs(), environment, &Invocation::default())
            .map_err(|_| LocalError::Origin)?;
        Ok(settings
            .server_url
            .map(|origin| origin.value.origin().ascii_serialization()))
    }
}

pub(super) struct LocalStores<'a, K> {
    pub(super) store: &'a CredentialStore<K>,
    pub(super) paths: &'a Paths,
    pub(super) origin: &'a str,
    pub(super) scopes: Scopes,
}

impl<K: CredentialKeyring> LocalStores<'_, K> {
    pub(super) fn check_origin(&self) -> Result<Option<String>> {
        if self.scopes.operator() && self.paths.token.is_some() {
            return Err(LocalError::Override.into());
        }
        let configured = self.paths.configured()?;
        let saved = self.paths.resolve_origin(&Environment::default())?;
        if [configured.as_deref(), saved.as_deref()]
            .into_iter()
            .flatten()
            .any(|origin| origin != self.origin)
        {
            return Err(LocalError::Origin.into());
        }
        Ok(saved)
    }

    pub(super) fn active(
        &self,
        scope: CredentialScope,
    ) -> Result<Option<azami_config::ResolvedCredential>> {
        let target = CredentialTarget::new(self.origin, scope)?;
        Ok(self
            .store
            .resolve(&target, None, self.paths.token.clone(), true)?)
    }

    pub(super) async fn replacement(&self, replace: bool) -> Result<Option<String>> {
        if !self.scopes.worker() {
            return Ok(None);
        }
        match load_worker_origin(&self.paths.worker) {
            Ok(origin) if origin != self.origin => return Err(LocalError::Origin.into()),
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(_) => return Err(LocalError::Store.into()),
        }
        let Some(previous) = self.active(CredentialScope::Worker)? else {
            return if replace {
                Err(LocalError::WorkerIdentity.into())
            } else {
                Ok(None)
            };
        };
        if !replace {
            return Err(LocalError::Replacement.into());
        }
        let worker = Client::new(
            self.origin,
            self.paths.budget,
            Credential::Worker(previous.secret),
        )?;
        Ok(Some(worker.inspect_worker_enrollment().await?.node_id))
    }

    pub(super) fn prepare(&self, pending: &Pending) -> Result<OriginSave> {
        let configured = self.check_origin()?;
        let origins =
            OriginSave::stage(self.paths, self.origin, self.scopes, configured.is_none())?;
        for (scope, secret) in pending.bearers() {
            let scope = local_scope(scope);
            if !self.selects(scope, &secret)? {
                let target = CredentialTarget::new(self.origin, scope)?;
                self.store.check_enrollment_promotion(&target, &secret)?;
            }
        }
        if self.check_origin()? != configured {
            return Err(LocalError::Origin.into());
        }
        origins.check_current()?;
        Ok(origins)
    }

    fn selects(&self, scope: CredentialScope, secret: &secrecy::SecretString) -> Result<bool> {
        Ok(self
            .active(scope)?
            .is_some_and(|value| value.secret.expose_secret() == secret.expose_secret()))
    }

    pub(super) fn promote(&self, pending: &Pending, origins: OriginSave) -> Result<()> {
        for (scope, secret) in pending.bearers() {
            let scope = local_scope(scope);
            if !self.selects(scope, &secret)? {
                match scope {
                    CredentialScope::Client => {
                        self.store.save_client(self.origin, secret.clone())?;
                    }
                    CredentialScope::Worker => {
                        let target = CredentialTarget::new(self.origin, scope)?;
                        self.store.save_enrollment(&target, Ok(secret.clone()))?;
                    }
                }
            }
            if !self.selects(scope, &secret)? {
                return Err(LocalError::Store.into());
            }
        }
        origins.publish()?;
        let configured = self.check_origin()?;
        if self.scopes.operator() && configured.as_deref() != Some(self.origin) {
            return Err(LocalError::Origin.into());
        }
        if self.scopes.worker() {
            let mut effective = configured;
            if effective.is_none() {
                effective =
                    Some(load_worker_origin(&self.paths.worker).map_err(|_| LocalError::Store)?);
            }
            if effective.as_deref() != Some(self.origin) {
                return Err(LocalError::Origin.into());
            }
        }
        Ok(())
    }

    pub(super) async fn verify_active(&self, pending: &Pending) -> Result<()> {
        for (scope, secret) in pending.bearers() {
            match scope {
                EnrollmentScope::Client => {
                    let client =
                        Client::new(self.origin, self.paths.budget, Credential::Client(secret))?;
                    client
                        .list_active_teams(ListActiveTeamsRequest::default())
                        .await?;
                }
                EnrollmentScope::Worker => {
                    let client =
                        Client::new(self.origin, self.paths.budget, Credential::Worker(secret))?;
                    let actual = client.inspect_worker_enrollment().await?.node_id;
                    let expected = pending
                        .effects
                        .iter()
                        .find_map(|effect| effect.node_id.as_deref());
                    if expected != Some(actual.as_str()) {
                        return Err(LocalError::WorkerIdentity.into());
                    }
                }
                EnrollmentScope::Unspecified => {
                    return Err(ClientError::ProtocolIncompatible.into());
                }
            }
        }
        Ok(())
    }
}

// Keep origin writes staged until activation. Preserve the user's existing TOML verbatim.
pub(super) struct OriginSave {
    operator: Option<(PathBuf, Option<String>, tempfile::NamedTempFile)>,
    worker: Option<(PathBuf, String)>,
}

impl OriginSave {
    fn stage(paths: &Paths, origin: &str, scopes: Scopes, origin_unset: bool) -> Result<Self> {
        let operator = if scopes.operator() && origin_unset {
            let parent = paths.config.parent().ok_or(LocalError::Store)?;
            std::fs::create_dir_all(parent).map_err(|_| LocalError::Store)?;
            let old = read_config(&paths.config)?;
            // The shared resolver has already established that the file has no origin.
            let source = old.as_deref().unwrap_or("version = 1\n");
            let proposed = format!("server_url = {origin:?}\n{source}");
            toml::from_str::<azami_config::UserConfig>(&proposed)
                .map_err(|_| LocalError::Origin)?;
            let mut stage =
                tempfile::NamedTempFile::new_in(parent).map_err(|_| LocalError::Store)?;
            stage
                .write_all(proposed.as_bytes())
                .map_err(|_| LocalError::Store)?;
            stage.as_file().sync_all().map_err(|_| LocalError::Store)?;
            Some((paths.config.clone(), old, stage))
        } else {
            None
        };
        let worker = if scopes.worker() {
            let parent = paths.worker.parent().ok_or(LocalError::Store)?;
            std::fs::create_dir_all(parent).map_err(|_| LocalError::Store)?;
            tempfile::NamedTempFile::new_in(parent).map_err(|_| LocalError::Store)?;
            Some((paths.worker.clone(), origin.to_owned()))
        } else {
            None
        };
        Ok(Self { operator, worker })
    }

    fn check_current(&self) -> Result<()> {
        if let Some((path, old, _)) = &self.operator
            && read_config(path)? != *old
        {
            return Err(LocalError::Origin.into());
        }
        Ok(())
    }

    fn publish(self) -> Result<()> {
        self.check_current()?;
        if let Some((path, _, stage)) = self.operator {
            stage.persist(path).map_err(|_| LocalError::Store)?;
        }
        if let Some((path, origin)) = self.worker {
            save_worker_origin(&path, &origin).map_err(|_| LocalError::Store)?;
        }
        Ok(())
    }
}

fn read_config(path: &Path) -> Result<Option<String>> {
    if std::fs::symlink_metadata(path).is_ok_and(|metadata| !metadata.is_file()) {
        return Err(LocalError::Store.into());
    }
    match std::fs::read_to_string(path) {
        Ok(contents) => Ok(Some(contents)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(LocalError::Store.into()),
    }
}
