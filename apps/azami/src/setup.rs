//! Local setup coordinates the existing installers and reports their outcomes.

use std::{
    io::{self, IsTerminal as _, Write},
    path::PathBuf,
};

use azami_cli::{
    AntigravitySetting, Failure, HookAgent, Language, PluginCommand, SuccessReport, setup_message,
    skills::{self, Agent, SkillsCommand},
    write_json,
};
use azami_plugin::{
    Plugin,
    setup::{Action, Offer, Selection},
};
use serde::Serialize;

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod preferences;
#[cfg(any(unix, windows))]
mod registration;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod terminal;

#[derive(Clone, Copy, Serialize)]
#[serde(tag = "component", content = "agent", rename_all = "snake_case")]
enum Component {
    Skills(Agent),
    Hooks(HookAgent),
    Antigravity(AntigravitySetting),
    Plugin,
    WorkerService,
}

fn antigravity_setting_label(setting: AntigravitySetting) -> &'static str {
    match setting {
        AntigravitySetting::SharedServer => "agy-shared-server",
        AntigravitySetting::Title => "agy-title",
    }
}

impl Component {
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    fn is_plugin(self) -> bool {
        matches!(self, Self::Plugin)
    }

    fn label(self, language: Language) -> String {
        let (key, agent) = match self {
            Self::Skills(agent) => ("skills", Some(agent.name())),
            Self::Hooks(agent) => ("hooks", Some(agent.name())),
            Self::Antigravity(setting) => (antigravity_setting_label(setting), None),
            Self::Plugin => ("plugin", None),
            Self::WorkerService => ("worker", None),
        };
        let label = setup_message(language, key);
        match agent {
            Some(agent) => format!("{label} ({agent})"),
            None => label,
        }
    }

    fn retry(self) -> String {
        match self {
            Self::Skills(agent) => format!("azami skills install --agent {}", agent.name()),
            Self::Hooks(agent) => format!("azami hooks install --agent {}", agent.name()),
            Self::Antigravity(_) => "azami setup --agent agy".into(),
            Self::Plugin => "azami setup".into(),
            Self::WorkerService => "azami node add SERVER".into(),
        }
    }

    fn path(self) -> Option<PathBuf> {
        match self {
            Self::Hooks(agent) => azami_cli::agent_hook_settings_path(agent),
            Self::Antigravity(_) => azami_cli::antigravity_settings_path(),
            Self::Skills(_) | Self::WorkerService | Self::Plugin => None,
        }
    }

    async fn inspect(self) -> Result<(), Failure> {
        match self {
            Self::Skills(agent) => skills::inspect_agent_skills(agent).map_err(Failure::from),
            Self::Hooks(_) if cfg!(windows) => Err(Failure::HookInstallUnsupported),
            Self::Hooks(agent) => azami_cli::inspect_agent_hook_settings(agent),
            Self::Antigravity(_) => Ok(()),
            Self::Plugin => Ok(()),
            Self::WorkerService => {
                #[cfg(any(target_os = "macos", target_os = "linux"))]
                {
                    let enrolled = !worker_needs_enrollment()?;
                    super::worker_service::inspect_setup_state(enrolled).await?;
                }
                Ok(())
            }
        }
    }

    async fn install(
        self,
        json: bool,
        language: Language,
    ) -> Result<Applied, (Operation, Box<Failure>)> {
        let install_error = |error| (Operation::Install, Box::new(error));
        match self {
            Self::Skills(agent) => skills::execute_to(
                SkillsCommand::Install { agent: Some(agent) },
                json,
                if json { Language::English } else { language },
                io::sink(),
                !json,
            )
            .map_err(install_error)?,
            Self::Hooks(agent) => {
                let outcome = super::install_hooks(Some(agent)).map_err(install_error)?;
                if !json {
                    outcome
                        .write(io::stderr().lock(), false, language)
                        .map_err(|error| install_error(Failure::OutputFailed(error)))?;
                }
            }
            Self::Antigravity(setting) => {
                if setting == AntigravitySetting::Title {
                    super::install_hooks(Some(HookAgent::Agy)).map_err(install_error)?;
                }
                let changed =
                    azami_cli::install_antigravity_setting(setting).map_err(install_error)?;
                let outcome = if changed {
                    Outcome::Ready
                } else {
                    Outcome::Preserved
                };
                let next = (!changed).then(|| "azami config show".into());
                return Ok(Applied::from((outcome, next)));
            }
            Self::Plugin => unreachable!("plugin applies through its declaration"),
            Self::WorkerService => {
                #[cfg(any(target_os = "macos", target_os = "linux"))]
                {
                    if worker_needs_enrollment()
                        .map_err(|error| (Operation::Detect, Box::new(error)))?
                    {
                        return Ok(Applied::from((Outcome::Deferred, Some(self.retry()))));
                    }
                    return super::worker_service::setup_install()
                        .await
                        .map(Applied::from_worker_install)
                        .map_err(install_error);
                }
            }
        }
        Ok(Applied::from((Outcome::Ready, None)))
    }
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum Outcome {
    Ready,
    Skipped,
    Disabled,
    Preserved,
    Removed,
    NotApplicable,
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    LeftStopped,
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    NotRunning,
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    Running,
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    Unconfirmed,
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    Deferred,
    Failed,
    Unavailable,
}
impl Outcome {
    fn key(self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::Skipped => "skipped",
            Self::Disabled => "disabled",
            Self::Preserved => "preserved",
            Self::Removed => "removed",
            Self::NotApplicable => "not-applicable",
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            Self::LeftStopped => "left-stopped",
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            Self::NotRunning => "not-running",
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            Self::Running => "running",
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            Self::Unconfirmed => "unconfirmed",
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            Self::Deferred => "deferred",
            Self::Failed => "failed",
            Self::Unavailable => "unavailable",
        }
    }
}

struct Applied {
    outcome: Outcome,
    next_command: Option<String>,
    worker_status: Option<WorkerStatus>,
}

impl From<(Outcome, Option<String>)> for Applied {
    fn from((outcome, next_command): (Outcome, Option<String>)) -> Self {
        Self {
            outcome,
            next_command,
            worker_status: None,
        }
    }
}

impl Applied {
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    fn from_worker_install(status: super::worker_service::Status) -> Self {
        let observed = WorkerStatus {
            loaded: status.loaded,
            state: status.state,
            readiness: status.readiness,
        };
        let outcome = observed.outcome(status.install_outcome);
        Self {
            outcome,
            next_command: matches!(
                outcome,
                Outcome::LeftStopped | Outcome::NotRunning | Outcome::Unconfirmed
            )
            .then(|| "azami node show".into()),
            worker_status: Some(observed),
        }
    }
}

#[derive(Serialize)]
struct WorkerStatus {
    loaded: bool,
    state: String,
    readiness: &'static str,
}

impl WorkerStatus {
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    fn outcome(&self, install_outcome: Option<crate::managed_worker::InstallOutcome>) -> Outcome {
        use crate::managed_worker::InstallOutcome;
        match install_outcome {
            Some(InstallOutcome::LeftStopped) => Outcome::LeftStopped,
            Some(InstallOutcome::Unconfirmed) => Outcome::Unconfirmed,
            _ if !self.loaded
                || matches!(self.state.as_str(), "not_loaded" | "stopped" | "failed") =>
            {
                Outcome::NotRunning
            }
            _ if self.state == "running" && self.readiness == "ready" => Outcome::Ready,
            _ if self.state == "running" => Outcome::Running,
            _ => Outcome::Unconfirmed,
        }
    }

    fn write(&self, mut output: impl io::Write, language: Language) -> io::Result<()> {
        writeln!(
            output,
            "  {}: loaded={}, state={}, readiness={}",
            setup_message(language, "service-status"),
            self.loaded,
            self.state,
            self.readiness
        )
    }
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum Operation {
    Detect,
    Install,
}

#[derive(Serialize)]
struct Step {
    #[serde(flatten)]
    component: Component,
    outcome: Outcome,
    #[serde(skip_serializing_if = "Option::is_none")]
    operation: Option<Operation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    path: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_diagnostic"
    )]
    diagnostic: Option<Failure>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_diagnostic"
    )]
    worker_restart_unconfirmed: Option<Failure>,
    #[serde(skip)]
    offer: Option<Offer>,
    #[serde(skip_serializing_if = "Option::is_none")]
    plugin_id: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    registration: Option<Outcome>,
    #[serde(skip_serializing_if = "Option::is_none")]
    preserved_registration_enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    adapter_settings: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    guide: Option<&'static str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    plugin_skills: Vec<SkillResult>,
    #[serde(skip_serializing_if = "Option::is_none")]
    skill_installation: Option<Outcome>,
    #[serde(skip_serializing_if = "Option::is_none")]
    worker_status: Option<WorkerStatus>,
    #[serde(skip_serializing_if = "Option::is_none")]
    next_command: Option<String>,
}

fn serialize_diagnostic<S: serde::Serializer>(
    error: &Option<Failure>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    error.as_ref().map(Failure::report).serialize(serializer)
}

impl Step {
    fn new(component: Component) -> Self {
        Self {
            component,
            outcome: Outcome::Skipped,
            operation: None,
            path: None,
            diagnostic: None,
            worker_restart_unconfirmed: None,
            offer: None,
            plugin_id: None,
            registration: None,
            preserved_registration_enabled: None,
            adapter_settings: None,
            guide: None,
            plugin_skills: Vec::new(),
            skill_installation: None,
            worker_status: None,
            next_command: None,
        }
    }

    fn applied(&mut self, result: Applied) {
        self.outcome = result.outcome;
        self.next_command = result.next_command;
        self.worker_status = result.worker_status;
    }

    fn plugin(plugin: &dyn Plugin, offer: Offer) -> Self {
        let mut step = Self::new(Component::Plugin);
        step.offer = Some(offer);
        step.plugin_id = Some(plugin.name());
        step
    }

    fn review_label(&self, language: Language) -> String {
        match &self.offer {
            Some(offer) => format!(
                "{} — {}",
                offer.label,
                setup_message(language, "integration-skill")
            ),
            None => self.component.label(language),
        }
    }

    fn initially_selected(&self) -> bool {
        self.available() && self.offer.as_ref().is_none_or(|offer| offer.selected)
    }

    fn available(&self) -> bool {
        !matches!(
            self.outcome,
            Outcome::Unavailable | Outcome::NotApplicable | Outcome::Preserved
        )
    }

    fn fail(&mut self, operation: Operation, error: Failure) {
        self.outcome = match operation {
            Operation::Detect => Outcome::Unavailable,
            Operation::Install => Outcome::Failed,
        };
        self.operation = Some(operation);
        self.path = match &error {
            Failure::SetupPluginFailed { path, .. } => Some(path.clone()),
            Failure::Skills(error) => error.path().map(std::path::Path::to_owned),
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            Failure::Service(_) if matches!(self.component, Component::WorkerService) => {
                super::worker_service::setup_definition()
            }
            _ => self.component.path(),
        }
        .map(|path| path.to_string_lossy().into_owned());
        self.next_command = Some(match (&error, self.component, operation) {
            (Failure::HookInstallUnsupported, _, _) => "azami hooks uninstall --help".into(),
            (Failure::SetupPluginFailed { next, .. }, _, _) => next.clone(),
            (Failure::PluginWorkerConfigMismatch { next, .. }, _, _) => next.clone(),
            (_, Component::Skills(_), Operation::Detect) => "azami skills show".into(),
            (_, Component::WorkerService, Operation::Detect) => error
                .report()
                .next_commands
                .first()
                .map_or_else(|| self.component.retry(), |command| (*command).into()),
            _ => self.component.retry(),
        });
        self.diagnostic = Some(error);
    }

    fn finish_plugin_change(
        &mut self,
        change: Result<(), Failure>,
        restart: Result<(), Failure>,
    ) -> Result<(), Failure> {
        if change.is_err() {
            self.worker_restart_unconfirmed = restart.err();
            return change;
        }
        restart
    }

    fn fail_plugin(&mut self, error: Failure) {
        let operation = if matches!(&error, Failure::SetupPluginFailed { inspect: true, .. }) {
            Operation::Detect
        } else {
            Operation::Install
        };
        self.fail(operation, error);
    }

    fn reason(&self, language: Language) -> Option<String> {
        let diagnostic = self.diagnostic.as_ref()?.terminal_report(language);
        Some(match (&self.path, self.diagnostic.as_ref()?) {
            (Some(path), error) if !matches!(error, Failure::Skills(_)) => {
                format!("{} ({path:?})", diagnostic.message)
            }
            _ => diagnostic.message,
        })
    }
}

#[derive(Serialize)]
struct SkillResult {
    agent: Agent,
    skill: &'static str,
    outcome: Outcome,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_diagnostic"
    )]
    error: Option<Failure>,
}

async fn apply_plugin(
    step: &mut Step,
    plugin: &dyn Plugin,
    action: Action,
    agents: &[Agent],
) -> Result<(), Failure> {
    use azami_plugin::setup::Applied;

    let home = std::env::home_dir();
    // The login task and an interactive uninstall use the same registration.
    let xdg = (!cfg!(windows))
        .then(|| std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from))
        .flatten();
    let config =
        azami_config::user_config_path(xdg.as_deref(), home.as_deref()).ok_or_else(|| {
            Failure::SetupPluginConfig {
                path: None,
                source: io::Error::other("User configuration path is unavailable"),
            }
        })?;
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        let retry = plugin_command(action, plugin.name());
        super::worker_service::inspect_adapter_approval(&config, plugin.name(), &retry)?;
    }
    let user_config = azami_config::load_user_config(xdg.as_deref(), home.as_deref())
        .map_err(super::formation_configuration_failure)?;
    let approval = user_config
        .as_ref()
        .and_then(|user| user.settings.plugins.get(plugin.name()))
        .and_then(|plugin| plugin.worker.as_ref());
    if action.enables()
        && approval
            .and_then(|worker| worker.socket.as_ref())
            .is_some_and(|path| !path.is_absolute())
    {
        return Err(Failure::SetupPluginConfig {
            path: Some(config),
            source: io::Error::new(
                io::ErrorKind::InvalidInput,
                "Expected an absolute socket path",
            ),
        });
    }
    let bundles = plugin
        .skills()
        .iter()
        .map(|skill| {
            skills::Bundle::declared(plugin.name(), skill.name, skill.markdown, skill.policy)
        })
        .collect::<Result<Vec<_>, _>>()?;
    if action.enables() && !agents.is_empty() {
        for bundle in &bundles {
            bundle.preflight_install()?;
        }
    }
    let config_error = |source| Failure::SetupPluginConfig {
        path: Some(config.clone()),
        source,
    };
    let publish =
        azami_config::prepare_worker_adapter(&config, plugin.name(), action.enables(), None)
            .map_err(config_error)?;

    #[cfg(windows)]
    let paused = if !action.enables() {
        Some(
            super::windows_worker_service::stop_for_plugin_uninstall()
                .await
                .map_err(|source| Failure::PluginWorkerStopUnconfirmed {
                    next: plugin_command(action, plugin.name()),
                    source,
                })?,
        )
    } else {
        None
    };
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let paused = if !action.enables() {
        Some(
            super::worker_service::stop_for_plugin_uninstall()
                .await
                .map_err(|error| match error {
                    Failure::Service(source) => Failure::PluginWorkerStopUnconfirmed {
                        next: plugin_command(action, plugin.name()),
                        source,
                    },
                    other => other,
                })?,
        )
    } else {
        None
    };
    let offer = step.offer.as_ref().expect("selected plugin is declared");
    let applied = offer
        .registration
        .apply(action, true)
        .await
        .map_err(|error| {
            use azami_plugin::setup::Reason;
            let (reason_key, detail) = match &error.reason {
                Reason::Timeout(seconds) => ("cli-error-setup-plugin-timeout", seconds.to_string()),
                Reason::Exit(status) => ("cli-error-setup-plugin-exit", status.to_string()),
                Reason::Connection(status) => {
                    ("cli-error-setup-plugin-connection", status.to_string())
                }
                Reason::InvalidStatus { line, column } => {
                    ("cli-error-setup-plugin-status", format!("{line}:{column}"))
                }
                Reason::UnsupportedVersion { minimum } => {
                    ("cli-error-setup-plugin-version", minimum.clone())
                }
                Reason::Io(error) => ("cli-error-setup-plugin-io", error.to_string()),
            };
            Failure::SetupPluginFailed {
                path: error.path,
                inspect: error.inspect,
                next: error.next,
                reason_key,
                detail,
                source: Box::new(error.reason),
            }
        });
    let resume = async move {
        #[cfg(any(target_os = "linux", target_os = "macos", windows))]
        if let Some(paused) = paused {
            paused.restart().await.map_err(Failure::Service)?;
        }
        Ok(())
    };
    let applied = match applied {
        Ok(applied) => applied,
        Err(error) => return step.finish_plugin_change(Err(error), resume.await),
    };
    let guide = offer.guide;
    match applied {
        Applied::Preserved { enabled, next } => {
            step.registration = Some(Outcome::Preserved);
            step.preserved_registration_enabled = Some(enabled);
            step.next_command = Some(next);
        }
        Applied::Disabled => {
            step.outcome = Outcome::Disabled;
            return Ok(());
        }
        Applied::Managed => {
            step.registration = Some(match action {
                Action::Enable => Outcome::Ready,
                Action::Remove => Outcome::Removed,
            });
        }
    }
    let published = publish().map_err(config_error);
    step.finish_plugin_change(published, resume.await)?;
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    if super::worker_service::setup_adapter_pending().await {
        step.adapter_settings = Some("pending");
        step.next_command = Some("azami worker restart".into());
    }

    for (bundle, skill) in bundles.iter().zip(plugin.skills()) {
        if action.enables() {
            if !agents.is_empty() {
                let entries = bundle.install(None, |_, _, _| {}).inspect_err(|_| {
                    step.skill_installation = Some(Outcome::Failed);
                })?;
                step.skill_installation = Some(Outcome::Ready);
                for &agent in agents {
                    let outcome = if entries.iter().any(|entry| entry.agent == agent) {
                        Outcome::Ready
                    } else {
                        Outcome::Skipped
                    };
                    step.plugin_skills.push(SkillResult {
                        agent,
                        skill: skill.name,
                        outcome,
                        error: None,
                    });
                }
            }
        } else {
            for (agent, result) in bundle.uninstall_per_agent(|_, _, _| {})? {
                let (outcome, error) = match result {
                    Ok(()) => (Outcome::Removed, None),
                    Err(error @ skills::SkillsError::Conflict(_)) => {
                        (Outcome::Preserved, Some(error.into()))
                    }
                    Err(error) => (Outcome::Failed, Some(error.into())),
                };
                step.plugin_skills.push(SkillResult {
                    agent,
                    skill: skill.name,
                    outcome,
                    error,
                });
            }
        }
    }
    if step.plugin_skills.iter().any(|skill| skill.error.is_some()) {
        return Err(Failure::SetupPluginSkillCleanup {
            next: plugin_command(action, plugin.name()),
        });
    }
    step.outcome = if action.enables() {
        step.guide = Some(guide);
        Outcome::Ready
    } else {
        Outcome::Removed
    };
    Ok(())
}

fn plugin_command(action: Action, id: &str) -> String {
    let verb = match action {
        Action::Enable => "install",
        Action::Remove => "uninstall",
    };
    format!("azami plugin {verb} {id}")
}

pub(super) async fn manage_plugin(
    command: PluginCommand,
    plugins: &[&dyn Plugin],
    json: bool,
    language: Language,
    mut output: impl Write,
) -> Result<(), Failure> {
    let (action, id) = match command {
        PluginCommand::Install { id } => (Action::Enable, id),
        PluginCommand::Uninstall { id } => (Action::Remove, id),
    };
    let plugin = plugins
        .iter()
        .copied()
        .find(|plugin| plugin.name() == id)
        .ok_or_else(|| Failure::UnknownPlugin { id: id.clone() })?;
    let offer = plugin
        .setup(Selection::Explicit)
        .await
        .ok_or(Failure::PluginUnavailable { id })?;
    let mut step = Step::plugin(plugin, offer);
    let result = async {
        let mut agents = Vec::new();
        if action.enables() {
            for agent in [Agent::Claude, Agent::Codex] {
                if skills::probe_agent(agent)? {
                    agents.push(agent);
                }
            }
        }
        apply_plugin(&mut step, plugin, action, &agents).await
    }
    .await;
    if let Err(error) = result {
        if matches!(error, Failure::PluginWorkerStopUnconfirmed { .. }) {
            return Err(error);
        }
        let retry = match &error {
            Failure::PluginWorkerConfigMismatch { next, .. } => next.clone(),
            _ => plugin_command(action, plugin.name()),
        };
        let inspect = match &error {
            Failure::SetupPluginFailed {
                inspect: true,
                next,
                ..
            } => Some(next.clone()),
            _ => None,
        };
        step.fail_plugin(error);
        step.next_command = Some(inspect.unwrap_or_else(|| retry.clone()));
        let mut next_commands = vec![retry];
        if step.adapter_settings.is_some() || step.worker_restart_unconfirmed.is_some() {
            next_commands.extend(["azami worker restart".into(), "azami node show".into()]);
        }
        if !json {
            write_step(&step, &mut output, language)?;
            output.flush().map_err(Failure::OutputFailed)?;
        }
        let setup =
            serde_json::to_value(step).map_err(|error| Failure::OutputFailed(error.into()))?;
        return Err(Failure::SetupIncomplete {
            setup: serde_json::json!({ "steps": [setup] }).into(),
            next_commands,
        });
    }

    if json {
        write_json(&mut output, &SuccessReport { result: step }).map_err(Failure::OutputFailed)
    } else {
        write_step(&step, &mut output, language)?;
        output.flush().map_err(Failure::OutputFailed)
    }
}

fn write_step(step: &Step, mut output: impl Write, language: Language) -> Result<(), Failure> {
    writeln!(
        output,
        "{}: {}",
        step.review_label(language),
        setup_message(language, step.outcome.key())
    )
    .map_err(Failure::OutputFailed)?;
    if let Some(outcome) = step.registration {
        writeln!(
            output,
            "  {}: {}",
            setup_message(language, "plugin-registration"),
            setup_message(language, outcome.key())
        )
        .map_err(Failure::OutputFailed)?;
    }
    if let Some(enabled) = step.preserved_registration_enabled {
        writeln!(
            output,
            "  {}",
            setup_message(
                language,
                if enabled {
                    "registration-still-enabled"
                } else {
                    "registration-still-disabled"
                }
            )
        )
        .map_err(Failure::OutputFailed)?;
    }
    if let Some(outcome) = step.skill_installation {
        writeln!(
            output,
            "  {}: {}",
            setup_message(language, "plugin-skill-installation"),
            setup_message(language, outcome.key())
        )
        .map_err(Failure::OutputFailed)?;
    }
    for skill in &step.plugin_skills {
        writeln!(
            output,
            "  {} ({}): {}",
            skill.skill,
            skill.agent.name(),
            setup_message(
                language,
                if matches!(skill.outcome, Outcome::Preserved) {
                    "skill-preserved"
                } else {
                    skill.outcome.key()
                }
            )
        )
        .map_err(Failure::OutputFailed)?;
        if let Some(error) = &skill.error {
            writeln!(output, "    {}", error.terminal_report(language))
                .map_err(Failure::OutputFailed)?;
        }
    }
    let guidance = match (step.component, step.outcome) {
        (Component::Antigravity(AntigravitySetting::Title), Outcome::Ready)
            if step.next_command.is_some() =>
        {
            Some("agy-reopen")
        }
        (Component::Antigravity(AntigravitySetting::SharedServer), Outcome::Preserved) => {
            Some("agy-shared-preserved")
        }
        (Component::Antigravity(AntigravitySetting::Title), Outcome::Preserved) => {
            Some("agy-title-preserved")
        }
        _ => None,
    };
    if let Some(key) = guidance {
        writeln!(output, "  {}", setup_message(language, key)).map_err(Failure::OutputFailed)?;
    }
    if let Some(guide) = step.guide {
        writeln!(
            output,
            "  {}: {guide}",
            setup_message(language, "getting-started")
        )
        .map_err(Failure::OutputFailed)?;
    }
    if let Some(status) = &step.worker_status {
        status
            .write(&mut output, language)
            .map_err(Failure::OutputFailed)?;
    }
    if let (Some(operation), Some(error), Some(reason)) = (
        step.operation,
        step.diagnostic.as_ref(),
        step.reason(language),
    ) {
        let key = match operation {
            Operation::Detect => "detect-operation",
            Operation::Install => "install-operation",
        };
        writeln!(output, "  {}", setup_message(language, key)).map_err(Failure::OutputFailed)?;
        let mut diagnostic = error.terminal_report(language);
        diagnostic.message = reason;
        if let Some(next) = step.next_command.as_deref()
            && !diagnostic.next_commands.contains(&next)
        {
            diagnostic.next_commands.insert(0, next);
        }
        for line in diagnostic.to_string().lines() {
            writeln!(output, "    {line}").map_err(Failure::OutputFailed)?;
        }
        writeln!(output, "    exit_code: {}", diagnostic.exit_code)
            .map_err(Failure::OutputFailed)?;
    }
    if step.adapter_settings.is_some() {
        writeln!(
            output,
            "  {}",
            azami_cli::service_message(language, "adapter-pending")
        )
        .map_err(Failure::OutputFailed)?;
    } else if step.diagnostic.is_none()
        && let Some(command) = step.next_command.as_deref()
    {
        writeln!(output, "  {}: {command}", setup_message(language, "next"))
            .map_err(Failure::OutputFailed)?;
    }

    if let Some(error) = &step.worker_restart_unconfirmed {
        let status = setup_message(language, "unconfirmed");
        let message = error.terminal_report(language).message;
        writeln!(output, "  {status}: {message}").map_err(Failure::OutputFailed)?;
    }

    Ok(())
}

#[derive(Serialize)]
struct Report {
    os: &'static str,
    service_manager: Option<&'static str>,
    getting_started: &'static str,
    detected_agents: Vec<HookAgent>,
    steps: Vec<Step>,
    registration_commands: Vec<String>,
    #[serde(
        skip_serializing_if = "Vec::is_empty",
        serialize_with = "serialize_registration_diagnostics"
    )]
    registration_diagnostics: Vec<Failure>,
}

fn serialize_registration_diagnostics<S: serde::Serializer>(
    errors: &[Failure],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    errors
        .iter()
        .map(Failure::report)
        .collect::<Vec<_>>()
        .serialize(serializer)
}

const GETTING_STARTED: &str = concat!(
    env!("CARGO_PKG_REPOSITORY"),
    "/blob/develop/docs/getting-started.md#start-with-the-cli",
);

const SERVICE_MANAGER: Option<&str> = if cfg!(target_os = "macos") {
    Some("launchd")
} else if cfg!(target_os = "linux") {
    Some("systemd")
} else {
    None
};

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn input_failure(error: io::Error, next: Option<String>) -> Failure {
    let closed = error.kind() == io::ErrorKind::UnexpectedEof;
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    let closed = closed || azami_plugin::input_closed(io::stdin()).unwrap_or(false);
    if closed {
        Failure::SetupInputClosed { next }
    } else {
        Failure::OutputFailed(error)
    }
}

#[cfg(any(target_os = "macos", target_os = "linux", windows))]
fn name_candidate<'a>(current: Option<&'a str>, os: Option<&'a str>) -> Option<&'a str> {
    current.or_else(|| {
        let name = os?;
        let name = name.trim_suffix(".local");
        (!name.is_empty() && azami_config::valid_worker_display_name(name)).then_some(name)
    })
}

#[cfg(any(target_os = "macos", target_os = "linux", windows))]
fn name_machine(
    yes: bool,
    language: Language,
    resume: &str,
) -> Result<(Option<String>, bool), Failure> {
    use azami_config::{
        load_worker_deployment, save_worker_display_name, user_config_path,
        valid_worker_display_name, worker_display_name,
    };
    #[cfg(not(windows))]
    let (config, xdg, managed) = super::worker_service::setup_name_context()?;
    #[cfg(windows)]
    let saved = super::windows_worker_service::setup_name_deployment().map_err(Failure::Service)?;
    #[cfg(windows)]
    let (config, xdg, managed) = (
        saved.clone().flatten(),
        std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from),
        saved.is_some(),
    );
    let home = std::env::home_dir();
    let invalid = || Failure::InvalidConfiguration {
        diagnostic: azami_cli::product_catalog(language)
            .ok()
            .and_then(|catalog| catalog.render("cli-worker-display-name-invalid", &[]).ok())
            .unwrap_or_else(|| {
                "Check [worker].display_name in the selected Worker configuration.".into()
            }),
    };
    let deployment = config
        .as_deref()
        .map(load_worker_deployment)
        .transpose()
        .map_err(super::worker_config_failure)?;
    let current = worker_display_name(deployment.as_ref(), xdg.as_deref(), home.as_deref())
        .map_err(|_| invalid())?;
    #[cfg(not(windows))]
    let os = sysinfo::System::host_name().ok();
    #[cfg(windows)]
    let os = std::env::var("COMPUTERNAME").ok();
    let default = name_candidate(current.as_deref(), os.as_deref());
    let mut input = String::new();
    if !yes {
        let hint = default.map_or_else(
            || setup_message(language, "name-none"),
            |name| format!("[{name}]"),
        );
        eprintln!("{} {hint}", setup_message(language, "name-prompt"));
        #[cfg(windows)]
        {
            let Some(name) = windows_setup_line(io::stdin().lock(), resume)? else {
                return Err(Failure::SetupInputClosed {
                    next: Some(resume.to_owned()),
                });
            };
            input = name;
        }
        #[cfg(not(windows))]
        {
            let read = io::stdin()
                .read_line(&mut input)
                .map_err(|error| input_failure(error, Some(resume.to_owned())))?;
            if read == 0 {
                return Err(Failure::SetupInputClosed {
                    next: Some(resume.to_owned()),
                });
            }
        }
    }
    let input = input.trim_end_matches(['\r', '\n']);
    let next = if input.is_empty() {
        default
    } else if valid_worker_display_name(input) {
        Some(input)
    } else {
        return Err(invalid());
    };
    let Some(name) = next.filter(|next| Some(*next) != current.as_deref()) else {
        return Ok((None, managed));
    };
    let path = config
        .or_else(|| {
            user_config_path(xdg.as_deref(), home.as_deref())
                .map(|path| path.with_file_name("worker.toml"))
        })
        .ok_or_else(invalid)?;
    save_worker_display_name(path, name).map_err(|error| {
        if error.kind() == io::ErrorKind::WouldBlock {
            Failure::InvalidConfiguration {
                diagnostic: setup_message(language, "name-save-conflict"),
            }
        } else {
            invalid()
        }
    })?;
    Ok((Some(name.into()), managed))
}

#[cfg(any(windows, test))]
fn windows_setup_line(
    mut input: impl io::BufRead,
    resume: &str,
) -> Result<Option<String>, Failure> {
    let closed = || Failure::SetupInputClosed {
        next: Some(resume.to_owned()),
    };
    let mut line = String::new();
    match input.read_line(&mut line) {
        Ok(_) if !line.ends_with('\n') || line.trim() == "\u{1a}" => Err(closed()),
        Ok(_) if matches!(line.trim(), "\u{3}" | "\u{1b}") => Ok(None),
        Ok(_) => Ok(Some(line)),
        Err(error) if error.kind() == io::ErrorKind::Interrupted => Ok(None),
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => Err(closed()),
        Err(error) => Err(Failure::OutputFailed(error)),
    }
}

#[cfg(any(windows, test))]
fn windows_setup_choice(
    input: &mut impl io::BufRead,
    output: &mut impl Write,
    label: &str,
    default: bool,
    resume: &str,
) -> Result<Option<bool>, Failure> {
    let choices = if default { "[Y/n/q]" } else { "[y/N/q]" };
    loop {
        write!(output, "{label} {choices} ")
            .and_then(|()| output.flush())
            .map_err(Failure::OutputFailed)?;
        match windows_setup_line(&mut *input, resume)?
            .as_deref()
            .map(str::trim)
        {
            Some("") => return Ok(Some(default)),
            Some("y" | "Y") => return Ok(Some(true)),
            Some("n" | "N") => return Ok(Some(false)),
            Some("q" | "Q") | None => return Ok(None),
            Some(_) => {}
        }
    }
}

#[cfg(any(windows, test))]
fn select_windows(
    steps: &[Step],
    mut input: impl io::BufRead,
    mut output: impl Write,
    language: Language,
    resume: &str,
) -> Result<Option<Vec<bool>>, Failure> {
    writeln!(output, "{}", setup_message(language, "choose")).map_err(Failure::OutputFailed)?;
    let mut selected = Vec::with_capacity(steps.len());
    for step in steps {
        let label = step.review_label(language);
        if !step.available() {
            let reason = step.reason(language).unwrap_or_default();
            writeln!(output, "  [-] {label}: {reason}").map_err(Failure::OutputFailed)?;
            selected.push(false);
            continue;
        }
        let Some(include) = windows_setup_choice(
            &mut input,
            &mut output,
            &label,
            step.initially_selected(),
            resume,
        )?
        else {
            return Ok(None);
        };
        selected.push(include);
    }
    let title = setup_message(language, "review-title");
    writeln!(output, "\n{title}").map_err(Failure::OutputFailed)?;
    if !selected.contains(&true) {
        writeln!(output, "  {}", setup_message(language, "review-none"))
            .map_err(Failure::OutputFailed)?;
    }
    for (step, &include) in steps.iter().zip(&selected) {
        if include {
            writeln!(output, "  {}", step.review_label(language)).map_err(Failure::OutputFailed)?;
        }
    }
    let confirm = setup_message(language, "review-install");
    let apply = windows_setup_choice(&mut input, &mut output, &confirm, false, resume)?;
    Ok((apply == Some(true)).then_some(selected))
}

fn antigravity_steps() -> Vec<Step> {
    let hooks = Component::Hooks(HookAgent::Agy);
    let plan = match azami_cli::inspect_agent_hook_settings(HookAgent::Agy) {
        Ok(()) => azami_cli::inspect_antigravity_settings().map_err(|error| {
            (
                Component::Antigravity(AntigravitySetting::SharedServer),
                error,
            )
        }),
        Err(error) => Err((hooks, error)),
    };
    match plan {
        Ok(settings) => settings
            .into_iter()
            .map(|(setting, absent)| {
                let mut step = Step::new(Component::Antigravity(setting));
                if !absent {
                    step.applied(Applied::from((
                        Outcome::Preserved,
                        Some("azami config show".into()),
                    )));
                }
                step
            })
            .collect(),
        Err((component, error)) => {
            let mut step = Step::new(component);
            step.fail(Operation::Detect, error);
            vec![step]
        }
    }
}

pub(super) async fn run(
    yes: bool,
    agent: Option<HookAgent>,
    json: bool,
    selected_language: &mut Language,
    plugins: &[&dyn Plugin],
    language_explicit: bool,
) -> Result<(), Failure> {
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    let mut language = *selected_language;
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let language = *selected_language;
    let command = |yes| {
        let mut command = if language_explicit {
            format!("azami --lang {} setup", selected_language.tag())
        } else {
            String::from("azami setup")
        };
        if yes {
            command.push_str(" --yes");
        }
        if let Some(agent) = agent {
            command.push_str(" --agent ");
            command.push_str(agent.name());
        }
        if json {
            command.push_str(" --json");
        }
        command
    };
    let terminal_required = Failure::SetupTerminalRequired {
        next: command(true),
    };
    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    let resume = command(false);
    if !yes && (json || !io::stdin().is_terminal() || !io::stderr().is_terminal()) {
        return Err(terminal_required);
    }
    let mut report = Report {
        os: std::env::consts::OS,
        service_manager: SERVICE_MANAGER,
        getting_started: GETTING_STARTED,
        detected_agents: Vec::new(),
        steps: Vec::new(),
        registration_commands: Vec::new(),
        registration_diagnostics: Vec::new(),
    };
    for provider in HookAgent::ALL
        .into_iter()
        .filter(|provider| agent.is_none_or(|agent| *provider == agent))
    {
        let Some(skill_agent) = provider.skill_agent() else {
            if !cfg!(any(target_os = "macos", target_os = "linux")) {
                if agent.is_some() {
                    return Err(Failure::HookInstallUnsupported);
                }
                continue;
            }
            if skills::executable_on_path(provider.name()).is_some() {
                report.detected_agents.push(provider);
                report.steps.extend(antigravity_steps());
            } else if agent.is_some() {
                return Err(Failure::SetupAgentUnavailable);
            }
            continue;
        };
        match skills::probe_agent(skill_agent) {
            Ok(true) => {
                report.detected_agents.push(provider);
                report.steps.extend([
                    Step::new(Component::Skills(skill_agent)),
                    Step::new(Component::Hooks(provider)),
                ]);
            }
            Ok(false) if agent.is_some() => return Err(Failure::SetupAgentUnavailable),
            Ok(false) => {}
            Err(error) => {
                // An inaccessible configuration is different from an absent provider.
                let mut step = Step::new(Component::Skills(skill_agent));
                step.fail(Operation::Detect, error.into());
                report.steps.push(step);
                report.steps.push(Step::new(Component::Hooks(provider)));
            }
        }
    }
    if agent.is_none() && SERVICE_MANAGER.is_some() {
        report.steps.push(Step::new(Component::WorkerService));
    }
    if !yes && agent.is_none() && !plugins.is_empty() {
        let home = std::env::home_dir();
        let xdg = (!cfg!(windows))
            .then(|| std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from))
            .flatten();
        let local = azami_cli::LocalConfig::load(xdg.as_deref(), home.as_deref()).ok();
        for &plugin in plugins {
            let enabled = local
                .as_ref()
                .and_then(|local| local.worker_adapter(plugin.name()))
                .map(|worker| worker.enabled);
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            let enabled = enabled.map(|_| {
                local.as_ref().is_some_and(|local| {
                    super::composition::approved_terminal(local, home.as_deref(), xdg.as_deref())
                        .is_ok_and(|approval| approval.is_some())
                })
            });
            if let Some(offer) = plugin.setup(Selection::Automatic { enabled }).await {
                report.steps.push(Step::plugin(plugin, offer));
            }
        }
    }
    for step in &mut report.steps {
        if !step.available() {
            continue;
        }
        let inspected = step.component.inspect().await;
        if let Err(error) = inspected {
            let optional = matches!(error, Failure::HookInstallUnsupported)
                || matches!(step.component, Component::WorkerService)
                    && matches!(
                        error,
                        Failure::Service(
                            azami_cli::ServiceFailure::ProviderUnavailable
                                | azami_cli::ServiceFailure::ManagerUnavailable
                        )
                    );
            step.fail(Operation::Detect, error);
            if optional {
                step.outcome = Outcome::NotApplicable;
            }
        }
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    let mut preferences = Vec::new();
    let selected: Vec<bool> = if yes {
        if !json {
            show_detection(&report, language);
            eprintln!("{}", setup_message(language, "review-install"));
            for step in &report.steps {
                let label = step.review_label(language);
                if let Some(reason) = step.reason(language) {
                    eprintln!("  [-] {label}: {reason}");
                } else {
                    let mark = if step.initially_selected() { "x" } else { " " };
                    eprintln!("  [{mark}] {label}");
                }
            }
        }
        report.steps.iter().map(Step::initially_selected).collect()
    } else {
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        {
            preferences = preferences::editable(language, language_explicit);
            let selected = if report.steps.is_empty() && preferences.is_empty() {
                show_detection(&report, language);
                Vec::new()
            } else {
                let Some(selected) = terminal::select(&report.steps, &mut preferences, language)
                    .map_err(|error| input_failure(error, Some(resume.clone())))?
                else {
                    return Ok(());
                };
                selected
            };
            language = preferences::display_language(&preferences, language);
            *selected_language = language;
            selected
        }
        #[cfg(windows)]
        {
            show_detection(&report, language);
            let Some(selected) = select_windows(
                &report.steps,
                io::stdin().lock(),
                io::stderr().lock(),
                language,
                &resume,
            )?
            else {
                return Ok(());
            };
            selected
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
        return Err(terminal_required);
    };
    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    let (saved_name, managed) = if agent.is_none() {
        name_machine(yes, language, &resume)?
    } else {
        (None, false)
    };
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    let mut preference_failure = None;
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    if !yes {
        eprintln!("{}", setup_message(language, "applying"));
        for preference in preferences {
            if let Err(error) = preference.save_if_changed() {
                preference_failure = Some(error);
            }
        }
    }
    let skill_agents: Vec<_> = report
        .detected_agents
        .iter()
        .filter_map(|agent| agent.skill_agent())
        .collect();
    for (step, selected) in report.steps.iter_mut().zip(selected) {
        if !selected || !step.available() {
            continue;
        }
        if !yes {
            eprintln!("  … {}", step.review_label(language));
        }
        if step.offer.is_some() {
            let plugin = plugins
                .iter()
                .copied()
                .find(|plugin| Some(plugin.name()) == step.plugin_id)
                .expect("setup offer belongs to a declared plugin");
            if let Err(error) = apply_plugin(step, plugin, Action::Enable, &skill_agents).await {
                step.fail_plugin(error);
            }
            continue;
        }
        match step.component.install(json, language).await {
            Ok(result) => step.applied(result),
            Err((operation, error)) => step.fail(operation, *error),
        }
    }
    #[cfg(any(unix, windows))]
    match registration::command() {
        Ok(command) => report.registration_commands.extend(command),
        Err(error) => report.registration_diagnostics.push(error),
    }
    report
        .steps
        .retain(|step| step.offer.is_none() || !matches!(step.outcome, Outcome::Skipped));
    let mut next_commands = Vec::new();
    for step in &report.steps {
        if step.diagnostic.is_some()
            && !matches!(step.outcome, Outcome::NotApplicable)
            && let Some(command) = &step.next_command
            && !next_commands.contains(command)
        {
            next_commands.push(command.clone());
        }
    }
    if next_commands.is_empty()
        && report.steps.iter().any(|step| {
            matches!(
                (step.component, step.outcome),
                (
                    Component::Antigravity(AntigravitySetting::SharedServer),
                    Outcome::Ready
                )
            )
        })
        && let Some(title) = report.steps.iter_mut().find(|step| {
            matches!(
                (step.component, step.outcome),
                (
                    Component::Antigravity(AntigravitySetting::Title),
                    Outcome::Ready
                )
            )
        })
    {
        title.next_command = Some("agy".into());
    }
    let failure = if next_commands.is_empty() {
        None
    } else {
        Some(Failure::SetupIncomplete {
            setup: serde_json::to_value(&report)
                .map_err(|error| Failure::OutputFailed(error.into()))?
                .into(),
            next_commands,
        })
    };
    if json {
        if let Some(failure) = failure {
            return Err(failure);
        }
        return write_json(io::stdout().lock(), &SuccessReport { result: report })
            .map_err(Failure::OutputFailed);
    }
    let mut output = io::stdout().lock();
    if !yes {
        writeln!(output, "\n{}", setup_message(language, "results"))
            .map_err(Failure::OutputFailed)?;
    }
    for step in &report.steps {
        write_step(step, &mut output, language)?;
    }
    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    if let Some(name) = saved_name {
        let next = if report.registration_commands.is_empty()
            && report.registration_diagnostics.is_empty()
        {
            if managed {
                "azami worker restart".into()
            } else {
                setup_message(language, "name-foreground")
            }
        } else {
            String::new()
        };
        let saved = setup_message(language, "name-saved");
        writeln!(output, "{}", format!("{saved} ({name}) {next}").trim_end())
            .map_err(Failure::OutputFailed)?;
    }
    if failure.is_none() {
        writeln!(
            output,
            "{}: {}",
            setup_message(language, "getting-started"),
            GETTING_STARTED
        )
        .map_err(Failure::OutputFailed)?;
    }
    if !report.registration_commands.is_empty() {
        writeln!(output, "\n{}", setup_message(language, "registration"))
            .map_err(Failure::OutputFailed)?;
        for command in &report.registration_commands {
            writeln!(output, "  {command}").map_err(Failure::OutputFailed)?;
        }
    }
    output.flush().map_err(Failure::OutputFailed)?;
    drop(output);
    for error in &report.registration_diagnostics {
        eprintln!("{}", error.terminal_report(language));
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    if let Some(error) = preference_failure {
        let mut output = io::stdout().lock();
        // Preserve the earlier failure if the terminal cannot show these results.
        let diagnostic = error.terminal_report(language);
        let _ = writeln!(output, "{diagnostic}")
            .and_then(|()| writeln!(output, "exit_code: {}", diagnostic.exit_code));
        return Err(failure.unwrap_or(error));
    }
    failure.map_or(Ok(()), Err)
}

fn show_detection(report: &Report, language: Language) {
    let agents = report
        .detected_agents
        .iter()
        .map(|agent| agent.name())
        .collect::<Vec<_>>();
    let agents = if agents.is_empty() {
        "-".into()
    } else {
        agents.join(", ")
    };
    eprintln!(
        "{}: {} / {}, {}: {agents}",
        setup_message(language, "environment"),
        report.os,
        report.service_manager.unwrap_or("-"),
        setup_message(language, "agents")
    );
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn worker_registration_settings() -> Result<(Option<String>, u64), Failure> {
    use azami_config::{Environment, Invocation, resolve_worker};
    let home = std::env::home_dir();
    let xdg = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
    let local = azami_cli::LocalConfig::load(xdg.as_deref(), home.as_deref())
        .map_err(super::formation_configuration_failure)?;
    let environment = Environment::capture(|_| None);
    let origin_file = super::worker_origin_path(xdg.as_deref(), home.as_deref());
    let mut settings = resolve_worker(
        local.inputs(),
        &environment,
        &Invocation::default(),
        None,
        None,
    )
    .map_err(super::worker_config_failure)?;
    super::apply_saved_worker_origin(&mut settings, origin_file.as_deref())?;
    let budget = settings.non_replayable_unary_deadline_ms().get();
    Ok((
        settings
            .server_url
            .map(|origin| origin.value.origin().ascii_serialization()),
        budget,
    ))
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn worker_needs_enrollment() -> Result<bool, Failure> {
    worker_enrollment_status().map(|(_, missing)| missing)
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn worker_enrollment_status() -> Result<(Option<String>, bool), Failure> {
    let (origin, budget) = worker_registration_settings()?;
    let Some(origin) = origin else {
        return Ok((None, true));
    };
    let missing = match super::enrolled_worker_client(&origin, budget) {
        Ok(_) => false,
        Err(Failure::WorkerEnrollmentMissing) => true,
        Err(error) => return Err(error),
    };
    Ok((Some(origin), missing))
}

#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
mod tests {
    use super::{Component, Step, WorkerStatus, write_step};
    use crate::managed_worker::InstallOutcome;
    use azami_cli::{Failure, Language, ServiceFailure};

    fn plugin_change_report(
        change: Result<(), Failure>,
        restart: Result<(), Failure>,
    ) -> (serde_json::Value, String) {
        let mut step = Step::new(Component::Plugin);
        let error = step.finish_plugin_change(change, restart).unwrap_err();
        step.fail_plugin(error);
        let mut text = Vec::new();
        write_step(&step, &mut text, Language::English).unwrap();
        (
            serde_json::to_value(step).unwrap(),
            String::from_utf8(text).unwrap(),
        )
    }

    fn plugin_removal_failure() -> Failure {
        Failure::SetupPluginFailed {
            path: "fixture".into(),
            inspect: false,
            next: "azami plugin uninstall fixture".into(),
            reason_key: "cli-error-setup-plugin-exit",
            detail: "1".into(),
            source: Box::new(std::io::Error::other("plugin removal failed")),
        }
    }

    fn config_save_failure() -> Failure {
        Failure::SetupPluginConfig {
            path: None,
            source: std::io::Error::other("configuration write failed"),
        }
    }

    fn worker_restart_failure() -> Failure {
        Failure::Service(ServiceFailure::StartFailed)
    }

    #[test]
    fn plugin_change_reports_removal_and_worker_restart_failures() {
        assert_reports_both_failures(plugin_removal_failure);
    }

    #[test]
    fn plugin_change_reports_config_save_and_worker_restart_failures() {
        assert_reports_both_failures(config_save_failure);
    }

    fn assert_reports_both_failures(primary: fn() -> Failure) {
        let (single, single_text) = plugin_change_report(Err(primary()), Ok(()));
        let (combined, text) = plugin_change_report(Err(primary()), Err(worker_restart_failure()));
        assert_eq!(combined["diagnostic"], single["diagnostic"]);
        assert_eq!(
            combined["worker_restart_unconfirmed"]["code"],
            worker_restart_failure().report().code
        );
        assert!(text.starts_with(&single_text));
        assert!(text.contains("Worker service status unconfirmed"));
        assert!(text.contains("The service did not start."));
    }

    #[test]
    fn plugin_change_keeps_single_failure_diagnostics() {
        for (change, restart, expected) in [
            (
                Err(plugin_removal_failure()),
                Ok(()),
                plugin_removal_failure(),
            ),
            (Err(config_save_failure()), Ok(()), config_save_failure()),
            (
                Ok(()),
                Err(worker_restart_failure()),
                worker_restart_failure(),
            ),
        ] {
            let (report, text) = plugin_change_report(change, restart);
            assert_eq!(report["diagnostic"]["code"], expected.report().code);
            assert!(report.get("worker_restart_unconfirmed").is_none());
            assert!(!text.contains("Worker service status unconfirmed"));
        }
    }

    #[test]
    fn setup_name_keeps_explicit_values_and_allows_a_missing_os_name() {
        use super::name_candidate;
        assert_eq!(name_candidate(None, None), None);
        assert_eq!(name_candidate(None, Some("fixture.local")), Some("fixture"));
        assert_eq!(name_candidate(None, Some("bad\nname")), None);
        assert_eq!(name_candidate(Some(""), Some("fixture")), Some(""));
        assert_eq!(
            name_candidate(Some("chosen.local"), None),
            Some("chosen.local")
        );
    }

    #[test]
    fn worker_install_status_keeps_stopped_and_unconfirmed_distinct() {
        let status = WorkerStatus {
            loaded: true,
            state: "stopped".into(),
            readiness: "unknown",
        };
        for (installer, expected) in [
            (InstallOutcome::LeftStopped, "left-stopped"),
            (InstallOutcome::Unconfirmed, "unconfirmed"),
        ] {
            assert_eq!(status.outcome(Some(installer)).key(), expected);
        }
    }

    #[test]
    fn a_failed_or_unloaded_initial_worker_is_not_ready() {
        for (loaded, state, expected) in [
            (true, "failed", "not-running"),
            (false, "not_loaded", "not-running"),
            (true, "running", "running"),
        ] {
            let status = WorkerStatus {
                loaded,
                state: state.into(),
                readiness: "unknown",
            };
            assert_eq!(status.outcome(None).key(), expected);
            let mut text = Vec::new();
            status
                .write(&mut text, azami_cli::Language::English)
                .unwrap();
            assert!(String::from_utf8(text).unwrap().contains(&format!(
                "loaded={loaded}, state={state}, readiness=unknown"
            )));
        }
    }
}

#[cfg(test)]
mod windows_setup_tests {
    use super::*;
    use std::io::Cursor;

    const RESUME: &str = "azami --lang ja setup --agent claude";

    #[test]
    fn windows_setup_selects_available_steps_and_confirms_the_review() {
        let mut hook = Step::new(Component::Hooks(azami_cli::HookAgent::Claude));
        hook.fail(Operation::Detect, Failure::HookInstallUnsupported);
        let steps = [Step::new(Component::Skills(Agent::Claude)), hook];
        let mut output = Vec::new();
        let run = |input, output| {
            select_windows(
                &steps,
                Cursor::new(input),
                output,
                Language::Japanese,
                RESUME,
            )
        };
        assert_eq!(
            run(b"\r\ny\r\n".as_slice(), &mut output).unwrap(),
            Some(vec![true, false])
        );
        assert_eq!(
            run(b"n\r\ny\r\n".as_slice(), &mut Vec::new()).unwrap(),
            Some(vec![false, false])
        );
        let output = String::from_utf8(output).unwrap();
        assert!(output.contains(&setup_message(Language::Japanese, "review-title")));
        assert!(output.contains("(claude)"));
    }

    #[test]
    fn windows_setup_stops_on_eof_or_cancel_without_selecting_a_plan() {
        let steps = [Step::new(Component::Skills(Agent::Codex))];
        for input in [b"".as_slice(), b"y\r\n", b"y\r\ny", b"\x1a\r\n"] {
            let failure = select_windows(
                &steps,
                Cursor::new(input),
                io::sink(),
                Language::Japanese,
                RESUME,
            );
            assert!(
                matches!(failure, Err(Failure::SetupInputClosed { next: Some(next) }) if next == RESUME)
            );
        }
        for input in [b"q\r\n".as_slice(), b"y\r\n\x03\r\n", b"y\r\n\r\n"] {
            let cancelled = select_windows(
                &steps,
                Cursor::new(input),
                io::sink(),
                Language::English,
                RESUME,
            );
            assert!(cancelled.unwrap().is_none());
        }
    }
}
