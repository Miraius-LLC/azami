use std::{
    collections::BTreeMap,
    error::Error,
    ffi::{OsStr, OsString},
    fmt,
    num::NonZeroU64,
    path::{Path, PathBuf},
};

use serde::Deserialize;
use url::Url;

use crate::{
    CheckMode, CheckSelection, ClientConfig, ConfigFile, DeliveryConfig, FormationSelection,
    Guidance, LanguagePolicy, RepositoryConfig, ShippingDefaults, SystemConfig, UserConfig,
    WorkerDeployment, load_user_config, schema::parse_origin,
};

/// The environment input for native presentation language.
pub const DISPLAY_LANGUAGE_ENV: &str = "AZAMI_LANG";
const SERVER_URL_ENV: &str = "AZAMI_SERVER_URL";
/// The Worker provider socket environment override.
pub const WORKER_PROVIDER_SOCKET_ENV: &str = "AZAMI_WORKER_PROVIDER_SOCKET";
const WORKER_PROVIDER_SOCKET: &str = "worker.provider_socket";
const LANG_OPTION: &str = "--lang";
pub(crate) const GUIDANCE_ROLES: &str = "guidance.roles";
const SERVER_URL_OPTION: &str = "--server-url";
const UNARY_DEADLINE: &str = "client.unary_deadline_ms";
const DELIVERY_DEADLINE: &str = "delivery.deadline_ms";
const DEFAULT_UNARY_DEADLINE: NonZeroU64 = NonZeroU64::new(30_000).unwrap();
const DEFAULT_NON_REPLAYABLE_UNARY_DEADLINE: NonZeroU64 = NonZeroU64::new(10_000).unwrap();
/// The Worker budget for one Delivery when no deadline is configured, in milliseconds.
pub const DEFAULT_DELIVERY_DEADLINE_MS: NonZeroU64 = NonZeroU64::new(30_000).unwrap();

/// The environment names accepted by the shared resolver.
#[derive(Default)]
pub struct Environment {
    lang: Option<OsString>,
    server_url: Option<OsString>,
}

impl Environment {
    /// Capture registered inputs from a process or a test fixture.
    pub fn capture(mut read: impl FnMut(&str) -> Option<OsString>) -> Self {
        Self {
            lang: read(DISPLAY_LANGUAGE_ENV),
            server_url: read(SERVER_URL_ENV),
        }
    }
}

/// Explicit options supplied by the host for one invocation.
#[derive(Default)]
pub struct Invocation {
    pub lang: Option<String>,
    pub server_url: Option<String>,
    pub unary_deadline_ms: Option<NonZeroU64>,
    pub delivery_deadline_ms: Option<NonZeroU64>,
    pub worker_provider_socket: Option<PathBuf>,
    pub definition: Option<PathBuf>,
    pub workflow: WorkflowOptions,
}

/// Workflow fields permitted in a selected Formation or an invocation.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WorkflowOptions {
    pub language: LanguagePolicy,
    pub guidance: Guidance,
    pub shipping: ShippingDefaults,
}

/// Shared values accepted from server-controlled deployment settings.
#[derive(Default)]
pub struct ServerDefaults {
    pub shipping: ShippingDefaults,
    pub allow_herdr: Option<bool>,
    pub locked_keys: Vec<String>,
}

#[derive(Clone, Copy)]
pub enum Execution<'a> {
    Local(Option<&'a ConfigFile<UserConfig>>),
    Server(Option<&'a ConfigFile<ServerDefaults>>),
}

impl Default for Execution<'_> {
    fn default() -> Self {
        Self::Local(None)
    }
}

/// The host supplies already loaded files and identifies the policy snapshot.
#[derive(Clone, Copy, Default)]
pub struct ResolveInputs<'a> {
    pub system: Option<&'a ConfigFile<SystemConfig>>,
    pub execution: Execution<'a>,
    pub repository: Option<&'a ConfigFile<RepositoryConfig>>,
    pub formation: Option<&'a ConfigFile<WorkflowOptions>>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FileLayer {
    System,
    User,
    Deployment,
    Repository,
    Formation,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Origin<'a> {
    Default,
    File(FileLayer, &'a Path),
    Environment(&'static str),
    Option(&'static str),
}

#[derive(Debug)]
pub struct Resolved<'a, T> {
    pub value: T,
    pub origin: Origin<'a>,
}

#[derive(Debug)]
pub struct ResolvedSettings<'a> {
    /// Explicit presentation preference. The presentation layer supplies locale fallback.
    pub lang: Option<Resolved<'a, String>>,
    pub server_url: Option<Resolved<'a, Url>>,
    pub unary_deadline_ms: Resolved<'a, NonZeroU64>,
    pub delivery_deadline_ms: Resolved<'a, NonZeroU64>,
    /// Worker-selected socket. An unset value leaves discovery to the provider.
    pub worker_provider_socket: Option<Resolved<'a, PathBuf>>,
    /// The host's eligibility input. Message Delivery checks the route guarantee.
    pub allow_herdr: Resolved<'a, bool>,
    pub workflow: WorkflowValues<'a>,
}

impl ResolvedSettings<'_> {
    /// The shorter default for calls without an end-to-end replay guarantee.
    /// An explicit unary deadline applies to every call.
    pub fn non_replayable_unary_deadline_ms(&self) -> NonZeroU64 {
        if self.unary_deadline_ms.origin == Origin::Default {
            DEFAULT_NON_REPLAYABLE_UNARY_DEADLINE
        } else {
            self.unary_deadline_ms.value
        }
    }
}

/// Values selected by precedence. The workflow must apply permission locks
/// and validate references before using them to authorize an operation.
#[derive(Debug)]
pub struct WorkflowValues<'a> {
    pub communication: Option<Resolved<'a, String>>,
    pub artifact: Option<Resolved<'a, String>>,
    pub definition: Option<Resolved<'a, PathBuf>>,
    pub on_seat: Option<Resolved<'a, PathBuf>>,
    pub assignment_rules: Option<Resolved<'a, PathBuf>>,
    pub roles: BTreeMap<String, Resolved<'a, PathBuf>>,
    pub automatic: Resolved<'a, bool>,
    pub required_review: BTreeMap<String, Resolved<'a, bool>>,
    pub check_mode: Option<Resolved<'a, CheckMode>>,
    pub full_suite: Option<Resolved<'a, String>>,
    pub locked_keys: Option<Resolved<'a, Vec<String>>>,
}

#[derive(Debug)]
pub struct ResolveError<'a> {
    pub origin: Origin<'a>,
    message: &'static str,
}

impl fmt::Display for ResolveError<'_> {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.origin {
            Origin::Environment(name) | Origin::Option(name) => write!(output, "{name}: "),
            Origin::File(_, path) => write!(output, "{}: ", super::diagnostic_path(path).display()),
            Origin::Default => Ok(()),
        }?;
        output.write_str(self.message)
    }
}

impl Error for ResolveError<'_> {}

/// Resolve typed settings in source order, without accessing the filesystem
/// or environment. An invalid winning invocation input carries only its origin.
pub fn resolve<'a>(
    inputs: ResolveInputs<'a>,
    environment: &Environment,
    invocation: &Invocation,
) -> Result<ResolvedSettings<'a>, ResolveError<'a>> {
    let (user, deployment) = match inputs.execution {
        Execution::Local(user) => (user, None),
        Execution::Server(deployment) => (None, deployment),
    };
    let mut client = ClientValues::default();
    let mut workflow = WorkflowValues::default();

    if let Some(file) = inputs.system {
        let config = &file.settings;
        let layer = Origin::File(FileLayer::System, &file.path);
        client.overlay(&config.server_url, &config.client, &config.delivery, layer);
        workflow.overlay_policy(&config.language, &config.guidance, layer);
        workflow.overlay_shipping(
            config.shipping.automatic,
            config.shipping.checks.as_ref(),
            layer,
        );
        workflow.set_definition(&config.formation, layer);
    }
    if let Some(file) = user {
        let config = &file.settings;
        let layer = Origin::File(FileLayer::User, &file.path);
        client.overlay(&config.server_url, &config.client, &config.delivery, layer);
        workflow.overlay_policy(&config.language, &config.guidance, layer);
        workflow.overlay_shipping(
            config.shipping.automatic,
            config.shipping.checks.as_ref(),
            layer,
        );
        workflow.set_definition(&config.formation, layer);
        workflow.set_locks(&config.policy.locked_keys, layer);
    }
    let mut allow_herdr = default_value(false);
    if let Some(file) = deployment {
        let config = &file.settings;
        let layer = Origin::File(FileLayer::Deployment, &file.path);
        workflow.overlay_shipping(
            config.shipping.automatic,
            config.shipping.checks.as_ref(),
            layer,
        );
        workflow.set_locks(&config.locked_keys, layer);
        if let Some(value) = config.allow_herdr {
            allow_herdr = Resolved {
                value,
                origin: layer,
            };
        }
    }
    if let Some(file) = inputs.repository {
        let config = &file.settings;
        let layer = Origin::File(FileLayer::Repository, &file.path);
        workflow.overlay_policy(&config.language, &config.guidance, layer);
        workflow.overlay_shipping(
            config.shipping.automatic,
            config.shipping.checks.as_ref(),
            layer,
        );
        workflow.set_definition(&config.formation, layer);
        workflow
            .required_review
            .extend(
                config
                    .shipping
                    .review
                    .required_by_change_type
                    .iter()
                    .map(|(key, &value)| {
                        (
                            key.clone(),
                            Resolved {
                                value,
                                origin: layer,
                            },
                        )
                    }),
            );
    }
    if let Some(file) = inputs.formation {
        let config = &file.settings;
        let layer = Origin::File(FileLayer::Formation, &file.path);
        workflow.overlay_policy(&config.language, &config.guidance, layer);
        workflow.overlay_shipping(
            config.shipping.automatic,
            config.shipping.checks.as_ref(),
            layer,
        );
    }
    workflow.apply_invocation(invocation);

    let lang = match inputs.execution {
        Execution::Local(_) => presentation_preference(user, environment, invocation)?,
        Execution::Server(_) => None,
    };
    client.apply_invocation(environment, invocation)?;
    Ok(ResolvedSettings {
        lang,
        server_url: client.server_url,
        unary_deadline_ms: client.unary_deadline_ms,
        delivery_deadline_ms: client.delivery_deadline_ms,
        worker_provider_socket: None,
        allow_herdr,
        workflow,
    })
}

/// Resolve ordinary client settings and the local Worker provider selection.
/// Socket selection is invocation, environment, then explicit deployment file.
///
/// # Errors
/// Returns the source of an invalid winning value.
pub fn resolve_worker<'a>(
    inputs: ResolveInputs<'a>,
    environment: &Environment,
    invocation: &Invocation,
    deployment: Option<(&'a Path, &'a WorkerDeployment)>,
    socket_environment: Option<&Path>,
) -> Result<ResolvedSettings<'a>, ResolveError<'a>> {
    let mut settings = resolve(inputs, environment, invocation)?;
    let configured = invocation
        .worker_provider_socket
        .as_deref()
        .map(|path| (path, Origin::Option(WORKER_PROVIDER_SOCKET)))
        .or_else(|| {
            socket_environment
                .filter(|path| !path.as_os_str().is_empty())
                .map(|path| (path, Origin::Environment(WORKER_PROVIDER_SOCKET_ENV)))
        })
        .or_else(|| {
            let (file, deployment) = deployment?;
            deployment
                .provider_socket
                .as_deref()
                .map(|socket| (socket, Origin::File(FileLayer::Deployment, file)))
        });

    if let Some((socket, origin)) = configured {
        if socket.as_os_str().is_empty() {
            return Err(ResolveError {
                origin,
                message: "Provide a non-empty local provider socket path.",
            });
        }
        let value = match origin {
            Origin::File(_, file) => file.parent().unwrap_or_else(|| Path::new("")).join(socket),
            _ => socket.to_owned(),
        };
        settings.worker_provider_socket = Some(Resolved { value, origin });
    }
    Ok(settings)
}

struct ClientValues<'a> {
    server_url: Option<Resolved<'a, Url>>,
    unary_deadline_ms: Resolved<'a, NonZeroU64>,
    delivery_deadline_ms: Resolved<'a, NonZeroU64>,
}

impl Default for ClientValues<'_> {
    fn default() -> Self {
        Self {
            server_url: None,
            unary_deadline_ms: default_value(DEFAULT_UNARY_DEADLINE),
            delivery_deadline_ms: default_value(DEFAULT_DELIVERY_DEADLINE_MS),
        }
    }
}

impl<'a> ClientValues<'a> {
    fn overlay(
        &mut self,
        url: &Option<Url>,
        client: &Option<ClientConfig>,
        delivery: &Option<DeliveryConfig>,
        origin: Origin<'a>,
    ) {
        overlay(&mut self.server_url, url.as_ref(), origin);
        if let Some(value) = client.as_ref().and_then(|client| client.unary_deadline_ms) {
            self.unary_deadline_ms = Resolved { value, origin };
        }
        if let Some(value) = delivery.as_ref().and_then(|delivery| delivery.deadline_ms) {
            self.delivery_deadline_ms = Resolved { value, origin };
        }
    }

    fn apply_invocation(
        &mut self,
        environment: &Environment,
        invocation: &Invocation,
    ) -> Result<(), ResolveError<'a>> {
        if let Some((text, origin)) = choose_text(
            invocation.server_url.as_deref().map(OsStr::new),
            environment.server_url.as_deref(),
            SERVER_URL_OPTION,
            SERVER_URL_ENV,
        )? {
            let value = parse_origin(text).map_err(|()| ResolveError {
                origin,
                message: "Set an HTTPS origin or an HTTP origin with a loopback IP literal.",
            })?;
            self.server_url = Some(Resolved { value, origin });
        }
        if let Some(value) = invocation.unary_deadline_ms {
            self.unary_deadline_ms = Resolved {
                value,
                origin: Origin::Option(UNARY_DEADLINE),
            };
        }
        if let Some(value) = invocation.delivery_deadline_ms {
            self.delivery_deadline_ms = Resolved {
                value,
                origin: Origin::Option(DELIVERY_DEADLINE),
            };
        }
        Ok(())
    }
}

impl Default for WorkflowValues<'_> {
    fn default() -> Self {
        Self {
            communication: None,
            artifact: None,
            definition: None,
            on_seat: None,
            assignment_rules: None,
            roles: BTreeMap::new(),
            automatic: default_value(false),
            required_review: BTreeMap::new(),
            check_mode: None,
            full_suite: None,
            locked_keys: None,
        }
    }
}

impl<'a> WorkflowValues<'a> {
    fn overlay_policy(
        &mut self,
        language: &LanguagePolicy,
        guidance: &Guidance,
        origin: Origin<'a>,
    ) {
        let field = |name| invocation_origin(origin, name);
        overlay(
            &mut self.communication,
            language.communication.as_ref(),
            field("language.communication"),
        );
        overlay(
            &mut self.artifact,
            language.artifact.as_ref(),
            field("language.artifact"),
        );
        overlay(
            &mut self.on_seat,
            guidance.on_seat.as_ref(),
            field("guidance.on_seat"),
        );
        overlay(
            &mut self.assignment_rules,
            guidance.assignment_rules.as_ref(),
            field("guidance.assignment_rules"),
        );
        self.roles.extend(guidance.roles.iter().map(|(key, value)| {
            (
                key.clone(),
                Resolved {
                    value: value.clone(),
                    origin: field(GUIDANCE_ROLES),
                },
            )
        }));
    }

    fn overlay_shipping(
        &mut self,
        automatic: Option<bool>,
        checks: Option<&CheckSelection>,
        origin: Origin<'a>,
    ) {
        if let Some(value) = automatic {
            self.automatic = Resolved {
                value,
                origin: invocation_origin(origin, "shipping.automatic"),
            };
        }
        if let Some(checks) = checks {
            self.check_mode = checks.mode.as_ref().map(|mode| {
                let key = match mode {
                    CheckMode::Selector(_) => "shipping.checks.selector",
                    CheckMode::Rules(_) => "shipping.checks.rules",
                };
                Resolved {
                    value: mode.clone(),
                    origin: invocation_origin(origin, key),
                }
            });
            self.full_suite = checks.full_suite.as_ref().map(|value| Resolved {
                value: value.clone(),
                origin: invocation_origin(origin, "shipping.checks.full_suite"),
            });
        }
    }

    fn set_definition(&mut self, formation: &FormationSelection, origin: Origin<'a>) {
        overlay(&mut self.definition, formation.definition.as_ref(), origin);
    }

    fn set_locks(&mut self, keys: &[String], origin: Origin<'a>) {
        if !keys.is_empty() {
            self.locked_keys = Some(Resolved {
                value: keys.to_vec(),
                origin,
            });
        }
    }

    fn apply_invocation(&mut self, invocation: &Invocation) {
        let workflow = &invocation.workflow;
        let origin = Origin::Option("workflow");
        self.overlay_policy(&workflow.language, &workflow.guidance, origin);
        self.overlay_shipping(
            workflow.shipping.automatic,
            workflow.shipping.checks.as_ref(),
            origin,
        );
        overlay(
            &mut self.definition,
            invocation.definition.as_ref(),
            Origin::Option("formation.definition"),
        );
    }
}

fn default_value<T>(value: T) -> Resolved<'static, T> {
    Resolved {
        value,
        origin: Origin::Default,
    }
}

fn invocation_origin<'a>(origin: Origin<'a>, name: &'static str) -> Origin<'a> {
    match origin {
        Origin::Option(_) => Origin::Option(name),
        origin => origin,
    }
}

fn overlay<'a, T: Clone>(
    target: &mut Option<Resolved<'a, T>>,
    value: Option<&T>,
    origin: Origin<'a>,
) {
    if let Some(value) = value {
        *target = Some(Resolved {
            value: value.clone(),
            origin,
        });
    }
}

/// Result of selecting a native display preference before operational configuration.
#[derive(Debug, Eq, PartialEq)]
pub enum DisplayPreference {
    /// The winning explicit value, ready for the presentation layer to normalize.
    Value(String),
    /// No explicit preference. The presentation layer may consult OS preferences.
    Unset,
    /// An invalid explicit input or an unusable file. The presentation layer uses English.
    Unavailable,
}

/// Resolve the display inputs for help, version, or other native rendering.
/// Pass the leading language option and the captured `DISPLAY_LANGUAGE_ENV`.
/// The user file is read only in the absence of a nonblank override. Its validation
/// errors yield `Unavailable`; operational commands still validate their inputs separately.
pub fn resolve_display_preference(
    flag: Option<&OsStr>,
    environment: Option<&OsStr>,
    xdg_config_home: Option<&Path>,
    home: Option<&Path>,
) -> DisplayPreference {
    match choose_language_override(flag, environment) {
        Ok(Some((value, _))) => return DisplayPreference::Value(value.to_owned()),
        Err(_) => return DisplayPreference::Unavailable,
        Ok(None) => {}
    }

    match load_user_config(xdg_config_home, home) {
        Ok(file) => file
            .and_then(|file| file.settings.lang)
            .filter(|value| !value.trim().is_empty())
            .map_or(DisplayPreference::Unset, DisplayPreference::Value),
        Err(_) => DisplayPreference::Unavailable,
    }
}

fn presentation_preference<'a>(
    user: Option<&'a ConfigFile<UserConfig>>,
    environment: &Environment,
    invocation: &Invocation,
) -> Result<Option<Resolved<'a, String>>, ResolveError<'a>> {
    let flag = invocation.lang.as_deref().map(OsStr::new);
    if let Some((text, origin)) = choose_language_override(flag, environment.lang.as_deref())? {
        return Ok(Some(Resolved {
            value: text.to_owned(),
            origin,
        }));
    }
    Ok(user.and_then(|file| {
        file.settings
            .lang
            .as_ref()
            .filter(|value| !value.trim().is_empty())
            .map(|value| Resolved {
                value: value.clone(),
                origin: Origin::File(FileLayer::User, &file.path),
            })
    }))
}

fn choose_language_override<'a>(
    option: Option<&'a OsStr>,
    environment: Option<&'a OsStr>,
) -> Result<Option<(&'a str, Origin<'static>)>, ResolveError<'static>> {
    let nonblank = |input: &&OsStr| input.to_str().is_none_or(|value| !value.trim().is_empty());
    choose_text(
        option.filter(nonblank),
        environment.filter(nonblank),
        LANG_OPTION,
        DISPLAY_LANGUAGE_ENV,
    )
}

fn choose_text<'a>(
    option: Option<&'a OsStr>,
    environment: Option<&'a OsStr>,
    option_name: &'static str,
    env_name: &'static str,
) -> Result<Option<(&'a str, Origin<'static>)>, ResolveError<'static>> {
    let winner = option
        .map(|value| (value, Origin::Option(option_name)))
        .or_else(|| environment.map(|value| (value, Origin::Environment(env_name))));
    let Some((value, origin)) = winner else {
        return Ok(None);
    };
    let value = value.to_str().ok_or(ResolveError {
        origin,
        message: "Use valid UTF-8.",
    })?;
    Ok(Some((value, origin)))
}

#[cfg(test)]
mod provider_tests {
    use super::*;

    #[test]
    fn worker_provider_socket_uses_invocation_environment_and_deployment_in_order() {
        let file = Path::new("/settings/worker.toml");
        let deployment = WorkerDeployment {
            provider_socket: Some("provider.sock".into()),
            ..WorkerDeployment::default()
        };
        let resolve_socket = |invocation, environment| {
            resolve_worker(
                ResolveInputs::default(),
                &Environment::default(),
                invocation,
                Some((file, &deployment)),
                environment,
            )
            .unwrap()
            .worker_provider_socket
            .unwrap()
        };

        let option = Invocation {
            worker_provider_socket: Some("/explicit/provider.sock".into()),
            ..Invocation::default()
        };
        let from_option = resolve_socket(&option, Some(Path::new("/environment/provider.sock")));
        assert_eq!(from_option.value, Path::new("/explicit/provider.sock"));
        assert_eq!(from_option.origin, Origin::Option(WORKER_PROVIDER_SOCKET));

        let default_invocation = Invocation::default();
        let from_environment = resolve_socket(
            &default_invocation,
            Some(Path::new("/environment/provider.sock")),
        );
        assert_eq!(
            from_environment.value,
            Path::new("/environment/provider.sock")
        );
        assert_eq!(
            from_environment.origin,
            Origin::Environment(WORKER_PROVIDER_SOCKET_ENV)
        );

        let from_file = resolve_socket(&default_invocation, Some(Path::new("")));
        assert_eq!(from_file.value, Path::new("/settings/provider.sock"));
        assert_eq!(from_file.origin, Origin::File(FileLayer::Deployment, file));
    }
}
