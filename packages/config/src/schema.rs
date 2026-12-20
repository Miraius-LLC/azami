use std::{
    collections::BTreeMap,
    net::SocketAddr,
    num::{NonZeroU16, NonZeroU64, NonZeroUsize},
    path::PathBuf,
    time::Duration,
};

use serde::{Deserialize, Deserializer, Serialize, de};
use url::Url;

/// Global settings from the versioned system file.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SystemConfig {
    #[serde(rename = "version")]
    _version: i64,
    #[serde(default, deserialize_with = "deserialize_origin")]
    pub server_url: Option<Url>,
    pub server: Option<ServerConfig>,
    pub client: Option<ClientConfig>,
    pub delivery: Option<DeliveryConfig>,
    #[serde(default)]
    pub language: LanguagePolicy,
    #[serde(default)]
    pub formation: FormationSelection,
    #[serde(default)]
    pub guidance: Guidance,
    #[serde(default)]
    pub shipping: ShippingDefaults,
}

/// Configurable settings from a versioned user file.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UserConfig {
    #[serde(rename = "version")]
    _version: i64,
    pub lang: Option<String>,
    #[serde(default, deserialize_with = "deserialize_origin")]
    pub server_url: Option<Url>,
    pub server: Option<ServerConfig>,
    pub client: Option<ClientConfig>,
    pub delivery: Option<DeliveryConfig>,
    #[serde(default)]
    pub language: LanguagePolicy,
    #[serde(default)]
    pub formation: FormationSelection,
    #[serde(default)]
    pub guidance: Guidance,
    #[serde(default)]
    pub shipping: ShippingDefaults,
    #[serde(default)]
    pub policy: LocalPolicy,
    #[serde(default)]
    pub plugins: BTreeMap<String, PluginConfig>,
}

/// Local settings approved for one plugin.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginConfig {
    pub worker: Option<WorkerAdapterConfig>,
}

/// Approved Worker settings for a local adapter.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkerAdapterConfig {
    pub enabled: bool,
    pub socket: Option<PathBuf>,
}

/// Workflow settings from the selected repository's policy file.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RepositoryConfig {
    #[serde(rename = "version")]
    _version: i64,
    #[serde(default)]
    pub language: LanguagePolicy,
    #[serde(default)]
    pub formation: FormationSelection,
    #[serde(default)]
    pub guidance: Guidance,
    #[serde(default)]
    pub shipping: RepositoryShipping,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServerConfig {
    pub listen: Option<SocketAddr>,
    pub health_port: Option<NonZeroU16>,
    pub tls_cert: Option<PathBuf>,
    pub tls_key: Option<PathBuf>,
    pub tls_ca: Option<PathBuf>,
}

/// Resolved credential lifetimes from the server deployment.
#[derive(Debug, Clone, Copy)]
pub struct ServerCredentialLifetimes {
    member_credential: Duration,
    worker_pairing_link: Duration,
}

impl ServerCredentialLifetimes {
    /// Apply deployment overrides within the supported bounds.
    pub fn resolve(
        member_credential_ttl_ms: Option<u64>,
        worker_pairing_link_ttl_ms: Option<u64>,
    ) -> Option<Self> {
        const MAX_LIFETIME_MS: u64 = 7_200_000;
        let member_credential = member_credential_ttl_ms.unwrap_or(1_800_000);
        let worker_pairing_link = worker_pairing_link_ttl_ms.unwrap_or(1_200_000);
        if !(1..=MAX_LIFETIME_MS).contains(&member_credential)
            || !(1..=MAX_LIFETIME_MS).contains(&worker_pairing_link)
        {
            return None;
        }
        Some(Self {
            member_credential: Duration::from_millis(member_credential),
            worker_pairing_link: Duration::from_millis(worker_pairing_link),
        })
    }

    pub fn member_credential(self) -> Duration {
        self.member_credential
    }

    pub fn worker_pairing_link(self) -> Duration {
        self.worker_pairing_link
    }
}

/// Server-side limits for one native Delivery input admission.
#[derive(Debug, Clone, Copy)]
pub struct DeliveryInputTiming {
    lease_ms: i64,
    grace_ms: i64,
}

impl Default for DeliveryInputTiming {
    fn default() -> Self {
        Self {
            lease_ms: 5_000,
            grace_ms: 1_000,
        }
    }
}

impl DeliveryInputTiming {
    /// Apply deployment overrides within the supported bounds.
    pub fn resolve(lease_ms: Option<i64>, grace_ms: Option<i64>) -> Option<Self> {
        let defaults = Self::default();
        let lease_ms = lease_ms.unwrap_or(defaults.lease_ms);
        let grace_ms = grace_ms.unwrap_or(defaults.grace_ms);
        if !(1..=60_000).contains(&lease_ms) || !(0..=60_000).contains(&grace_ms) {
            return None;
        }
        Some(Self { lease_ms, grace_ms })
    }

    /// The lease and server grace period, in milliseconds.
    pub const fn millis(self) -> (i64, i64) {
        (self.lease_ms, self.grace_ms)
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClientConfig {
    pub unary_deadline_ms: Option<NonZeroU64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeliveryConfig {
    pub deadline_ms: Option<NonZeroU64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LanguagePolicy {
    pub communication: Option<String>,
    pub artifact: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FormationSelection {
    pub definition: Option<PathBuf>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Guidance {
    pub on_seat: Option<PathBuf>,
    pub assignment_rules: Option<PathBuf>,
    #[serde(default)]
    pub roles: BTreeMap<String, PathBuf>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShippingDefaults {
    pub automatic: Option<bool>,
    pub checks: Option<CheckSelection>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RepositoryShipping {
    pub automatic: Option<bool>,
    pub checks: Option<CheckSelection>,
    #[serde(default)]
    pub review: ReviewPolicy,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewPolicy {
    #[serde(default)]
    pub required_by_change_type: BTreeMap<String, bool>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalPolicy {
    #[serde(default)]
    pub locked_keys: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(try_from = "RawChecks")]
pub struct CheckSelection {
    pub mode: Option<CheckMode>,
    pub full_suite: Option<String>,
}

#[derive(Clone, Debug)]
pub enum CheckMode {
    Selector(String),
    Rules(Vec<CheckRule>),
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CheckRule {
    pub paths: Vec<String>,
    pub checks: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawChecks {
    selector: Option<String>,
    rules: Option<Vec<CheckRule>>,
    full_suite: Option<String>,
}

impl TryFrom<RawChecks> for CheckSelection {
    type Error = &'static str;

    fn try_from(raw: RawChecks) -> Result<Self, Self::Error> {
        let mode = match (raw.selector, raw.rules) {
            (Some(_), Some(_)) => return Err("choose either selector or rules"),
            (Some(selector), None) => Some(CheckMode::Selector(selector)),
            (None, Some(rules)) => Some(CheckMode::Rules(rules)),
            (None, None) => None,
        };
        Ok(Self {
            mode,
            full_suite: raw.full_suite,
        })
    }
}

fn deserialize_origin<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Url>, D::Error> {
    let value = String::deserialize(deserializer)?;
    parse_origin(&value)
        .map(Some)
        .map_err(|()| de::Error::custom("expected HTTPS or HTTP with a loopback IP literal"))
}

pub(crate) fn parse_origin(value: &str) -> Result<Url, ()> {
    azami_origin::parse(value)
        .map(azami_origin::Origin::into_url)
        .map_err(|_| ())
}

pub(crate) fn is_public_origin(origin: &Url) -> bool {
    azami_origin::parse(origin.as_str()).is_ok()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnrollmentAdminConfig {
    pub runtime_directory: PathBuf,
    pub https_origin: String,
    pub bootstrap_sha256: String,
}

/// Unversioned settings shared by legacy server files and explicit deployments.
/// Only an explicit deployment can supply credential lifetimes and the Worker lease.
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServerFileConfig {
    pub listen: Option<String>,
    pub health_port: Option<u16>,
    pub database_url: Option<String>,
    pub tls_cert: Option<PathBuf>,
    pub tls_key: Option<PathBuf>,
    pub tls_ca: Option<PathBuf>,
    pub client_token_sha256: Option<String>,
    pub worker_token_sha256: Option<String>,
    pub enrollment_admin: Option<Box<EnrollmentAdminConfig>>,
    pub enrollment_code_key: Option<String>,
    pub enrollment_recovery_required: Option<bool>,
    pub member_credential_ttl_ms: Option<u64>,
    pub formation_entry_capacity: Option<NonZeroUsize>,
    pub worker_pairing_link_ttl_ms: Option<u64>,
    pub worker_lease_timeout_ms: Option<NonZeroU64>,
    pub delivery_input_lease_ms: Option<i64>,
    pub delivery_input_grace_ms: Option<i64>,
}

impl std::fmt::Debug for ServerFileConfig {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ServerFileConfig")
            .finish_non_exhaustive()
    }
}

impl ServerFileConfig {
    pub(crate) fn has_deployment_settings(&self) -> bool {
        self.enrollment_admin.is_some()
            || self.enrollment_code_key.is_some()
            || self.enrollment_recovery_required.is_some()
            || self.member_credential_ttl_ms.is_some()
            || self.formation_entry_capacity.is_some()
            || self.worker_pairing_link_ttl_ms.is_some()
            || self.worker_lease_timeout_ms.is_some()
            || self.delivery_input_lease_ms.is_some()
            || self.delivery_input_grace_ms.is_some()
    }

    pub(crate) fn has_legacy_settings(&self) -> bool {
        self.listen.is_some()
            || self.health_port.is_some()
            || self.tls_cert.is_some()
            || self.tls_key.is_some()
            || self.tls_ca.is_some()
            || self.database_url.is_some()
            || self.client_token_sha256.is_some()
            || self.worker_token_sha256.is_some()
    }
}
