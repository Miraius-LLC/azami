//! Active credential and origin stores used by the registration workflow.

use std::{
    ffi::OsString,
    io::{self, Write as _},
    path::{Path, PathBuf},
};

use azami_cli::Failure;
use azami_client::{Client, ClientError, Credential, code_enrollment::EnrollmentScope};
use azami_config::{
    CLIENT_TOKEN_ENV, CredentialKeyring, CredentialScope, CredentialStore, CredentialTarget,
    Environment, Invocation, load_worker_origin, resolve, save_worker_origin, user_config_path,
};
use secrecy::ExposeSecret as _;

use super::{Error, LocalError, Pending, Result, Scopes, local_scope};

pub(super) struct Paths {
    pub(super) config: PathBuf,
    pub(super) worker: Option<PathBuf>,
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
        #[cfg(windows)]
        let worker = crate::worker_origin_path(None, None);
        #[cfg(not(windows))]
        let worker = Some(config.with_file_name("worker-origin"));
        Ok(Self {
            worker,
            config,
            environment,
            budget: settings.non_replayable_unary_deadline_ms().get(),
            token: std::env::var_os(CLIENT_TOKEN_ENV),
        })
    }

    pub(super) fn worker(&self) -> Result<&Path> {
        self.worker
            .as_deref()
            .ok_or_else(|| LocalError::Store.into())
    }

    pub(super) fn configured(&self) -> Result<Option<String>> {
        self.resolve_origin(&self.environment)
    }

    pub(super) fn check_registration_origin(
        &self,
        origin: Option<&str>,
        scopes: Scopes,
    ) -> Result<Option<String>> {
        if let Some(origin) = origin {
            self.check_worker_origin(origin, scopes)?;
        }
        self.check_scope_origin(origin, scopes)
    }

    fn check_scope_origin(&self, origin: Option<&str>, scopes: Scopes) -> Result<Option<String>> {
        if scopes.operator() && self.token.is_some() {
            return Err(LocalError::Override.into());
        }
        let configured = self.configured()?;
        let saved = self.resolve_origin(&Environment::default())?;
        if let Some(origin) = origin
            && [configured.as_deref(), saved.as_deref()]
                .into_iter()
                .flatten()
                .any(|bound| bound != origin)
        {
            return Err(LocalError::Origin.into());
        }
        Ok(saved)
    }

    fn check_worker_origin(&self, origin: &str, scopes: Scopes) -> Result<()> {
        if !scopes.worker() {
            return Ok(());
        }
        match load_worker_origin(self.worker()?) {
            Ok(saved) if saved != origin => Err(LocalError::WorkerOrigin.into()),
            Ok(_) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err(LocalError::Store.into()),
        }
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
        self.paths
            .check_registration_origin(Some(self.origin), self.scopes)
    }

    pub(super) fn active(
        &self,
        scope: CredentialScope,
    ) -> Result<Option<azami_config::ResolvedCredential>> {
        let target = CredentialTarget::new(self.origin, scope)?;
        Ok(self.store.resolve(&target)?)
    }

    fn check_worker_origin(&self) -> Result<()> {
        self.paths.check_worker_origin(self.origin, self.scopes)
    }

    pub(super) async fn replacement(&self, replace: bool) -> Result<Option<String>> {
        if !self.scopes.worker() {
            return Ok(None);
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
        let worker = trusted_client(
            self.origin,
            self.paths.budget,
            Credential::Worker(previous.secret),
        )?;
        match worker.inspect_worker_enrollment().await {
            Ok(enrollment) => Ok(Some(enrollment.node_id)),
            Err(ClientError::RemoteAuthenticationRejected) => {
                Err(Error::ReplacementCredentialRejected {
                    origin: self.origin.to_owned(),
                })
            }
            Err(error) => Err(error.into()),
        }
    }

    pub(super) async fn reuse_worker(&self) -> Result<bool> {
        let Some(previous) = self.active(CredentialScope::Worker)? else {
            return Ok(false);
        };
        let worker = trusted_client(
            self.origin,
            self.paths.budget,
            Credential::Worker(previous.secret),
        )?;
        worker.inspect_worker_enrollment().await?;
        self.check_origin()?;
        let path = self.paths.worker()?;
        match load_worker_origin(path) {
            Ok(origin) if origin == self.origin => {}
            Ok(_) => return Err(LocalError::WorkerOrigin.into()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                save_worker_origin(path, self.origin).map_err(|_| LocalError::Store)?;
            }
            Err(_) => return Err(LocalError::Store.into()),
        }
        Ok(true)
    }

    pub(super) fn prepare(&self, pending: &Pending) -> Result<()> {
        let configured = self.check_origin()?;
        let origins =
            OriginSave::stage(self.paths, self.origin, self.scopes, configured.is_none())?;
        for (scope, secret) in pending.bearers() {
            let scope = local_scope(scope);
            if !self.selects(scope, &secret)? {
                let target = CredentialTarget::new(self.origin, scope)?;
                self.check_promotion(&target, &secret, scope)?;
            }
        }
        if self.check_origin()? != configured {
            return Err(LocalError::Origin.into());
        }
        origins.check_current()?;
        #[cfg(windows)]
        if let Some((path, old, _)) = &origins.operator {
            azami_config::publish_user_config_if_current(path, old.as_deref(), || Ok(()))
                .map_err(origin_publish_error)?;
        }
        self.check_worker_origin()
    }

    fn check_promotion(
        &self,
        target: &CredentialTarget,
        secret: &secrecy::SecretString,
        scope: CredentialScope,
    ) -> Result<()> {
        self.store
            .check_enrollment_promotion(target, secret)
            .map_err(|error| enrollment_save_error(error, scope))
    }

    fn selects(&self, scope: CredentialScope, secret: &secrecy::SecretString) -> Result<bool> {
        Ok(self
            .active(scope)?
            .is_some_and(|value| value.secret.expose_secret() == secret.expose_secret()))
    }

    pub(super) fn promote(
        &self,
        scope: CredentialScope,
        secret: secrecy::SecretString,
    ) -> Result<()> {
        let scopes = match scope {
            CredentialScope::Client => Scopes::Operator,
            CredentialScope::Worker => Scopes::Worker,
        };
        let configured = self
            .paths
            .check_registration_origin(Some(self.origin), scopes)?;
        let origins = OriginSave::stage(self.paths, self.origin, scopes, configured.is_none())?;
        origins.check_current()?;
        if !self.selects(scope, &secret)? {
            let target = CredentialTarget::new(self.origin, scope)?;
            #[cfg(not(windows))]
            self.check_promotion(&target, &secret, scope)?;
            if cfg!(not(windows)) && scope == CredentialScope::Client {
                self.store.save_client(self.origin, secret.clone())?;
            } else {
                self.store
                    .save_enrollment(&target, Ok(secret.clone()))
                    .map_err(|error| enrollment_save_error(error, scope))?;
            }
            if !self.selects(scope, &secret)? {
                return Err(LocalError::Store.into());
            }
        }
        if scopes.worker() {
            self.check_worker_origin()?;
        }
        origins.publish()?;
        let configured = self.paths.check_scope_origin(Some(self.origin), scopes)?;
        #[cfg(windows)]
        if scope == CredentialScope::Worker {
            let saved = load_worker_origin(self.paths.worker()?).map_err(|_| LocalError::Store)?;
            if !self.selects(scope, &secret)? {
                return Err(LocalError::Store.into());
            }
            if saved != self.origin {
                return Err(LocalError::Origin.into());
            }
            return Ok(());
        }
        let effective = match scope {
            CredentialScope::Client => configured,
            CredentialScope::Worker => match configured {
                Some(origin) => Some(origin),
                None => {
                    Some(load_worker_origin(self.paths.worker()?).map_err(|_| LocalError::Store)?)
                }
            },
        };
        if effective.as_deref() != Some(self.origin) || !self.selects(scope, &secret)? {
            return Err(LocalError::Origin.into());
        }
        Ok(())
    }
}

fn enrollment_save_error(
    error: azami_config::CredentialError,
    scope: CredentialScope,
) -> super::Error {
    if cfg!(windows)
        && scope == CredentialScope::Worker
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
    let worker = matches!(credential, Credential::Worker(_));
    let client = Client::new(origin, budget, credential)?;
    let trust = if worker {
        crate::worker_trust::load_for_worker(origin)
    } else {
        crate::worker_trust::load(origin)
    }?;
    match trust {
        Some(ca) => Ok(client.with_private_ca(ca)?),
        None => Ok(client),
    }
}

pub(super) async fn verify_credential(
    origin: &str,
    budget: u64,
    scope: EnrollmentScope,
    secret: secrecy::SecretString,
    expected_node: Option<&str>,
) -> Result<()> {
    match scope {
        EnrollmentScope::Client => {
            trusted_client(origin, budget, Credential::Client(secret))?
                .connect()
                .await?;
        }
        EnrollmentScope::Worker => {
            let actual = trusted_client(origin, budget, Credential::Worker(secret))?
                .inspect_worker_enrollment()
                .await?
                .node_id;
            if expected_node != Some(actual.as_str()) {
                return Err(LocalError::WorkerIdentity.into());
            }
        }
        EnrollmentScope::Unspecified => return Err(ClientError::ProtocolIncompatible.into()),
    }
    Ok(())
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
            let worker = paths.worker()?;
            #[cfg(windows)]
            azami_config::prepare_worker_origin(worker)?;
            #[cfg(not(windows))]
            {
                let parent = worker.parent().ok_or(LocalError::Store)?;
                std::fs::create_dir_all(parent).map_err(|_| LocalError::Store)?;
                tempfile::NamedTempFile::new_in(parent).map_err(|_| LocalError::Store)?;
            }
            Some((worker.to_owned(), origin.to_owned()))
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
        if let Some((path, old, stage)) = self.operator {
            azami_config::publish_user_config_if_current(&path, old.as_deref(), || {
                stage
                    .persist(&path)
                    .map(|_| ())
                    .map_err(|error| error.error)
            })
            .map_err(origin_publish_error)?;
        }
        if let Some((path, origin)) = self.worker {
            save_worker_origin(&path, &origin).map_err(|_| LocalError::Store)?;
        }
        Ok(())
    }
}

fn origin_publish_error(error: io::Error) -> LocalError {
    if error.kind() == io::ErrorKind::WouldBlock {
        LocalError::Origin
    } else {
        LocalError::Store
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
