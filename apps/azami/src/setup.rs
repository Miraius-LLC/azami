//! Local setup coordinates the existing installers and reports their outcomes.

use std::{
    io::{self, IsTerminal as _, Write as _},
    path::{Path, PathBuf},
};

use azami_cli::{
    Failure, Language, SuccessReport, setup_message,
    skills::{self, Agent, SkillsCommand},
    write_json,
};
use serde::Serialize;

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod preferences;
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
                |manifest| {
                    format!(
                        "herdr plugin link {} --disabled",
                        azami_cli::quote_shell_word(&manifest.to_string_lossy())
                    )
                },
            ),
            Self::WorkerService => "azami worker install".into(),
        }
    }

    async fn install(
        self,
        non_interactive: bool,
        herdr: Option<&Path>,
        json: bool,
        language: Language,
    ) -> Result<Outcome, Failure> {
        match self {
            Self::Skills(agent) => skills::execute_to(
                SkillsCommand::Install { agent: Some(agent) },
                json,
                if json { Language::English } else { language },
                io::sink(),
            )?,
            Self::Hooks(agent) => {
                let outcome = super::install_hooks(Some(agent))?;
                if !json {
                    outcome
                        .write(io::stderr().lock(), false, language)
                        .map_err(Failure::OutputFailed)?;
                }
            }
            Self::HerdrPlugin => {
                return install_herdr(
                    herdr.expect("Herdr plugin selection requires detected Herdr"),
                    non_interactive,
                )
                .await;
            }
            Self::WorkerService => {
                #[cfg(any(target_os = "macos", target_os = "linux"))]
                {
                    use azami_cli::WorkerCommand;
                    if worker_needs_enrollment()? {
                        return Ok(Outcome::Deferred);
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
                    .await?;
                }
            }
        }
        Ok(Outcome::Ready)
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
}
impl Outcome {
    fn key(self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::Skipped => "skipped",
            Self::Disabled => "disabled",
            Self::Deferred => "deferred",
            Self::Failed => "failed",
        }
    }
}

#[derive(Serialize)]
struct Step {
    #[serde(flatten)]
    component: Component,
    outcome: Outcome,
    #[serde(skip_serializing_if = "Option::is_none")]
    diagnostic: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    next_command: Option<String>,
}

#[derive(Serialize)]
struct Report {
    os: &'static str,
    service_manager: Option<&'static str>,
    detected_agents: Vec<Agent>,
    herdr_detected: bool,
    steps: Vec<Step>,
    registration_commands: Vec<&'static str>,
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
    let detected_agents = skills::detected_agents();
    if agent.is_some_and(|agent| !detected_agents.contains(&agent)) {
        return Err(Failure::SetupAgentUnavailable);
    }
    let herdr = skills::executable_on_path("herdr");
    let mut report = Report {
        os: std::env::consts::OS,
        service_manager: SERVICE_MANAGER,
        detected_agents,
        herdr_detected: herdr.is_some(),
        steps: Vec::new(),
        registration_commands: Vec::new(),
    };
    let mut components = Vec::new();
    for provider in [Agent::Claude, Agent::Codex]
        .into_iter()
        .filter(|provider| {
            report.detected_agents.contains(provider)
                && agent.is_none_or(|agent| *provider == agent)
        })
    {
        components.extend([Component::Skills(provider), Component::Hooks(provider)]);
    }
    if agent.is_none() {
        if herdr.is_some() && SERVICE_MANAGER.is_some() {
            components.push(Component::HerdrPlugin);
        }
        if SERVICE_MANAGER.is_some() {
            components.push(Component::WorkerService);
        }
    }
    let selected = if yes {
        if !json {
            show_detection(&report, language);
        }
        vec![true; components.len()]
    } else {
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        {
            let mut preferences = preferences::editable(language, language_explicit);
            let selected = if components.is_empty() && preferences.is_empty() {
                show_detection(&report, language);
                Vec::new()
            } else {
                let Some(selected) = terminal::select(&components, &mut preferences, language)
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
                    eprintln!("{}", error.terminal_report(language));
                }
            }
            selected
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        return Err(Failure::SetupTerminalRequired);
    };
    for (component, selected) in components.into_iter().zip(selected) {
        let mut step = Step {
            component,
            outcome: Outcome::Skipped,
            diagnostic: None,
            next_command: None,
        };
        if selected {
            if !yes {
                eprintln!("  … {}", component.label(language));
            }
            match component
                .install(yes, herdr.as_deref(), json, language)
                .await
            {
                Ok(outcome) => {
                    step.outcome = outcome;
                    if matches!(outcome, Outcome::Disabled) {
                        step.next_command = Some("herdr plugin enable azami".into());
                    }
                }
                Err(error) => {
                    step.outcome = Outcome::Failed;
                    step.next_command = Some(component.retry());
                    if json {
                        step.diagnostic = Some(
                            serde_json::to_value(error.report())
                                .map_err(|error| Failure::OutputFailed(error.into()))?,
                        );
                    } else {
                        eprintln!("{}", error.terminal_report(language));
                    }
                }
            }
        }
        report.steps.push(step);
    }
    report.registration_commands = registration_commands();
    if json {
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
        if let Some(command) = step.next_command {
            writeln!(output, "  {}: {command}", setup_message(language, "next"))
                .map_err(Failure::OutputFailed)?;
        }
    }
    if !report.registration_commands.is_empty() {
        writeln!(output, "\n{}", setup_message(language, "registration"))
            .map_err(Failure::OutputFailed)?;
        for command in report.registration_commands {
            writeln!(output, "  {command}").map_err(Failure::OutputFailed)?;
        }
    }
    Ok(())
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

// Unit 4 can use these local enrollment checks to dispatch the shared terminal flow.
fn registration_commands() -> Vec<&'static str> {
    let mut commands = Vec::new();
    match super::configured_operator_client() {
        Err(Failure::MissingFormationServerOrigin) => {
            commands.push("azami config explain");
            commands.push("azami operator save");
        }
        Err(Failure::MissingOperatorCredential) => commands.push(if super::stdin_is_terminal() {
            "azami operator save"
        } else {
            "azami operator --help"
        }),
        _ => {}
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    if matches!(worker_needs_enrollment(), Ok(true)) {
        commands.push("azami worker join SERVER");
    }
    commands
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn worker_needs_enrollment() -> Result<bool, Failure> {
    use azami_config::{Environment, Invocation, resolve_worker};
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let xdg = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
    let local = azami_cli::LocalConfig::load(xdg.as_deref(), home.as_deref())
        .map_err(super::worker_config_failure)?;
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
    let Some(origin) = &settings.server_url else {
        return Ok(true);
    };
    match super::enrolled_worker_client(
        origin.value.as_str(),
        settings.non_replayable_unary_deadline_ms().get(),
    ) {
        Ok(_) => Ok(false),
        Err(Failure::WorkerEnrollmentMissing) => Ok(true),
        Err(error) => Err(error),
    }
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
}

async fn install_herdr(herdr: &Path, non_interactive: bool) -> Result<Outcome, Failure> {
    let output = tokio::process::Command::new(herdr)
        .args(["plugin", "list", "--plugin", "azami", "--json"])
        .stdin(std::process::Stdio::null())
        .output()
        .await
        .map_err(|_| Failure::SetupHerdrFailed)?;
    if !output.status.success() {
        return Err(Failure::SetupHerdrFailed);
    }
    let list: PluginList =
        serde_json::from_slice(&output.stdout).map_err(|_| Failure::SetupHerdrFailed)?;
    let manifest = bundled_manifest();
    let action = |command: &'static str| {
        let mut process = tokio::process::Command::new(herdr);
        process
            .args(["plugin", command])
            .stdin(std::process::Stdio::null());
        process
    };
    let enabled = if let Some(plugin) = list.result.plugins.first() {
        let replace = manifest.as_ref().is_some_and(|manifest| {
            manifest != &plugin.manifest_path
                && same_homebrew_package(&plugin.manifest_path, manifest)
        });
        if !replace {
            if !plugin.manifest_path.is_file() {
                return Err(Failure::SetupHerdrFailed);
            }
            if plugin.enabled {
                return Ok(Outcome::Ready);
            }
            if non_interactive {
                return Ok(Outcome::Disabled);
            }
            herdr_action(action("enable").arg("azami")).await?;
            return Ok(Outcome::Ready);
        }
        plugin.enabled || !non_interactive
    } else {
        !non_interactive
    };
    let manifest = manifest.ok_or(Failure::SetupHerdrManifestMissing)?;
    let flag = if enabled { "--enabled" } else { "--disabled" };
    herdr_action(action("link").arg(manifest).arg(flag)).await?;
    Ok(if enabled {
        Outcome::Ready
    } else {
        Outcome::Disabled
    })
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

async fn herdr_action(process: &mut tokio::process::Command) -> Result<(), Failure> {
    let output = process
        .output()
        .await
        .map_err(|_| Failure::SetupHerdrFailed)?;
    output
        .status
        .success()
        .then_some(())
        .ok_or(Failure::SetupHerdrFailed)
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
