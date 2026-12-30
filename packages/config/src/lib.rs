//! Shared configuration file discovery and decoding.

/// Whether the executable was built with the integration-test dependencies.
#[doc(hidden)]
pub const TEST_FIXTURES_ENABLED: bool = cfg!(feature = "test-fixtures");

#[cfg(all(windows, feature = "test-fixtures"))]
#[path = "../tests/support/windows_profile.rs"]
#[doc(hidden)]
pub mod test_fixtures;

mod credentials;
mod explain;
#[cfg(unix)]
mod protected_file;
#[cfg(windows)]
#[path = "protected_file/windows.rs"]
mod protected_file;
#[cfg(not(any(unix, windows)))]
#[path = "protected_file/unsupported.rs"]
mod protected_file;
mod resolve;
mod schema;
mod verification;
#[cfg(windows)]
mod windows_worker_service;
mod worker_deployment;
#[cfg(windows)]
pub use windows_worker_service::WindowsWorkerServiceState;

use std::{
    error::Error,
    fmt, fs, io,
    num::NonZeroU16,
    path::{Path, PathBuf},
};

pub use credentials::{
    CLIENT_TOKEN_ENV, ClientCredentialSave, CredentialError, CredentialKeyring, CredentialScope,
    CredentialSource, CredentialStore, CredentialTarget, EnrollmentRejected, ExposeSecret,
    KeyringError, MacKeychainDiagnostic, MacKeychainReason, MacKeychainStage, OsKeyring,
    PendingEnrollmentSlot, RemovalStatus, ResolvedCredential, SecretString, credential_directory,
    require_protected_storage,
};
pub use explain::{
    ConfigExplanation, ExplainedLock, ExplainedSetting, ExplainedSource, PublicValue, SourceKind,
};
pub use resolve::{
    DEFAULT_DELIVERY_DEADLINE_MS, DISPLAY_LANGUAGE_ENV, DisplayPreference, Environment, Execution,
    FileLayer, Invocation, Origin, ResolveError, ResolveInputs, Resolved, ResolvedSettings,
    ServerDefaults, WORKER_PROVIDER_SOCKET_ENV, WorkflowOptions, WorkflowValues, resolve,
    resolve_display_preference, resolve_worker,
};
pub use schema::{
    CheckMode, CheckRule, CheckSelection, ClientConfig, DeliveryConfig, DeliveryInputTiming,
    EnrollmentAdminConfig, FormationSelection, Guidance, LanguagePolicy, LocalPolicy,
    RepositoryConfig, RepositoryShipping, ReviewPolicy, ServerConfig, ServerCredentialLifetimes,
    ServerFileConfig, ShippingDefaults, SystemConfig, UserConfig, WorkerAdapterConfig,
};
use serde::{Deserialize, de::DeserializeOwned};
use toml::Spanned;
pub use verification::{FullSuite, FullSuiteError, FullSuiteOrigin};
pub use worker_deployment::{
    WorkerDeployment, WorkerTiming, apply_saved_worker_origin, canonical_worker_origin,
    load_worker_origin, remove_worker_origin, save_worker_origin, valid_worker_display_name,
    worker_display_name, worker_lease_timeout, worker_origin_path,
};

#[cfg(windows)]
pub use worker_deployment::{
    lock_worker_origin, prepare_worker_origin, windows_worker_state_directory,
};

/// Retain one rejected Result per Server origin and Command ID.
///
/// # Errors
/// Returns an error if local protected storage is unavailable or the saved
/// Result for this origin and Command ID has a different body.
#[cfg(any(unix, windows))]
pub fn preserve_report_retry(
    directory: &Path,
    server_origin: &str,
    command_id: &str,
    body: &[u8],
) -> Result<PathBuf, CredentialError> {
    use sha2::{Digest as _, Sha256};
    use std::io::Read as _;

    let origin = canonical_worker_origin(server_origin).ok_or(CredentialError::InvalidOrigin)?;
    let mut scope = Sha256::new();
    scope.update(origin.as_bytes());
    scope.update([0]);
    scope.update(command_id.as_bytes());
    let key = hex::encode(scope.finalize());
    let root = protected_file::open_directory(directory, true)?
        .ok_or(CredentialError::MissingDirectory)?;
    let name = format!("{key}.txt");
    let saved = match protected_file::open_file(&root, &name)? {
        Some(file) => file,
        None if protected_file::create_file(&root, &name, body)? => return Ok(directory.join(name)),
        None => protected_file::open_file(&root, &name)?.ok_or(CredentialError::FileOperation)?,
    };
    let mut existing = Vec::new();
    saved
        .take(body.len() as u64 + 1)
        .read_to_end(&mut existing)
        .map_err(|_| CredentialError::FileOperation)?;
    if existing != body {
        return Err(CredentialError::FileOperation);
    }
    Ok(directory.join(name))
}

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

/// Abbreviate the current home directory for diagnostic display.
pub fn diagnostic_path(path: &Path) -> PathBuf {
    let Some(home) = std::env::home_dir() else {
        return path.to_owned();
    };
    if !home.is_absolute() {
        return path.to_owned();
    }
    match path.strip_prefix(home) {
        Ok(relative) if relative.is_empty() => PathBuf::from("~"),
        Ok(relative) => Path::new("~").join(relative),
        Err(_) => path.to_owned(),
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read { path, kind } => {
                write!(
                    output,
                    "Cannot read configuration {} ({kind}). Check the path and access.",
                    diagnostic_path(path).display()
                )
            }
            Self::DuplicateRepositoryFiles { primary, alternate } => write!(
                output,
                "Both {} and {} exist. Keep one repository configuration file.",
                diagnostic_path(primary).display(),
                diagnostic_path(alternate).display(),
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
                write!(
                    output,
                    "{}:{line}:{column}: {message}.",
                    diagnostic_path(path).display()
                )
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
    /// Unversioned server settings, including the legacy credential fields.
    Legacy(ServerFileConfig),
    /// Only the server table is returned from the shared versioned envelope.
    Versioned(Option<ServerConfig>),
}

/// Validate a global file and return the settings visible to the server.
pub fn parse_global_server_config(
    path: &Path,
    source: &str,
    layer: GlobalFileLayer,
) -> Result<GlobalServerConfig, ConfigError> {
    let version = decode::<VersionHeader>(path, source)?.version;
    if version.is_none()
        && let Some(file) = parse_legacy_global(source)
    {
        return Ok(GlobalServerConfig::Legacy(file));
    }
    check_version(path, source, version)?;
    let server = match layer {
        GlobalFileLayer::System => decode::<SystemConfig>(path, source)?.server,
        GlobalFileLayer::User => decode::<UserConfig>(path, source)?.server,
    };
    Ok(GlobalServerConfig::Versioned(server))
}

fn parse_legacy_global(source: &str) -> Option<ServerFileConfig> {
    toml::from_str::<ServerFileConfig>(source)
        .ok()
        .filter(|file| !file.has_deployment_settings())
}

/// A removed Server field was present in a deployment or shared Server table.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error(
    "Remove the retired setting tls_ca from the Server TOML. Configure private CA trust in the operating system."
)]
pub struct RetiredServerTlsCa;

fn retired_server_tls_ca(source: &str, shared: bool) -> Option<io::Error> {
    let file: toml::Table = toml::from_str(source).ok()?;
    let present = file.contains_key("tls_ca")
        || shared
            && file
                .get("server")
                .and_then(toml::Value::as_table)
                .is_some_and(|server| server.contains_key("tls_ca"));
    present.then(|| io::Error::new(io::ErrorKind::InvalidInput, RetiredServerTlsCa))
}

impl ServerFileConfig {
    fn decode_deployment(source: &str) -> io::Result<Self> {
        toml::from_str(source).map_err(|error: toml::de::Error| {
            if let Some(retired) = retired_server_tls_ca(source, false) {
                return retired;
            }
            let message = error.span().map_or_else(
                || "Invalid server TOML settings".to_owned(),
                |span| format!("Invalid server TOML settings at byte {}", span.start),
            );
            io::Error::new(io::ErrorKind::InvalidInput, message)
        })
    }

    fn read_global(path: &Path, layer: GlobalFileLayer) -> io::Result<Self> {
        let source = match std::fs::read_to_string(path) {
            Ok(source) => source,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(server_file_read_error(error)),
        };
        match parse_global_server_config(path, &source, layer).map_err(|error| {
            retired_server_tls_ca(&source, true)
                .unwrap_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, error))
        })? {
            GlobalServerConfig::Legacy(file) => Ok(file),
            GlobalServerConfig::Versioned(None) => Ok(Self::default()),
            GlobalServerConfig::Versioned(Some(server)) => Ok(Self {
                listen: server.listen.map(|listen| listen.to_string()),
                health_port: server.health_port.map(NonZeroU16::get),
                tls_cert: server.tls_cert,
                tls_key: server.tls_key,
                ..Self::default()
            }),
        }
    }

    /// Load the system, user, and explicit server TOML files in precedence order.
    pub fn load_layers(
        system: &Path,
        user: Option<&Path>,
        deployment: Option<&Path>,
    ) -> io::Result<Self> {
        let mut file = Self::read_global(system, GlobalFileLayer::System)?;
        if let Some(path) = user {
            file.overlay(Self::read_global(path, GlobalFileLayer::User)?);
        }
        if let Some(path) = deployment {
            let source = std::fs::read_to_string(path).map_err(server_file_read_error)?;
            let deployment = Self::decode_deployment(&source)?;
            file.overlay(deployment);
        }
        Ok(file)
    }

    fn overlay(&mut self, newer: Self) {
        self.enrollment_admin = newer.enrollment_admin.or(self.enrollment_admin.take());
        self.enrollment_code_key = newer
            .enrollment_code_key
            .or(self.enrollment_code_key.take());
        self.enrollment_recovery_required = newer
            .enrollment_recovery_required
            .or(self.enrollment_recovery_required);
        self.formation_entry_capacity = newer
            .formation_entry_capacity
            .or(self.formation_entry_capacity);
        self.member_credential_ttl_ms = newer
            .member_credential_ttl_ms
            .or(self.member_credential_ttl_ms);
        self.worker_pairing_link_ttl_ms = newer
            .worker_pairing_link_ttl_ms
            .or(self.worker_pairing_link_ttl_ms);
        self.worker_lease_timeout_ms = newer
            .worker_lease_timeout_ms
            .or(self.worker_lease_timeout_ms);
        self.delivery_input_lease_ms = newer
            .delivery_input_lease_ms
            .or(self.delivery_input_lease_ms);
        self.delivery_input_grace_ms = newer
            .delivery_input_grace_ms
            .or(self.delivery_input_grace_ms);
        self.listen = newer.listen.or(self.listen.take());
        self.health_port = newer.health_port.or(self.health_port);
        self.database_url = newer.database_url.or(self.database_url.take());
        self.tls_cert = newer.tls_cert.or(self.tls_cert.take());
        self.tls_key = newer.tls_key.or(self.tls_key.take());
        self.client_token_sha256 = newer
            .client_token_sha256
            .or(self.client_token_sha256.take());
        self.worker_token_sha256 = newer
            .worker_token_sha256
            .or(self.worker_token_sha256.take());
    }
}

fn server_file_read_error(error: io::Error) -> io::Error {
    io::Error::new(error.kind(), "Could not read server settings")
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
    parse_user_config(&path, &source)
}

/// Decode user settings from the contents of an already-open file.
pub fn parse_user_config(
    path: &Path,
    source: &str,
) -> Result<Option<ConfigFile<UserConfig>>, ConfigError> {
    let version = decode::<VersionHeader>(path, source)?.version;
    if version.is_none()
        && parse_legacy_global(source).is_some_and(|legacy| legacy.has_legacy_settings())
    {
        return Ok(None);
    }
    check_version(path, source, version)?;
    let settings = decode(path, source)?;
    Ok(Some(ConfigFile {
        path: path.to_owned(),
        settings,
    }))
}

/// Save the display language in the existing user file, preserving unrelated TOML.
pub fn save_user_language(
    xdg_config_home: Option<&Path>,
    home: Option<&Path>,
    language: &str,
) -> io::Result<()> {
    #[derive(Deserialize)]
    struct LanguageField {
        lang: Option<Spanned<String>>,
    }

    let path = user_config_path(xdg_config_home, home).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "User configuration path is unavailable",
        )
    })?;
    let (path, mut source, permissions) = editable_user_config(path)?;
    let original = permissions.as_ref().map(|_| source.clone());
    let invalid = |error| io::Error::new(io::ErrorKind::InvalidData, error);
    let version = decode::<VersionHeader>(&path, &source)
        .map_err(invalid)?
        .version;
    check_version(&path, &source, version).map_err(invalid)?;
    decode::<UserConfig>(&path, &source).map_err(invalid)?;
    let field = decode::<LanguageField>(&path, &source)
        .map_err(invalid)?
        .lang;
    let value = toml::Value::String(language.to_owned()).to_string();
    if let Some(field) = field {
        if field.get_ref() == language {
            return Ok(());
        }
        source.replace_range(field.span(), &value);
    } else {
        // Insert before any table so lang stays at the root.
        let start = usize::from(source.starts_with('\u{feff}')) * '\u{feff}'.len_utf8();
        source.insert_str(start, &format!("lang = {value}\n"));
    }
    write_config_atomically(&path, source.as_bytes(), permissions, original.as_deref())
}

/// Save an approved Worker adapter setting.
pub fn save_worker_adapter(
    path: &Path,
    plugin: &str,
    enabled: bool,
    socket: Option<&Path>,
) -> io::Result<()> {
    prepare_worker_adapter(path, plugin, enabled, socket)?()
}

/// Prepare a comment-preserving approval edit before applying external registration.
/// Publishing checks that the original configuration is still current.
pub fn prepare_worker_adapter(
    path: &Path,
    plugin: &str,
    enabled: bool,
    socket: Option<&Path>,
) -> io::Result<impl FnOnce() -> io::Result<()> + use<>> {
    use toml_edit::{DocumentMut, Item, Table, Value};

    let (path, source, permissions) = editable_user_config(path.to_owned())?;
    let invalid = |error| io::Error::new(io::ErrorKind::InvalidData, error);
    let settings = parse_user_config(&path, &source)
        .map_err(invalid)?
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "Move legacy server settings to the Server configuration before saving a versioned user config here",
            )
        })?;
    let current = settings
        .settings
        .plugins
        .get(plugin)
        .and_then(|plugin| plugin.worker.as_ref());
    let unchanged = current.is_some_and(|worker| {
        worker.enabled == enabled
            && socket.is_none_or(|path| worker.socket.as_deref() == Some(path))
    });
    let mut document = source
        .parse::<DocumentMut>()
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    let mut table: &mut dyn toml_edit::TableLike = document.as_table_mut();
    for key in ["plugins", plugin, "worker"] {
        let item = table.entry(key).or_insert_with(|| {
            let mut section = Table::new();
            section.set_implicit(true);
            Item::Table(section)
        });
        table = item.as_table_like_mut().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "Expected a plugin configuration table",
            )
        })?;
    }
    let mut set_value = |key, mut next: Value| {
        if let Some(Item::Value(current)) = table.get_mut(key) {
            *next.decor_mut() = current.decor().clone();
            *current = next;
        } else {
            table.insert(key, Item::Value(next));
        }
    };
    set_value("enabled", Value::from(enabled));
    if let Some(socket) = socket {
        let socket = socket
            .to_str()
            .filter(|_| socket.is_absolute())
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "Expected an absolute UTF-8 socket path",
                )
            })?;
        set_value("socket", Value::from(socket));
    }
    let original = permissions.as_ref().map(|_| source);
    #[cfg(unix)]
    let permissions = permissions.or_else(|| {
        use std::os::unix::fs::PermissionsExt as _;
        Some(fs::Permissions::from_mode(0o600))
    });
    let contents = document.to_string();
    Ok(move || {
        if unchanged {
            return Ok(());
        }
        write_config_atomically(&path, contents.as_bytes(), permissions, original.as_deref())
    })
}

/// Save one Worker setting without rewriting adjacent TOML.
pub fn save_worker_display_name(path: PathBuf, name: &str) -> io::Result<()> {
    prepare_worker_display_name(path, name)?()
}

fn prepare_worker_display_name(
    path: PathBuf,
    name: &str,
) -> io::Result<impl FnOnce() -> io::Result<()>> {
    use toml_edit::{DocumentMut, Item, Table, Value};
    let (path, source, permissions) = editable_user_config(path)?;
    let mut document = if permissions.is_some() {
        source.parse::<DocumentMut>().map_err(io::Error::other)?
    } else {
        DocumentMut::new()
    };
    let worker = document
        .entry("worker")
        .or_insert_with(|| Item::Table(Table::new()));
    let table = worker
        .as_table_like_mut()
        .ok_or(io::ErrorKind::InvalidData)?;
    let mut value = Value::from(name);
    if let Some(Item::Value(previous)) = table.get("display_name") {
        *value.decor_mut() = previous.decor().clone();
    }
    table.insert("display_name", Item::Value(value));
    let contents = document.to_string();
    let original = permissions.as_ref().map(|_| source);
    Ok(move || {
        write_config_atomically(&path, contents.as_bytes(), permissions, original.as_deref())
    })
}

fn editable_user_config(path: PathBuf) -> io::Result<(PathBuf, String, Option<fs::Permissions>)> {
    // Follow the same file as the resolver when the user links their configuration.
    match fs::canonicalize(&path) {
        Ok(target) => {
            let source = fs::read_to_string(&target)?;
            let permissions = fs::metadata(&target)?.permissions();
            Ok((target, source, Some(permissions)))
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            // A dangling link is an existing configuration entry, not a new file.
            if fs::symlink_metadata(&path).is_ok() {
                return Err(error);
            }
            Ok((path, format!("version = {SCHEMA_VERSION}\n"), None))
        }
        Err(error) => Err(error),
    }
}

/// Create missing configuration or state directories with owner-only permissions on Unix.
pub fn create_private_directories(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.recursive(true).create(path)
}

/// Check that a Linux directory has group-only extra writes and no access ACL.
#[cfg(unix)]
pub fn private_group_dir(fd: impl std::os::fd::AsFd, uid: u32) -> Option<()> {
    use rustix::{fs as unix, io::Errno};
    let stat = unix::fstat(&fd).ok()?;
    let local_owner = cfg!(target_os = "linux") && uid != 0 && stat.st_uid == uid;
    let group_write = stat.st_mode & 0o022 == 0o020;
    let acl = || unix::fgetxattr_query(fd, "system.posix_acl_access");
    (local_owner && group_write && acl() == Err(Errno::NODATA)).then_some(())?;
    // Administrators must keep local GIDs unique across account sources.
    let passwd = fs::read_to_string("/etc/passwd").ok()?;
    let group = fs::read_to_string("/etc/group").ok()?;
    let mut users = passwd.lines().filter_map(|line| {
        let mut fields = line.split(':');
        let [name, _, owner, primary] = std::array::from_fn(|_| fields.next().unwrap_or_default());
        (primary.parse() == Ok(stat.st_gid)).then_some((name, owner))
    });
    let (name, owner) = users.next()?;
    let mut groups = group.lines().filter_map(|line| {
        let mut fields = line.splitn(4, ':');
        let (name, id, members) = (fields.next()?, fields.nth(1)?, fields.next()?);
        (id.parse() == Ok(stat.st_gid)).then_some((name, members))
    });
    let (group_name, members) = groups.next()?;
    let sole_owner = owner.parse() == Ok(uid) && users.next().is_none();
    let private_group = !name.is_empty() && group_name == name && groups.next().is_none();
    (sole_owner && private_group && (members.is_empty() || members == name)).then_some(())
}

fn write_config_atomically(
    path: &Path,
    bytes: &[u8],
    permissions: Option<fs::Permissions>,
    original: Option<&str>,
) -> io::Result<()> {
    publish_atomically(path, bytes, permissions, |staged| {
        publish_user_config_if_current(path, original, || fs::rename(staged, path))
    })
}

fn publish_atomically(
    path: &Path,
    bytes: &[u8],
    permissions: Option<fs::Permissions>,
    publish: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<()> {
    use io::Write as _;

    let parent = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Invalid configuration path"))?;
    create_private_directories(parent)?;
    let staged = path.with_extension(format!("new-{}", std::process::id()));
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&staged)?;
    let write = (|| {
        if let Some(permissions) = permissions {
            file.set_permissions(permissions)?;
        }
        file.write_all(bytes)?;
        file.sync_all()?;
        publish(&staged)
    })();
    if write.is_err() {
        let _ = fs::remove_file(staged);
    }
    write
}

/// Publish staged user configuration only if its source is still current.
/// Unix locks the config directory. Windows uses a stable lock file in the
/// protected LocalAppData store so replacing the config cannot release it.
pub fn publish_user_config_if_current(
    path: &Path,
    original: Option<&str>,
    publish: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (path, original, publish);
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Publishing staged configuration requires locking.",
        ))
    }
    #[cfg(any(unix, windows))]
    {
        #[cfg(unix)]
        let _guard = {
            let parent = path.parent().ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidInput, "Invalid configuration path")
            })?;
            let directory = fs::File::open(parent)?;
            directory.lock()?;
            directory
        };
        #[cfg(windows)]
        let state = {
            let path = windows_worker_state_directory().ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    "Missing protected LocalAppData directory",
                )
            })?;
            protected_file::open_directory(&path, true)
                .map_err(io::Error::other)?
                .ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::NotFound,
                        "Missing protected LocalAppData directory",
                    )
                })?
        };
        #[cfg(windows)]
        let _guard = protected_file::lock_file(&state, "user-config.lock").map_err(|error| {
            if matches!(error, CredentialError::EnrollmentBusy) {
                io::Error::new(io::ErrorKind::WouldBlock, error)
            } else {
                io::Error::other(error)
            }
        })?;
        let current = match fs::read_to_string(path) {
            Ok(contents) => Some(contents),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        };
        if current.as_deref() != original {
            return Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                "User configuration changed while preparing the update. Review it and retry.",
            ));
        }
        publish()
    }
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

#[cfg(all(test, unix))]
#[test]
fn saving_worker_display_name_rejects_a_stale_configuration() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("worker.toml");
    fs::write(&path, "version = 1\n").unwrap();
    let save = prepare_worker_display_name(path.clone(), "Desk").unwrap();
    let current = "version = 1\n[worker]\nheartbeat_ms = 1500\n";
    fs::write(&path, current).unwrap();

    assert_eq!(save().unwrap_err().kind(), io::ErrorKind::WouldBlock);
    assert_eq!(fs::read_to_string(&path).unwrap(), current);
    save_worker_display_name(path.clone(), "Desk").unwrap();
    let saved = fs::read_to_string(path).unwrap();
    assert!(saved.contains("heartbeat_ms = 1500"));
    assert!(saved.contains("display_name = \"Desk\""));
}
