//! Shared configuration file discovery and decoding.

mod credentials;
mod explain;
mod resolve;
mod schema;
mod verification;
mod worker_deployment;

use std::{
    error::Error,
    fmt, fs, io,
    path::{Path, PathBuf},
};

pub use credentials::{
    CLIENT_TOKEN_ENV, CredentialError, CredentialKeyring, CredentialScope, CredentialSource,
    CredentialStore, CredentialTarget, EnrollmentRejected, ExposeSecret, KeyringError, OsKeyring,
    ResolvedCredential, SecretString, credential_directory,
};
pub use explain::{
    ConfigExplanation, ExplainedLock, ExplainedSetting, ExplainedSource, PublicValue, SourceKind,
};
pub use resolve::{
    DISPLAY_LANGUAGE_ENV, DisplayPreference, Environment, Execution, FileLayer, Invocation, Origin,
    ResolveError, ResolveInputs, Resolved, ResolvedSettings, ServerDefaults,
    WORKER_PROVIDER_SOCKET_ENV, WorkflowOptions, WorkflowValues, resolve,
    resolve_display_preference, resolve_worker,
};
use schema::LegacyServerFile;
pub use schema::{
    CheckMode, CheckRule, CheckSelection, ClientConfig, DeliveryConfig, FormationSelection,
    Guidance, LanguagePolicy, LocalPolicy, RepositoryConfig, RepositoryShipping, ReviewPolicy,
    ServerConfig, ServerCredentialLifetimes, ShippingDefaults, SystemConfig, UserConfig,
};
use serde::{Deserialize, de::DeserializeOwned};
use toml::Spanned;
pub use verification::{FullSuite, FullSuiteError, FullSuiteOrigin};
pub use worker_deployment::{
    WorkerDeployment, WorkerTiming, canonical_worker_origin, load_worker_origin,
    save_worker_origin, worker_lease_timeout,
};

const SCHEMA_VERSION: i64 = 1;

/// A decoded file and the path that supplied it.
#[derive(Debug)]
pub struct ConfigFile<T> {
    pub path: PathBuf,
    pub settings: T,
}

/// File errors contain locations and fixed descriptions, never TOML text or values.
#[derive(Debug)]
pub enum ConfigError {
    Read {
        path: PathBuf,
        kind: io::ErrorKind,
    },
    DuplicateRepositoryFiles {
        primary: PathBuf,
        alternate: PathBuf,
    },
    Invalid {
        path: PathBuf,
        kind: InvalidConfig,
        line: usize,
        column: usize,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InvalidConfig {
    MissingVersion,
    UnsupportedVersion,
    Schema,
}

impl fmt::Display for ConfigError {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read { path, kind } => {
                write!(
                    output,
                    "Cannot read configuration {} ({kind}). Check the path and access.",
                    path.display()
                )
            }
            Self::DuplicateRepositoryFiles { primary, alternate } => write!(
                output,
                "Both {} and {} exist. Keep one repository configuration file.",
                primary.display(),
                alternate.display(),
            ),
            Self::Invalid {
                path,
                kind,
                line,
                column,
            } => {
                let message = match kind {
                    InvalidConfig::MissingVersion => "Add the required integer version = 1",
                    InvalidConfig::UnsupportedVersion => "Use configuration version 1",
                    InvalidConfig::Schema => {
                        "Correct the TOML syntax, key, or value at this location"
                    }
                };
                write!(output, "{}:{line}:{column}: {message}.", path.display())
            }
        }
    }
}

impl Error for ConfigError {}

/// Select the user file using the same XDG rules on Linux and macOS.
/// The host supplies XDG_CONFIG_HOME and the user's home directory.
pub fn user_config_path(xdg_config_home: Option<&Path>, home: Option<&Path>) -> Option<PathBuf> {
    let config_home = xdg_config_home
        .filter(|path| path.is_absolute())
        .map(Path::to_path_buf)
        .or_else(|| {
            home.filter(|path| path.is_absolute())
                .map(|path| path.join(".config"))
        })?;
    Some(config_home.join("azami/config.toml"))
}

/// Load explicit Worker deployment settings using the shared TOML decoder.
pub fn load_worker_deployment(path: &Path) -> Result<WorkerDeployment, ConfigError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct DeploymentFile {
        worker: WorkerDeployment,
    }

    let source = fs::read_to_string(path).map_err(|error| ConfigError::Read {
        path: path.to_owned(),
        kind: error.kind(),
    })?;
    let file: DeploymentFile = decode(path, &source)?;
    Ok(file.worker)
}

/// The versioned system file used by hosts that load shared settings.
pub const SYSTEM_CONFIG_PATH: &str = "/etc/azami/config.toml";

/// Load the system file from a host-selected path, normally `SYSTEM_CONFIG_PATH`.
pub fn load_system_config(path: &Path) -> Result<Option<ConfigFile<SystemConfig>>, ConfigError> {
    let Some(source) = read_optional(path)? else {
        return Ok(None);
    };
    let version = decode::<VersionHeader>(path, &source)?.version;
    check_version(path, &source, version)?;
    let settings = decode(path, &source)?;
    Ok(Some(ConfigFile {
        path: path.to_owned(),
        settings,
    }))
}

/// Schema to use for a global server configuration file.
#[derive(Clone, Copy, Debug)]
pub enum GlobalFileLayer {
    System,
    User,
}

/// The server-facing projection of a global configuration file.
#[derive(Debug)]
pub enum GlobalServerConfig {
    /// The server owns the original unversioned format, including credential fields.
    Legacy,
    /// Only the server table is returned from the shared versioned envelope.
    Versioned(Option<ServerConfig>),
}

/// Validate a global file and return the settings visible to the server.
/// Legacy values stay in the server's original parser.
pub fn parse_global_server_config(
    path: &Path,
    source: &str,
    layer: GlobalFileLayer,
) -> Result<GlobalServerConfig, ConfigError> {
    let version = decode::<VersionHeader>(path, source)?.version;
    if version.is_none() && toml::from_str::<LegacyServerFile>(source).is_ok() {
        return Ok(GlobalServerConfig::Legacy);
    }
    check_version(path, source, version)?;
    let server = match layer {
        GlobalFileLayer::System => decode::<SystemConfig>(path, source)?.server,
        GlobalFileLayer::User => decode::<UserConfig>(path, source)?.server,
    };
    Ok(GlobalServerConfig::Versioned(server))
}

/// Load the user file. Missing files and legacy server-only files provide no settings.
pub fn load_user_config(
    xdg_config_home: Option<&Path>,
    home: Option<&Path>,
) -> Result<Option<ConfigFile<UserConfig>>, ConfigError> {
    let Some(path) = user_config_path(xdg_config_home, home) else {
        return Ok(None);
    };
    let Some(source) = read_optional(&path)? else {
        return Ok(None);
    };
    let version = decode::<VersionHeader>(&path, &source)?.version;
    if version.is_none()
        && toml::from_str::<LegacyServerFile>(&source).is_ok_and(|legacy| legacy.has_settings())
    {
        return Ok(None);
    }
    check_version(&path, &source, version)?;
    let settings = decode(&path, &source)?;
    Ok(Some(ConfigFile { path, settings }))
}

/// Load the policy relative to a Git root already identified by the host.
/// Reject duplicates before attempting to parse either file.
pub fn load_repository_config(
    repository_root: &Path,
) -> Result<Option<ConfigFile<RepositoryConfig>>, ConfigError> {
    let primary = repository_root.join(".config/azami.toml");
    let alternate = repository_root.join(".azami.toml");
    let path = match (entry_exists(&primary)?, entry_exists(&alternate)?) {
        (true, true) => return Err(ConfigError::DuplicateRepositoryFiles { primary, alternate }),
        (true, false) => primary,
        (false, true) => alternate,
        (false, false) => return Ok(None),
    };

    let source = fs::read_to_string(&path).map_err(|error| read_error(&path, error))?;
    let version = decode::<VersionHeader>(&path, &source)?.version;
    check_version(&path, &source, version)?;
    let settings = decode(&path, &source)?;
    Ok(Some(ConfigFile { path, settings }))
}

/// Read the optional workflow of a version 1 Formation definition.
/// The host supplies the original TOML to retain its line and column positions.
/// The Formation parser validates the surrounding definition independently.
pub fn parse_formation_workflow(
    path: &Path,
    source: &str,
) -> Result<Option<ConfigFile<WorkflowOptions>>, ConfigError> {
    let version = decode::<VersionHeader>(path, source)?.version;
    check_version(path, source, version)?;
    let FormationWorkflow { workflow } = decode(path, source)?;
    Ok(workflow.map(|settings| ConfigFile {
        path: path.to_owned(),
        settings,
    }))
}

#[derive(Deserialize)]
struct FormationWorkflow {
    workflow: Option<WorkflowOptions>,
}

#[derive(Deserialize)]
struct VersionHeader {
    version: Option<Spanned<i64>>,
}

fn check_version(
    path: &Path,
    source: &str,
    version: Option<Spanned<i64>>,
) -> Result<(), ConfigError> {
    let Some(version) = version else {
        return Err(invalid(path, source, 0, InvalidConfig::MissingVersion));
    };
    if *version.get_ref() != SCHEMA_VERSION {
        return Err(invalid(
            path,
            source,
            version.span().start,
            InvalidConfig::UnsupportedVersion,
        ));
    }
    Ok(())
}

fn decode<T: DeserializeOwned>(path: &Path, source: &str) -> Result<T, ConfigError> {
    toml::from_str(source).map_err(|error| {
        let offset = error.span().map_or(0, |span| span.start);
        invalid(path, source, offset, InvalidConfig::Schema)
    })
}

fn invalid(path: &Path, source: &str, offset: usize, kind: InvalidConfig) -> ConfigError {
    let offset = source.floor_char_boundary(offset.min(source.len()));
    let prefix = &source[..offset];
    let line = prefix.bytes().filter(|byte| *byte == b'\n').count() + 1;
    let column = prefix
        .rsplit('\n')
        .next()
        .unwrap_or_default()
        .chars()
        .count()
        + 1;
    ConfigError::Invalid {
        path: path.to_owned(),
        kind,
        line,
        column,
    }
}

fn read_optional(path: &Path) -> Result<Option<String>, ConfigError> {
    match fs::read_to_string(path) {
        Ok(source) => Ok(Some(source)),
        Err(error) if error.kind() == io::ErrorKind::NotFound && !entry_exists(path)? => Ok(None),
        Err(error) => Err(read_error(path, error)),
    }
}

fn entry_exists(path: &Path) -> Result<bool, ConfigError> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(read_error(path, error)),
    }
}

fn read_error(path: &Path, error: io::Error) -> ConfigError {
    ConfigError::Read {
        path: path.to_owned(),
        kind: error.kind(),
    }
}
