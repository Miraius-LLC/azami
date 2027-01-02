use std::env;
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::num::NonZeroU16;
use std::path::{Path, PathBuf};

use azami_config::{
    DeliveryInputTiming, SYSTEM_CONFIG_PATH, ServerCredentialLifetimes, ServerFileConfig,
    user_config_path,
};
use secrecy::SecretString;

const DEFAULT_LISTEN: &str = "127.0.0.1:7420";
const DEFAULT_HEALTH_PORT: u16 = 7421;
pub(crate) const DEFAULT_DATABASE_URL: &str = "sqlite://azami.db?mode=rwc";
pub(crate) type TokenHash = [u8; 32];

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum ConfigurationIssue {
    #[error("Remove the retired setting {0} from the Server TOML. Use approval codes to enroll.")]
    RetiredSetting(&'static str),
    #[error(transparent)]
    RetiredTlsCa(#[from] azami_config::RetiredServerTlsCa),
    #[error("Unset the retired environment variable {0}. Use approval codes to enroll.")]
    RetiredEnvironment(&'static str),
    #[error("Configure both tls_cert and tls_key (or AZAMI_TLS_CERT and AZAMI_TLS_KEY).")]
    TlsPair,
    #[error("Could not load tls_cert and tls_key. Check the PEM files and their permissions.")]
    TlsFiles,
    #[error("Set enrollment_admin.https_origin to the public HTTPS origin used by requesters.")]
    EnrollmentOrigin,
    #[error(
        "Set enrollment_admin.bootstrap_sha256 to the 64-digit hexadecimal SHA-256 digest of the separate bootstrap credential."
    )]
    EnrollmentBootstrap,
    #[error(
        "Set enrollment_admin.runtime_directory to a canonical absolute directory owned by the Server account with mode 0700. Shorten it if the enrollment socket path exceeds the OS limit. For the release image, mount a writable tmpfs there with uid=10001,gid=10001,mode=0700."
    )]
    EnrollmentDirectory,
    #[error("Supply the enrollment deployment file with --config or AZAMI_CONFIG.")]
    EnrollmentDeployment,
    #[error("Local enrollment administration requires Linux or macOS.")]
    EnrollmentPlatform,
    #[error("Code enrollment and recovery require an enrollment_admin table.")]
    EnrollmentAuthority,
}

#[derive(Debug, thiserror::Error)]
#[error("{}", .0.iter().map(ToString::to_string).collect::<Vec<_>>().join(" "))]
pub struct ServerConfigurationError(Vec<ConfigurationIssue>);

pub struct Config {
    pub(crate) formation_notice_renderer: Option<crate::FormationNoticeRenderer>,
    deployment_file: Option<PathBuf>,
    database_url_from_environment: bool,
    listen: String,
    bind_address: Option<IpAddr>,
    port: Option<NonZeroU16>,
    health_port: u16,
    pub(crate) require_postgres: bool,
    pub(crate) database_url: Option<SecretString>,
    pub(crate) tls: Option<(PathBuf, PathBuf)>,
    pub(crate) issues: Vec<ConfigurationIssue>,
    pub(crate) enrollment_configured: bool,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub(crate) enrollment_runtime_directory: Option<PathBuf>,
    enrollment_code_key: Option<TokenHash>,
    pub(crate) enrollment_admin: Option<EnrollmentAdmin>,
    pub(crate) enrollment_recovery_required: bool,
    credential_lifetimes: ServerCredentialLifetimes,
    pub(crate) formation_entry_capacity: Option<std::num::NonZeroUsize>,
    worker_lease_timeout: std::time::Duration,
    pub(crate) delivery_input_timing: DeliveryInputTiming,
    pub(crate) report_header: Option<crate::ReportHeaderRenderer>,
    pub(crate) window_task_notice_renderer: Option<WindowTaskNoticeRenderer>,
}

impl Config {
    /// Set the product catalog renderer used for direct Report headers.
    pub fn with_report_header(mut self, renderer: crate::ReportHeaderRenderer) -> Self {
        self.report_header = Some(renderer);
        self
    }
}

/// Render a same-Team notice in the product's communication catalog.
pub use azami_storage::messages::WindowTaskNoticeRenderer;

pub(crate) struct EnrollmentAdmin {
    pub(crate) origin: String,
    pub(crate) bootstrap: TokenHash,
}

#[derive(Debug, thiserror::Error)]
#[error("Could not generate the enrollment code key")]
struct EnrollmentKeyGeneration;

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum ListenerConfigError {
    #[error("Configure {0} with a port from 1 to 65535")]
    InvalidPort(&'static str),
    #[error("The API and health checks both use port {0}")]
    PortConflict(u16),
}

impl From<ListenerConfigError> for io::Error {
    fn from(error: ListenerConfigError) -> Self {
        Self::new(io::ErrorKind::InvalidInput, error)
    }
}

/// A port that startup could not bind because a process already listens on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ListenerInUse {
    #[error("API port {0} is already in use")]
    Api(u16),
    #[error("Health check port {0} is already in use")]
    Health(u16),
    #[error("Another Server already uses health check port {0}")]
    AnotherServer(u16),
}

impl From<ListenerInUse> for io::Error {
    fn from(error: ListenerInUse) -> Self {
        Self::new(io::ErrorKind::AddrInUse, error)
    }
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn env_value(name: &'static str) -> io::Result<Option<String>> {
    match env::var(name) {
        Ok(value) => Ok(Some(value)),
        Err(env::VarError::NotPresent) => Ok(None),
        Err(env::VarError::NotUnicode(_)) => Err(invalid(name)),
    }
}

fn parse_port(setting: &'static str, value: &str) -> io::Result<NonZeroU16> {
    value
        .parse()
        .map_err(|_| ListenerConfigError::InvalidPort(setting).into())
}

impl Config {
    /// Connect the product's localized text renderer at the assembly boundary.
    pub fn set_formation_notice_renderer(&mut self, renderer: crate::FormationNoticeRenderer) {
        self.formation_notice_renderer = Some(renderer);
    }

    /// Supply localized text for confirmed losses of seated windows.
    #[must_use]
    pub fn with_window_task_notice_renderer(mut self, render: WindowTaskNoticeRenderer) -> Self {
        self.window_task_notice_renderer = Some(render);
        self
    }

    /// Read layered TOML, then apply environment and explicit listener overrides.
    pub fn load(
        path: Option<&Path>,
        listen: Option<String>,
        bind_address: Option<IpAddr>,
    ) -> io::Result<Self> {
        let mut config = Self::load_for_startup(path, listen, bind_address)?;
        config.reject_configuration_issues()?;
        Ok(config)
    }

    /// Read configuration for a startup check that can report related issues together.
    pub fn load_for_startup(
        path: Option<&Path>,
        listen: Option<String>,
        bind_address: Option<IpAddr>,
    ) -> io::Result<Self> {
        let explicit_path = match path {
            Some(path) => Some(path.to_owned()),
            None => env_value("AZAMI_CONFIG")?.map(PathBuf::from),
        };
        let xdg = env::var_os("XDG_CONFIG_HOME");
        let home = env::var_os("HOME");
        let user = user_config_path(
            xdg.as_deref().map(Path::new),
            home.as_deref().map(Path::new),
        );
        let file = ServerFileConfig::load_layers(
            Path::new(SYSTEM_CONFIG_PATH),
            user.as_deref(),
            explicit_path.as_deref(),
        )
        .map_err(|error| {
            if error
                .get_ref()
                .is_some_and(|source| source.is::<azami_config::RetiredServerTlsCa>())
            {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    ServerConfigurationError(vec![ConfigurationIssue::RetiredTlsCa(
                        azami_config::RetiredServerTlsCa,
                    )]),
                )
            } else {
                error
            }
        })?;
        let mut config = Self::resolve_settings(file, listen, bind_address, env_value)?;
        config.deployment_file = explicit_path;
        Ok(config)
    }

    pub(crate) fn reject_configuration_issues(&mut self) -> io::Result<()> {
        if self.issues.is_empty() {
            return Ok(());
        }
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            ServerConfigurationError(std::mem::take(&mut self.issues)),
        ))
    }

    /// The deployment file selected by the command line or AZAMI_CONFIG.
    #[must_use]
    pub fn deployment_file(&self) -> Option<&Path> {
        self.deployment_file.as_deref()
    }

    pub(crate) fn startup_enrollment_code_key(&self) -> io::Result<Option<TokenHash>> {
        if self.tls.is_none() || self.enrollment_authority().is_none() {
            return Ok(None);
        }
        if let Some(key) = self.enrollment_code_key {
            return Ok(Some(key));
        }
        let mut key = [0; 32];
        getrandom::fill(&mut key).map_err(|_| io::Error::other(EnrollmentKeyGeneration))?;
        Ok(Some(key))
    }

    /// The HTTPS origin served by the private enrollment administration endpoint.
    pub fn enrollment_admin_origin(&self) -> Option<&str> {
        self.enrollment_admin
            .as_ref()
            .map(|admin| admin.origin.as_str())
    }

    pub(crate) fn enrollment_authority(&self) -> Option<TokenHash> {
        self.enrollment_admin.as_ref().map(|admin| admin.bootstrap)
    }

    /// Whether the original server environment supplied the Ledger URL.
    #[must_use]
    pub fn database_url_from_environment(&self) -> bool {
        self.database_url_from_environment
    }

    #[cfg(test)]
    pub(crate) fn resolve(
        file: ServerFileConfig,
        listen: Option<String>,
        bind_address: Option<IpAddr>,
        env: impl Fn(&'static str) -> io::Result<Option<String>>,
    ) -> io::Result<Self> {
        let mut config = Self::resolve_settings(file, listen, bind_address, env)?;
        config.reject_configuration_issues()?;
        Ok(config)
    }

    fn resolve_settings(
        file: ServerFileConfig,
        listen: Option<String>,
        bind_address: Option<IpAddr>,
        env: impl Fn(&'static str) -> io::Result<Option<String>>,
    ) -> io::Result<Self> {
        use ConfigurationIssue as Issue;

        let port = env("PORT")?
            .as_deref()
            .map(|value| parse_port("PORT", value))
            .transpose()?;
        let listen = listen
            .or(env("AZAMI_LISTEN")?)
            .or(file.listen)
            .unwrap_or_else(|| DEFAULT_LISTEN.to_owned());
        let health_port = env("AZAMI_HEALTH_PORT")?
            .as_deref()
            .map(|value| parse_port("AZAMI_HEALTH_PORT", value))
            .transpose()?
            .map(NonZeroU16::get)
            .or(file.health_port)
            .unwrap_or(DEFAULT_HEALTH_PORT);
        if health_port == 0 {
            return Err(ListenerConfigError::InvalidPort("health_port").into());
        }
        let cert = env("AZAMI_TLS_CERT")?.map(PathBuf::from).or(file.tls_cert);
        let key = env("AZAMI_TLS_KEY")?.map(PathBuf::from).or(file.tls_key);
        let mut issues = Vec::new();
        let tls = match (cert, key) {
            (Some(cert), Some(key)) => Some((cert, key)),
            (None, None) => None,
            _ => {
                issues.push(Issue::TlsPair);
                None
            }
        };
        for (name, present) in [
            ("client_token_sha256", file.client_token_sha256.is_some()),
            ("worker_token_sha256", file.worker_token_sha256.is_some()),
            (
                "worker_pairing_link_ttl_ms",
                file.worker_pairing_link_ttl_ms.is_some(),
            ),
        ] {
            if present {
                issues.push(Issue::RetiredSetting(name));
            }
        }
        for name in ["AZAMI_CLIENT_TOKEN_SHA256", "AZAMI_WORKER_TOKEN_SHA256"] {
            if env(name)?.is_some() {
                issues.push(Issue::RetiredEnvironment(name));
            }
        }
        let enrollment_configured = file.enrollment_admin.is_some();
        let enrollment_runtime_directory = file
            .enrollment_admin
            .as_ref()
            .and_then(|admin| admin.runtime_directory.as_ref())
            .filter(|directory| directory.is_absolute())
            .cloned();
        if enrollment_configured && enrollment_runtime_directory.is_none() {
            issues.push(Issue::EnrollmentDirectory);
        }
        let enrollment_admin = file
            .enrollment_admin
            .and_then(|admin| resolve_enrollment(*admin, &mut issues));
        let enrollment_code_key = file
            .enrollment_code_key
            .map(|value| {
                let mut key = [0; 32];
                hex::decode_to_slice(value, &mut key).map_err(|_| {
                    invalid("The enrollment code key must be 64 hexadecimal digits")
                })?;
                Ok::<_, io::Error>(key)
            })
            .transpose()?;
        let enrollment_recovery_required = file.enrollment_recovery_required.unwrap_or(false);
        let enrollment_required = enrollment_code_key.is_some() || enrollment_recovery_required;
        if enrollment_required && !enrollment_configured {
            issues.push(Issue::EnrollmentAuthority);
        }
        if (enrollment_required || enrollment_configured)
            && tls.is_none()
            && !issues.contains(&Issue::TlsPair)
        {
            issues.push(Issue::TlsPair);
        }
        let database_url_override = env("AZAMI_DATABASE_URL")?;
        let database_url_from_environment = database_url_override.is_some();
        let database_url = database_url_override
            .or(file.database_url)
            .map(SecretString::from);
        let require_postgres = match env("AZAMI_REQUIRE_POSTGRES")?.as_deref() {
            None | Some("0") => false,
            Some("1") => true,
            Some(_) => return Err(invalid("AZAMI_REQUIRE_POSTGRES must be 0 or 1")),
        };
        let credential_lifetimes =
            ServerCredentialLifetimes::resolve(file.member_credential_ttl_ms).ok_or_else(|| {
                invalid("A server credential lifetime is outside its supported range")
            })?;
        Ok(Self {
            deployment_file: None,
            formation_notice_renderer: None,
            database_url_from_environment,
            listen,
            bind_address,
            port,
            health_port,
            require_postgres,
            database_url,
            tls,
            issues,
            enrollment_configured,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            enrollment_runtime_directory,
            enrollment_code_key,
            enrollment_admin,
            enrollment_recovery_required,
            credential_lifetimes,
            formation_entry_capacity: file.formation_entry_capacity,
            report_header: None,
            window_task_notice_renderer: None,
            worker_lease_timeout: azami_config::worker_lease_timeout(file.worker_lease_timeout_ms),
            delivery_input_timing: DeliveryInputTiming::resolve(
                file.delivery_input_lease_ms,
                file.delivery_input_grace_ms,
            )
            .ok_or_else(|| invalid("Delivery input timing is outside its supported range"))?,
        })
    }

    /// Credential lifetimes for the server's enrollment and issuance services.
    pub fn credential_lifetimes(&self) -> ServerCredentialLifetimes {
        self.credential_lifetimes
    }

    pub(crate) fn worker_lease_timeout(&self) -> std::time::Duration {
        self.worker_lease_timeout
    }

    pub(crate) fn health_address(&self) -> SocketAddr {
        (Ipv4Addr::LOCALHOST, self.health_port).into()
    }

    pub(crate) async fn api_addresses(&self) -> io::Result<Vec<SocketAddr>> {
        let (host, configured_port) = self.listen.rsplit_once(':').ok_or_else(|| {
            // Without a host, adding only a port would not correct the value.
            if self.listen.is_empty() || self.listen.parse::<u16>().is_ok() {
                invalid("Configure the API listener with an address and port")
            } else {
                ListenerConfigError::InvalidPort("listen").into()
            }
        })?;
        let port = match self.port {
            Some(port) => port.get(),
            None => parse_port("listen", configured_port)?.get(),
        };
        if let Some(ip) = self.bind_address {
            return Ok(vec![SocketAddr::new(ip, port)]);
        }
        let host = host
            .strip_prefix('[')
            .and_then(|host| host.strip_suffix(']'))
            .unwrap_or(host);
        Ok(tokio::net::lookup_host((host, port))
            .await
            .map_err(|_| invalid("Could not resolve the API listener address"))?
            .collect())
    }
}

fn resolve_enrollment(
    admin: azami_config::EnrollmentAdminConfig,
    issues: &mut Vec<ConfigurationIssue>,
) -> Option<EnrollmentAdmin> {
    use ConfigurationIssue as Issue;

    if !cfg!(any(target_os = "linux", target_os = "macos")) {
        issues.push(Issue::EnrollmentPlatform);
    }
    let origin = admin
        .https_origin
        .as_deref()
        .and_then(azami_config::canonical_worker_origin)
        .filter(|origin| origin.starts_with("https://"));
    if origin.is_none() {
        issues.push(Issue::EnrollmentOrigin);
    }
    let bootstrap = admin.bootstrap_sha256.as_deref().and_then(|value| {
        let mut hash = [0; 32];
        hex::decode_to_slice(value, &mut hash).ok().map(|()| hash)
    });
    if bootstrap.is_none() {
        issues.push(Issue::EnrollmentBootstrap);
    }
    Some(EnrollmentAdmin {
        origin: origin?,
        bootstrap: bootstrap?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deployment_overrides_credential_lifetimes_within_the_bounds() {
        let defaults = Config::resolve(ServerFileConfig::default(), None, None, |_| Ok(None))
            .unwrap()
            .credential_lifetimes();
        assert_eq!(defaults.member_credential().as_secs(), 30 * 60);

        let file = ServerFileConfig {
            member_credential_ttl_ms: Some(1000),
            ..ServerFileConfig::default()
        };
        let config = Config::resolve(file, None, None, |_| Ok(None)).unwrap();
        assert_eq!(
            config
                .credential_lifetimes()
                .member_credential()
                .as_millis(),
            1000
        );

        for ttl in [0, 7_200_001] {
            let file = ServerFileConfig {
                member_credential_ttl_ms: Some(ttl),
                ..ServerFileConfig::default()
            };
            assert!(Config::resolve(file, None, None, |_| Ok(None)).is_err());
        }
    }

    #[test]
    fn worker_lease_uses_the_server_deployment_file_or_shared_default() {
        let directory =
            std::env::temp_dir().join(format!("azami-server-worker-lease-{}", std::process::id()));
        std::fs::create_dir(&directory).unwrap();
        let system = directory.join("system.toml");
        let deployment = directory.join("deployment.toml");
        std::fs::write(&deployment, "worker_lease_timeout_ms = 12500").unwrap();

        let default_file = ServerFileConfig::load_layers(&system, None, None);
        let deployed_file = ServerFileConfig::load_layers(&system, None, Some(&deployment));
        std::fs::remove_file(&deployment).unwrap();
        std::fs::remove_dir(&directory).unwrap();

        let defaults = Config::resolve(default_file.unwrap(), None, None, |_| Ok(None)).unwrap();
        assert_eq!(defaults.worker_lease_timeout().as_millis(), 20_000);

        let deployed = Config::resolve(deployed_file.unwrap(), None, None, |_| Ok(None)).unwrap();
        assert_eq!(deployed.worker_lease_timeout().as_millis(), 12_500);
    }

    #[test]
    fn static_credentials_are_rejected_without_exposing_their_values() {
        for name in ["AZAMI_CLIENT_TOKEN_SHA256", "AZAMI_WORKER_TOKEN_SHA256"] {
            for value in ["", "fixture-private-value"] {
                let result = Config::resolve(ServerFileConfig::default(), None, None, |key| {
                    Ok((key == name).then(|| value.to_owned()))
                });
                let error = result.err().expect("retired settings must fail");
                assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
                assert!(error.get_ref().unwrap().is::<ServerConfigurationError>());
                assert!(!error.to_string().contains("fixture-private-value"));
            }
        }
        for file in [
            ServerFileConfig {
                worker_pairing_link_ttl_ms: Some(2_000),
                ..ServerFileConfig::default()
            },
            ServerFileConfig {
                client_token_sha256: Some("fixture-private-value".into()),
                ..ServerFileConfig::default()
            },
            ServerFileConfig {
                worker_token_sha256: Some("fixture-private-value".into()),
                ..ServerFileConfig::default()
            },
        ] {
            let error = Config::resolve(file, None, None, |_| Ok(None))
                .err()
                .unwrap();
            assert!(error.get_ref().unwrap().is::<ServerConfigurationError>());
            assert!(!error.to_string().contains("fixture-private-value"));
        }
    }

    #[test]
    fn server_settings_preserve_file_layers_and_environment_overrides() {
        let directory =
            std::env::temp_dir().join(format!("azami-server-config-layers-{}", std::process::id()));
        std::fs::create_dir(&directory).unwrap();
        let system = directory.join("system.toml");
        let user = directory.join("user.toml");
        let deployment = directory.join("deployment.toml");
        std::fs::write(&system, "listen = 'localhost:7100'\nhealth_port = 7101").unwrap();
        std::fs::write(
            &user,
            "version = 1\nlang = 'ja'\n[server]\nlisten = '127.0.0.1:7200'",
        )
        .unwrap();
        std::fs::write(
            &deployment,
            "listen = 'localhost:7300'\nmember_credential_ttl_ms = 1000",
        )
        .unwrap();

        let defaults = ServerFileConfig::load_layers(&system, None, None).unwrap();
        assert_eq!(defaults.listen.as_deref(), Some("localhost:7100"));
        let global = ServerFileConfig::load_layers(&system, Some(&user), None).unwrap();
        assert_eq!(global.listen.as_deref(), Some("127.0.0.1:7200"));

        let file = ServerFileConfig::load_layers(&system, Some(&user), Some(&deployment)).unwrap();
        assert_eq!(file.listen.as_deref(), Some("localhost:7300"));
        let config = Config::resolve(file, None, None, |key| {
            Ok((key == "AZAMI_LISTEN").then(|| "localhost:7400".to_owned()))
        })
        .unwrap();
        assert_eq!(config.listen, "localhost:7400");
        assert_eq!(config.health_port, 7101);
        assert_eq!(
            config
                .credential_lifetimes()
                .member_credential()
                .as_millis(),
            1000
        );

        std::fs::write(
            &deployment,
            "client_token_sha256 = ['fixture-private-value']",
        )
        .unwrap();
        let error = ServerFileConfig::load_layers(&system, Some(&user), Some(&deployment))
            .err()
            .unwrap();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        assert!(
            error.to_string().contains("deployment.toml:1:23: "),
            "{error}"
        );
        assert!(!format!("{error:?} {error}").contains("fixture-private-value"));
        for path in [system, user, deployment] {
            std::fs::remove_file(path).unwrap();
        }
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn container_policy_refuses_sqlite_but_direct_install_accepts_it() {
        for (container, expected_error) in [(true, true), (false, false)] {
            let mut config = Config::resolve(ServerFileConfig::default(), None, None, |name| {
                Ok(match name {
                    "AZAMI_DATABASE_URL" => Some("sqlite://ledger.db?mode=rwc".into()),
                    "AZAMI_REQUIRE_POSTGRES" if container => Some("1".into()),
                    _ => None,
                })
            })
            .unwrap();
            let result = super::super::database_url(&mut config, false);
            assert_eq!(result.is_err(), expected_error, "container={container}");
        }
    }

    #[tokio::test]
    async fn runtime_port_overrides_listen_flag_without_changing_health_port() {
        let file = ServerFileConfig {
            listen: Some("127.0.0.1:8120".to_owned()),
            health_port: Some(8121),
            ..ServerFileConfig::default()
        };
        let config = Config::resolve(file, Some("[::1]:8220".into()), None, |name| {
            Ok(match name {
                "PORT" => Some("8320".into()),
                "AZAMI_LISTEN" => Some("0.0.0.0:8420".into()),
                _ => None,
            })
        })
        .unwrap();
        assert_eq!(
            config.api_addresses().await.unwrap(),
            ["[::1]:8320".parse::<SocketAddr>().unwrap()]
        );
        assert_eq!(config.health_address().port(), 8121);
    }

    #[tokio::test]
    async fn address_only_override_preserves_configured_port() {
        let file = ServerFileConfig {
            listen: Some("127.0.0.1:8120".to_owned()),
            health_port: Some(8121),
            ..ServerFileConfig::default()
        };
        let config =
            Config::resolve(file, None, Some(Ipv4Addr::UNSPECIFIED.into()), |_| Ok(None)).unwrap();
        assert_eq!(
            config.api_addresses().await.unwrap(),
            ["0.0.0.0:8120".parse::<SocketAddr>().unwrap()]
        );
        assert_eq!(config.health_address().port(), 8121);
    }

    #[tokio::test]
    async fn only_a_listener_host_without_a_port_is_a_port_problem() {
        for (listen, port_problem) in [
            ("localhost", true),
            ("localhost:", true),
            ("[::1]", true),
            ("7420", false),
            ("", false),
        ] {
            let config = Config::resolve(
                ServerFileConfig::default(),
                Some(listen.into()),
                None,
                |_| Ok(None),
            )
            .unwrap();
            let error = config.api_addresses().await.unwrap_err();
            assert_eq!(
                error
                    .get_ref()
                    .and_then(|error| error.downcast_ref::<ListenerConfigError>())
                    == Some(&ListenerConfigError::InvalidPort("listen")),
                port_problem,
                "{listen}"
            );
        }
    }

    #[test]
    fn invalid_runtime_ports_are_rejected() {
        for value in ["0", "65536", "invalid"] {
            assert_eq!(
                parse_port("PORT", value)
                    .unwrap_err()
                    .get_ref()
                    .and_then(|error| error.downcast_ref::<ListenerConfigError>()),
                Some(&ListenerConfigError::InvalidPort("PORT"))
            );
        }
    }
}
