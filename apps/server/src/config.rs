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

#[derive(Clone, Copy, Default)]
pub(crate) struct TokenHashes {
    pub(crate) client: Option<TokenHash>,
    pub(crate) worker: Option<TokenHash>,
}

impl TokenHashes {
    pub(crate) fn is_empty(&self) -> bool {
        self.client.is_none() && self.worker.is_none()
    }
}

#[derive(Debug, thiserror::Error)]
#[error(
    "Static Client and Worker credentials are retired. Remove client_token_sha256, worker_token_sha256, and worker_pairing_link_ttl_ms, unset AZAMI_CLIENT_TOKEN_SHA256 and AZAMI_WORKER_TOKEN_SHA256, then register with approval codes."
)]
struct RetiredStaticCredentials;

fn parse_token_hash(value: Option<String>) -> io::Result<Option<TokenHash>> {
    value
        .map(|value| {
            let mut hash = [0; 32];
            hex::decode_to_slice(value, &mut hash)
                .map_err(|_| invalid("A bearer token hash must be 64 hexadecimal digits"))?;
            Ok(hash)
        })
        .transpose()
}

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
    tls_ca: Option<PathBuf>,
    pub(crate) token_hashes: TokenHashes,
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
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub(crate) runtime_directory: PathBuf,
    pub(crate) origin: String,
    pub(crate) bootstrap: TokenHash,
}

#[derive(Debug, thiserror::Error)]
#[error("Could not generate the enrollment code key")]
struct EnrollmentKeyGeneration;

#[derive(Debug, PartialEq, Eq)]
pub enum ListenerConfigError {
    InvalidPort,
    PortConflict,
}

impl ListenerConfigError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidPort => "invalid_port",
            Self::PortConflict => "port_conflict",
        }
    }
}

impl std::fmt::Display for ListenerConfigError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::InvalidPort => "Configure a port from 1 to 65535",
            Self::PortConflict => "The API and health ports must differ",
        })
    }
}

impl std::error::Error for ListenerConfigError {}

impl From<ListenerConfigError> for io::Error {
    fn from(error: ListenerConfigError) -> Self {
        Self::new(io::ErrorKind::InvalidInput, error)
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

fn parse_port(value: &str) -> io::Result<NonZeroU16> {
    value
        .parse()
        .map_err(|_| ListenerConfigError::InvalidPort.into())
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
        )?;
        let mut config = Self::resolve(file, listen, bind_address, env_value)?;
        config.deployment_file = explicit_path;
        Ok(config)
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
        match &self.enrollment_admin {
            Some(admin) => Some(admin.bootstrap),
            None => self.token_hashes.client,
        }
    }

    /// Whether the original server environment supplied the Ledger URL.
    #[must_use]
    pub fn database_url_from_environment(&self) -> bool {
        self.database_url_from_environment
    }

    /// Public CA file selected for provisioning Workers.
    pub fn tls_ca(&self) -> Option<&Path> {
        self.tls_ca.as_deref()
    }

    fn resolve(
        file: ServerFileConfig,
        listen: Option<String>,
        bind_address: Option<IpAddr>,
        env: impl Fn(&'static str) -> io::Result<Option<String>>,
    ) -> io::Result<Self> {
        let port = env("PORT")?.as_deref().map(parse_port).transpose()?;
        let listen = listen
            .or(env("AZAMI_LISTEN")?)
            .or(file.listen)
            .unwrap_or_else(|| DEFAULT_LISTEN.to_owned());
        let health_port = env("AZAMI_HEALTH_PORT")?
            .as_deref()
            .map(parse_port)
            .transpose()?
            .map(NonZeroU16::get)
            .or(file.health_port)
            .unwrap_or(DEFAULT_HEALTH_PORT);
        if health_port == 0 {
            return Err(ListenerConfigError::InvalidPort.into());
        }
        let cert = env("AZAMI_TLS_CERT")?.map(PathBuf::from).or(file.tls_cert);
        let key = env("AZAMI_TLS_KEY")?.map(PathBuf::from).or(file.tls_key);
        let tls = match (cert, key) {
            (Some(cert), Some(key)) => Some((cert, key)),
            (None, None) => None,
            _ => return Err(invalid("Configure both the TLS certificate and key")),
        };
        if env("AZAMI_CLIENT_TOKEN_SHA256")?.is_some()
            || env("AZAMI_WORKER_TOKEN_SHA256")?.is_some()
            || file.client_token_sha256.is_some()
            || file.worker_token_sha256.is_some()
            || file.worker_pairing_link_ttl_ms.is_some()
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                RetiredStaticCredentials,
            ));
        }
        let token_hashes = TokenHashes::default();
        let enrollment_admin = file.enrollment_admin.map(|admin| {
            if !cfg!(any(target_os = "linux", target_os = "macos")) {
                return Err(invalid("Local enrollment administration requires Linux or macOS"));
            }
            let origin = azami_config::canonical_worker_origin(&admin.https_origin)
                .filter(|origin| origin.starts_with("https://"))
                .ok_or_else(|| invalid("Set enrollment_admin.https_origin to the public HTTPS origin"))?;
            if !admin.runtime_directory.is_absolute() || tls.is_none() {
                return Err(invalid("Local enrollment administration requires TLS and an absolute runtime directory"));
            }
            let bootstrap = parse_token_hash(Some(admin.bootstrap_sha256))?
                .ok_or_else(|| invalid("Set enrollment_admin.bootstrap_sha256"))?;
            Ok(EnrollmentAdmin {
                #[cfg(any(target_os = "linux", target_os = "macos"))]
                runtime_directory: admin.runtime_directory,
                origin,
                bootstrap,
            })
        }).transpose()?;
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
        if (enrollment_code_key.is_some() || enrollment_recovery_required)
            && (tls.is_none() || enrollment_admin.is_none())
        {
            return Err(invalid(
                "Code enrollment and recovery require TLS and a configured enrollment authority",
            ));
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
        let credential_lifetimes = ServerCredentialLifetimes::resolve(
            file.member_credential_ttl_ms,
            file.worker_pairing_link_ttl_ms,
        )
        .ok_or_else(|| invalid("A server credential lifetime is outside its supported range"))?;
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
            tls_ca: file.tls_ca,
            token_hashes,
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
        let (host, configured_port) = self
            .listen
            .rsplit_once(':')
            .ok_or_else(|| invalid("Configure the API listener with an address and port"))?;
        let port = match self.port {
            Some(port) => port.get(),
            None => parse_port(configured_port)?.get(),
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

        for file in [
            ServerFileConfig {
                member_credential_ttl_ms: Some(0),
                ..ServerFileConfig::default()
            },
            ServerFileConfig {
                worker_pairing_link_ttl_ms: Some(7_200_001),
                ..ServerFileConfig::default()
            },
        ] {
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
                assert!(error.get_ref().unwrap().is::<RetiredStaticCredentials>());
                assert!(!error.to_string().contains("fixture-private-value"));
            }
        }
        for file in [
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
            assert!(error.get_ref().unwrap().is::<RetiredStaticCredentials>());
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
            error
                .to_string()
                .starts_with("Invalid server TOML settings at byte ")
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

    #[test]
    fn invalid_runtime_ports_are_rejected() {
        for value in ["0", "65536", "invalid"] {
            assert_eq!(
                parse_port(value)
                    .unwrap_err()
                    .get_ref()
                    .and_then(|error| error.downcast_ref::<ListenerConfigError>()),
                Some(&ListenerConfigError::InvalidPort)
            );
        }
    }
}
