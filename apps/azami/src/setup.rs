//! Local setup coordinates the existing installers and reports their outcomes.

use std::{
    io::{self, IsTerminal as _, Write as _},
    path::{Path, PathBuf},
};

use azami_cli::{
    Failure, Language, SetupHerdrError, SuccessReport, setup_message,
    skills::{self, Agent, SkillsCommand},
    write_json,
};
use serde::Serialize;

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod preferences;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod registration;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod terminal;

#[derive(Clone, Copy, Serialize)]
#[serde(tag = "component", content = "agent", rename_all = "snake_case")]
enum Component {
    Skills(Agent),
    Hooks(Agent),
    HerdrPlugin,
    WorkerService,
}

impl Component {
    fn label(self, language: Language) -> String {
        let (key, agent) = match self {
            Self::Skills(agent) => ("skills", Some(agent)),
            Self::Hooks(agent) => ("hooks", Some(agent)),
            Self::HerdrPlugin => ("herdr", None),
            Self::WorkerService => ("worker", None),
        };
        let label = setup_message(language, key);
        match agent {
            Some(agent) => format!("{label} ({})", agent.name()),
            None => label,
        }
    }

    fn retry(self) -> String {
        match self {
            Self::Skills(agent) => format!("azami skills install --agent {}", agent.name()),
            Self::Hooks(agent) => format!("azami hooks install --agent {}", agent.name()),
            Self::HerdrPlugin => bundled_manifest().map_or_else(
                || "herdr plugin link --help".into(),
                |manifest| herdr_link_command(&manifest, "--disabled"),
            ),
            Self::WorkerService => "azami worker install".into(),
        }
    }

    fn path(self, herdr: Option<&Path>, operation: Operation) -> Option<PathBuf> {
        match self {
            Self::Hooks(agent) => azami_cli::agent_hook_settings_path(agent),
            Self::HerdrPlugin if matches!(operation, Operation::Detect) => {
                herdr.map(Path::to_owned)
            }
            Self::HerdrPlugin => bundled_manifest(),
            Self::Skills(_) | Self::WorkerService => None,
        }
    }

    async fn inspect(self, herdr: Option<&Path>) -> Result<(), Failure> {
        match self {
            Self::Skills(agent) => skills::inspect_agent_skills(agent).map_err(Failure::from),
            Self::Hooks(agent) => azami_cli::inspect_agent_hook_settings(agent),
            Self::HerdrPlugin => {
                let herdr = herdr.expect("detected Herdr executable");
                let mut process = herdr_process(herdr);
                // The offline plugin list can create the Herdr lock file.
                // The executable probe is read-only before setup is confirmed.
                herdr_action(process.arg("--version"), herdr, "herdr --version")
                    .await
                    .map(|_| ())
            }
            Self::WorkerService => {
                #[cfg(any(target_os = "macos", target_os = "linux"))]
                if !worker_needs_enrollment()? {
                    super::worker_service::inspect_setup_state()?;
                }
                Ok(())
            }
        }
    }

    async fn install(
        self,
        non_interactive: bool,
        herdr: Option<&Path>,
        json: bool,
        language: Language,
    ) -> Result<(Outcome, Option<String>), (Operation, Box<Failure>)> {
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
            Self::HerdrPlugin => {
                let herdr = herdr.expect("Herdr plugin selection requires detected Herdr");
                let plugins = inspect_herdr(herdr)
                    .await
                    .map_err(|error| (Operation::Detect, Box::new(error)))?;
                return install_herdr(herdr, plugins, non_interactive)
                    .await
                    .map_err(install_error);
            }
            Self::WorkerService => {
                #[cfg(any(target_os = "macos", target_os = "linux"))]
                {
                    use azami_cli::WorkerCommand;
                    if worker_needs_enrollment()
                        .map_err(|error| (Operation::Detect, Box::new(error)))?
                    {
                        return Ok((Outcome::Deferred, None));
                    }
                    super::worker_service::run_with_output(
                        None,
                        &WorkerCommand::Install {
                            executable: None,
                            working_directory: None,
                        },
                        json,
                        language,
                        false,
                    )
                    .await
                    .map_err(install_error)?;
                }
            }
        }
        Ok((Outcome::Ready, None))
    }
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum Outcome {
    Ready,
    Skipped,
    Disabled,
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
            Self::Deferred => "deferred",
            Self::Failed => "failed",
            Self::Unavailable => "unavailable",
        }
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
            next_command: None,
        }
    }

    fn available(&self) -> bool {
        !matches!(self.outcome, Outcome::Unavailable)
    }

    fn fail(&mut self, operation: Operation, error: Failure, herdr: Option<&Path>) {
        self.outcome = match operation {
            Operation::Detect => Outcome::Unavailable,
            Operation::Install => Outcome::Failed,
        };
        self.operation = Some(operation);
        self.path = match &error {
            Failure::SetupHerdrFailed { path, .. } => Some(path.clone()),
            Failure::Skills(error) => error.path().map(Path::to_owned),
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            Failure::Service(_) if matches!(self.component, Component::WorkerService) => {
                super::worker_service::setup_definition()
            }
            _ => self.component.path(herdr, operation),
        }
        .map(|path| path.to_string_lossy().into_owned());
        self.next_command = Some(match (&error, self.component, operation) {
            (Failure::SetupHerdrFailed { next, .. }, _, _) => next.clone(),
            (_, Component::Skills(_), Operation::Detect) => "azami skills status".into(),
            (Failure::InvalidConfiguration { .. }, Component::WorkerService, Operation::Detect) => {
                "azami config explain".into()
            }
            (_, Component::WorkerService, Operation::Detect) => "azami worker status".into(),
            _ => self.component.retry(),
        });
        self.diagnostic = Some(error);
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
struct Report {
    os: &'static str,
    service_manager: Option<&'static str>,
    detected_agents: Vec<Agent>,
    herdr_detected: bool,
    steps: Vec<Step>,
    registration_commands: Vec<String>,
}

const SERVICE_MANAGER: Option<&str> = if cfg!(target_os = "macos") {
    Some("launchd")
} else if cfg!(target_os = "linux") {
    Some("systemd")
} else {
    None
};

pub(super) async fn run(
    yes: bool,
    agent: Option<Agent>,
    json: bool,
    mut language: Language,
    language_explicit: bool,
) -> Result<(), Failure> {
    if !yes && (json || !io::stdin().is_terminal() || !io::stderr().is_terminal()) {
        return Err(Failure::SetupTerminalRequired);
    }
    let herdr = skills::executable_on_path("herdr");
    let mut report = Report {
        os: std::env::consts::OS,
        service_manager: SERVICE_MANAGER,
        detected_agents: Vec::new(),
        herdr_detected: herdr.is_some(),
        steps: Vec::new(),
        registration_commands: Vec::new(),
    };
    for provider in [Agent::Claude, Agent::Codex]
        .into_iter()
        .filter(|provider| agent.is_none_or(|agent| *provider == agent))
    {
        match skills::probe_agent(provider) {
            Ok(true) => {
                report.detected_agents.push(provider);
                report.steps.extend([
                    Step::new(Component::Skills(provider)),
                    Step::new(Component::Hooks(provider)),
                ]);
            }
            Ok(false) if agent.is_some() => return Err(Failure::SetupAgentUnavailable),
            Ok(false) => {}
            Err(error) => {
                // An inaccessible configuration is different from an absent provider.
                let mut step = Step::new(Component::Skills(provider));
                step.fail(Operation::Detect, error.into(), None);
                report.steps.push(step);
                report.steps.push(Step::new(Component::Hooks(provider)));
            }
        }
    }
    if agent.is_none() {
        if herdr.is_some() && SERVICE_MANAGER.is_some() {
            report.steps.push(Step::new(Component::HerdrPlugin));
        }
        if SERVICE_MANAGER.is_some() {
            report.steps.push(Step::new(Component::WorkerService));
        }
    }
    for step in &mut report.steps {
        if step.available()
            && let Err(error) = step.component.inspect(herdr.as_deref()).await
        {
            step.fail(Operation::Detect, error, herdr.as_deref());
        }
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    let mut preference_failure = None;
    let selected = if yes {
        if !json {
            show_detection(&report, language);
        }
        report.steps.iter().map(Step::available).collect()
    } else {
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        {
            let mut preferences = preferences::editable(language, language_explicit);
            let selected = if report.steps.is_empty() && preferences.is_empty() {
                show_detection(&report, language);
                Vec::new()
            } else {
                let Some(selected) = terminal::select(&report.steps, &mut preferences, language)
                    .map_err(Failure::OutputFailed)?
                else {
                    return Ok(());
                };
                selected
            };
            language = preferences::display_language(&preferences, language);
            eprintln!("{}", setup_message(language, "applying"));
            for preference in preferences {
                if let Err(error) = preference.save_if_changed() {
                    preference_failure = Some(error);
                }
            }
            selected
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        return Err(Failure::SetupTerminalRequired);
    };
    for (step, selected) in report.steps.iter_mut().zip(selected) {
        if !selected || !step.available() {
            continue;
        }
        let component = step.component;
        if !yes {
            eprintln!("  … {}", component.label(language));
        }
        match component
            .install(yes, herdr.as_deref(), json, language)
            .await
        {
            Ok((outcome, next_command)) => {
                step.outcome = outcome;
                step.next_command = next_command;
            }
            Err((operation, error)) => step.fail(operation, *error, herdr.as_deref()),
        }
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    let registration = registration::Registration::detect();
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        report.registration_commands = registration.commands();
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    let worker_deferred = report.steps.iter().any(|step| {
        matches!(step.component, Component::WorkerService)
            && matches!(step.outcome, Outcome::Deferred)
    });
    let mut next_commands = Vec::new();
    for step in &report.steps {
        if step.diagnostic.is_some()
            && let Some(command) = &step.next_command
            && !next_commands.contains(command)
        {
            next_commands.push(command.clone());
        }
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
    for step in report.steps {
        writeln!(
            output,
            "{}: {}",
            step.component.label(language),
            setup_message(language, step.outcome.key())
        )
        .map_err(Failure::OutputFailed)?;
        if let (Some(operation), Some(error), Some(reason)) = (
            step.operation,
            step.diagnostic.as_ref(),
            step.reason(language),
        ) {
            let key = match operation {
                Operation::Detect => "detect-operation",
                Operation::Install => "install-operation",
            };
            writeln!(output, "  {}", setup_message(language, key))
                .map_err(Failure::OutputFailed)?;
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
        } else if let Some(command) = step.next_command {
            writeln!(output, "  {}: {command}", setup_message(language, "next"))
                .map_err(Failure::OutputFailed)?;
        }
    }
    output.flush().map_err(Failure::OutputFailed)?;
    drop(output);
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    let registration_result = if yes {
        Ok(None)
    } else {
        registration.offer(language).await
    };
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    let registered = registration_result.as_ref().is_ok_and(Option::is_some);
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let registered = false;
    if !registered && !report.registration_commands.is_empty() {
        let mut output = io::stdout().lock();
        writeln!(output, "\n{}", setup_message(language, "registration"))
            .map_err(Failure::OutputFailed)?;
        for command in report.registration_commands {
            writeln!(output, "  {command}").map_err(Failure::OutputFailed)?;
        }
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    let registration_result =
        match registration_result {
            Ok(Some(
                crate::code_enrollment::Scopes::Worker | crate::code_enrollment::Scopes::Both,
            )) if worker_deferred => Component::WorkerService
                .install(false, None, false, language)
                .await
                .map(|_| ())
                .map_err(|(_, error)| *error),
            Ok(_) => Ok(()),
            Err(error) => Err(error),
        };
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    if let Err(error) = registration_result {
        if failure.is_some() || preference_failure.is_some() {
            eprintln!("{}", error.terminal_report(language));
        } else {
            return Err(error);
        }
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    if let Some(error) = preference_failure {
        let mut output = io::stdout().lock();
        // Keep the localized preference failure with the installer results if
        // a component failure also needs to be returned.
        let diagnostic = error.terminal_report(language);
        writeln!(output, "{diagnostic}").map_err(Failure::OutputFailed)?;
        writeln!(output, "exit_code: {}", diagnostic.exit_code).map_err(Failure::OutputFailed)?;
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
    let herdr = setup_message(
        language,
        if report.herdr_detected {
            "detected"
        } else {
            "absent"
        },
    );
    eprintln!(
        "{}: {} / {}, {}: {agents}, Herdr: {herdr}",
        setup_message(language, "environment"),
        report.os,
        report.service_manager.unwrap_or("-"),
        setup_message(language, "agents")
    );
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn worker_registration_settings() -> Result<(Option<String>, u64), Failure> {
    use azami_config::{Environment, Invocation, resolve_worker};
    let home = std::env::var_os("HOME").map(PathBuf::from);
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

#[derive(serde::Deserialize)]
struct PluginList {
    result: Plugins,
}

#[derive(serde::Deserialize)]
struct Plugins {
    plugins: Vec<HerdrPlugin>,
}

#[derive(serde::Deserialize)]
struct HerdrPlugin {
    manifest_path: PathBuf,
    enabled: bool,
    source: Option<HerdrPluginSource>,
}

#[derive(serde::Deserialize)]
struct HerdrPluginSource {
    kind: String,
}

const HERDR_STATUS_COMMAND: &str = "herdr plugin list --plugin azami --json";
const HERDR_TIMEOUT_SECS: u64 = 5;

async fn inspect_herdr(herdr: &Path) -> Result<PluginList, Failure> {
    let mut process = herdr_process(herdr);
    process.args(["plugin", "list", "--plugin", "azami", "--json"]);
    let output = herdr_action(&mut process, herdr, HERDR_STATUS_COMMAND).await?;
    serde_json::from_slice(&output.stdout).map_err(|error| Failure::SetupHerdrFailed {
        path: herdr.to_owned(),
        next: HERDR_STATUS_COMMAND.into(),
        reason: SetupHerdrError::InvalidStatus {
            line: error.line(),
            column: error.column(),
        },
    })
}

fn herdr_process(executable: &Path) -> tokio::process::Command {
    let mut process = tokio::process::Command::new(executable);
    process
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    process
}

async fn install_herdr(
    herdr: &Path,
    list: PluginList,
    non_interactive: bool,
) -> Result<(Outcome, Option<String>), Failure> {
    let manifest = bundled_manifest();
    let action = |command: &'static str| {
        let mut process = herdr_process(herdr);
        process.args(["plugin", command]);
        process
    };
    let enabled = if let Some(plugin) = list.result.plugins.first() {
        let local = plugin
            .source
            .as_ref()
            .is_some_and(|source| source.kind == "local");
        let replace = (local || plugin.source.is_none())
            && manifest.as_ref().is_some_and(|manifest| {
                manifest != &plugin.manifest_path
                    && same_homebrew_package(&plugin.manifest_path, manifest)
            });
        if !replace {
            let inaccessible = |error| Failure::SetupHerdrFailed {
                path: plugin.manifest_path.clone(),
                next: HERDR_STATUS_COMMAND.into(),
                reason: SetupHerdrError::Io(error),
            };
            if !plugin
                .manifest_path
                .metadata()
                .map_err(inaccessible)?
                .is_file()
            {
                return Err(inaccessible(io::Error::from(io::ErrorKind::InvalidData)));
            }
            if plugin.enabled {
                return Ok((Outcome::Ready, None));
            }
            if local
                || (plugin.source.is_none() && manifest.as_ref() == Some(&plugin.manifest_path))
            {
                if non_interactive {
                    return Ok((
                        Outcome::Disabled,
                        Some(herdr_link_command(&plugin.manifest_path, "--enabled")),
                    ));
                }
                link_herdr(herdr, &plugin.manifest_path, "--enabled").await?;
            } else {
                const ENABLE: &str = "herdr plugin enable azami";
                if non_interactive {
                    return Ok((Outcome::Disabled, Some(ENABLE.into())));
                }
                herdr_action(action("enable").arg("azami"), &plugin.manifest_path, ENABLE).await?;
            }
            return Ok((Outcome::Ready, None));
        }
        plugin.enabled || !non_interactive
    } else {
        !non_interactive
    };
    let manifest = manifest.ok_or(Failure::SetupHerdrManifestMissing)?;
    let flag = if enabled { "--enabled" } else { "--disabled" };
    link_herdr(herdr, &manifest, flag).await?;
    Ok(if enabled {
        (Outcome::Ready, None)
    } else {
        (
            Outcome::Disabled,
            Some(herdr_link_command(&manifest, "--enabled")),
        )
    })
}

fn herdr_link_command(manifest: &Path, flag: &str) -> String {
    format!(
        "herdr plugin link {} {flag}",
        azami_cli::quote_shell_word(&manifest.to_string_lossy())
    )
}

async fn link_herdr(herdr: &Path, manifest: &Path, flag: &str) -> Result<(), Failure> {
    let mut process = herdr_process(herdr);
    process.args(["plugin", "link"]).arg(manifest).arg(flag);
    herdr_action(&mut process, manifest, &herdr_link_command(manifest, flag)).await?;
    Ok(())
}

fn same_homebrew_package(previous: &Path, current: &Path) -> bool {
    fn cellar_formula(path: &Path) -> Option<&Path> {
        if !path.ends_with("share/azami/herdr/herdr-plugin.toml") {
            return None;
        }
        let formula = path.ancestors().nth(5)?;
        (formula.ends_with("Cellar/azami")).then_some(formula)
    }
    cellar_formula(previous).is_some_and(|formula| cellar_formula(current) == Some(formula))
}

async fn herdr_action(
    process: &mut tokio::process::Command,
    path: &Path,
    next: &str,
) -> Result<std::process::Output, Failure> {
    let failed = |reason| Failure::SetupHerdrFailed {
        path: path.to_owned(),
        next: next.into(),
        reason,
    };
    let output = tokio::time::timeout(
        std::time::Duration::from_secs(HERDR_TIMEOUT_SECS),
        process.output(),
    )
    .await
    .map_err(|_| failed(SetupHerdrError::Timeout(HERDR_TIMEOUT_SECS)))?
    .map_err(|error| failed(error.into()))?;
    if output.status.success() {
        return Ok(output);
    }
    // Manager output can contain inherited environment values. Classify known
    // connection errors without relaying the child output.
    let stderr = String::from_utf8_lossy(&output.stderr);
    let reason = if stderr.contains("Connection refused")
        || stderr.contains("failed to connect")
        || stderr.contains("server_not_running")
    {
        SetupHerdrError::Connection(output.status)
    } else {
        SetupHerdrError::Exit(output.status)
    };
    Err(failed(reason))
}

fn bundled_manifest() -> Option<PathBuf> {
    let executable = std::env::current_exe().ok()?;
    let bin = executable.parent()?;
    [bin.parent()?.join("share/azami/herdr"), bin.join("popup")]
        .into_iter()
        .chain(
            bin.parent()
                .and_then(Path::parent)
                .map(|root| root.join("plugins/herdr/popup")),
        )
        .map(|directory| directory.join("herdr-plugin.toml"))
        .find_map(|manifest| manifest.canonicalize().ok().filter(|path| path.is_file()))
}
