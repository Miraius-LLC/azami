//! Offline bundled role guidance and conservative personal skill installation.
mod storage;
#[cfg(test)]
mod tests;

use crate::{Failure, Language, SuccessReport, write_json};
use clap::{Subcommand, ValueEnum};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    env,
    io::{self, Write},
    path::{Path, PathBuf},
};
pub use storage::{Entry, Notice};
use thiserror::Error;

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum, Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Agent {
    Codex,
    Claude,
}
impl Agent {
    fn root(self) -> &'static str {
        match self {
            Self::Codex => ".agents",
            Self::Claude => ".claude",
        }
    }
    /// Match a bundled runtime definition to its existing integration.
    pub fn for_runtime(id: &str) -> Option<Self> {
        match id {
            "codex" => Some(Self::Codex),
            "claude-code" => Some(Self::Claude),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Claude => "claude",
        }
    }
}
#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum Role {
    Coordinator,
    Member,
}
#[derive(Subcommand)]
pub enum SkillsCommand {
    /// Install or update both role skills in standard personal folders.
    Install {
        #[arg(long, value_enum)]
        agent: Option<Agent>,
    },
    /// Inspect bundled and installed skill revisions without changes.
    Show,
    /// Remove unchanged owned skills, preserving local edits.
    Uninstall {
        #[arg(long, value_enum)]
        agent: Option<Agent>,
    },
    /// Read the bundled English role guidance offline.
    Read {
        #[arg(value_enum)]
        role: Option<Role>,
    },
}

/// The removal outcome for one agent's recorded skill installation.
pub type SkillRemoval = (Agent, Result<(), SkillsError>);

/// An installable skill. Plugin contributions carry a separate owner.
pub struct Bundle {
    plugin: Option<&'static str>,
    name: &'static str,
    markdown: &'static str,
    policy: &'static str,
}
const BUNDLES: [Bundle; 2] = [
    Bundle {
        plugin: None,
        name: "azami-coordinator",
        markdown: include_str!("../assets/skills/azami-coordinator/ENTRY.md"),
        policy: include_str!("../assets/skills/azami-coordinator/agents/openai.yaml"),
    },
    Bundle {
        plugin: None,
        name: "azami-member",
        markdown: include_str!("../assets/skills/azami-member/ENTRY.md"),
        policy: include_str!("../assets/skills/azami-member/agents/openai.yaml"),
    },
];
const ROLE_GUIDES: [&str; 2] = [
    include_str!("../assets/skills/azami-coordinator/SKILL.md"),
    include_str!("../assets/skills/azami-member/SKILL.md"),
];

fn hash(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}
impl Bundle {
    /// Prepare a contribution using the registered plugin identifier as its owner.
    ///
    /// # Errors
    /// Returns an error for invalid identifiers or a bundled role skill name.
    pub fn declared(
        plugin: &'static str,
        name: &'static str,
        markdown: &'static str,
        policy: &'static str,
    ) -> Result<Self, SkillsError> {
        for identifier in [plugin, name] {
            if identifier.is_empty()
                || !identifier
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
            {
                return Err(SkillsError::Layout(identifier.into()));
            }
        }
        if BUNDLES.iter().any(|bundle| bundle.name == name) {
            return Err(SkillsError::Duplicate(name.into()));
        }
        Ok(Self {
            plugin: Some(plugin),
            name,
            markdown,
            policy,
        })
    }

    /// Check the selected skill destinations without creating files or locks.
    pub fn preflight_install(&self) -> Result<(), SkillsError> {
        storage::Context::environment(None)?.inspect_contribution(self)
    }

    /// Install this contribution for a selected agent or detected agents.
    ///
    /// Returns the resulting entries and reports destinations skipped by
    /// agent preferences through `notice`. All destinations may be skipped.
    ///
    /// # Errors
    /// Returns the existing installer error if the contribution cannot be installed.
    pub fn install(
        &self,
        agent: Option<Agent>,
        notice: impl FnMut(Agent, &Path, Notice),
    ) -> Result<Vec<Entry>, SkillsError> {
        storage::Context::environment(agent)?.run_bundles(
            SkillsCommand::Install { agent },
            std::slice::from_ref(self),
            notice,
        )
    }

    /// Remove unchanged installations of this contribution and report retained paths.
    ///
    /// # Errors
    /// Returns the existing installer error if an owned destination cannot be removed.
    pub fn uninstall(
        &self,
        notice: impl FnMut(Agent, &Path, Notice),
    ) -> Result<Vec<Entry>, SkillsError> {
        storage::Context::environment(None)?.run_bundles(
            SkillsCommand::Uninstall { agent: None },
            std::slice::from_ref(self),
            notice,
        )
    }

    /// Remove each recorded installation independently. A changed copy
    /// stays in place without blocking cleanup of other agent copies.
    pub fn uninstall_per_agent(
        &self,
        notice: impl FnMut(Agent, &Path, Notice),
    ) -> Result<Vec<SkillRemoval>, SkillsError> {
        Ok(storage::Context::environment(None)?.uninstall_contribution(self, notice))
    }

    fn backup_prefix(&self, agent: Agent) -> String {
        match self.plugin {
            Some(plugin) => format!("{}.{}.{}.", agent.name(), plugin, self.name),
            None => format!("{}-{}-", agent.name(), self.name),
        }
    }

    fn files(&self) -> [(&'static str, &'static str); 2] {
        [
            ("SKILL.md", self.markdown),
            ("agents/openai.yaml", self.policy),
        ]
    }
    fn revision(&self) -> String {
        hash(format!("{}\n{}", self.markdown, self.policy).as_bytes())
    }
}

#[derive(Debug, Error)]
pub enum SkillsError {
    #[error("No supported agent detected; select --agent codex or --agent claude.")]
    NoAgent,
    #[error("Set HOME to an existing absolute directory and rerun the command.")]
    Home,
    #[error("CODEX_HOME must resolve to an existing directory.")]
    CodexHome,
    #[error("Unsupported skill discovery layout at {0:?}.")]
    Layout(PathBuf),
    #[error("Codex configuration disables {skill}. Review {config:?} before installing.")]
    DisabledByCodex {
        skill: &'static str,
        config: PathBuf,
    },
    #[error(
        "Linked skill parent at {0:?}; the link target was not changed. Read azami skills read instead."
    )]
    Linked(PathBuf),
    #[error(
        "Preserved interrupted or changed files at {0:?}. Retry azami skills install; if still refused, save and move the indicated files aside before retrying."
    )]
    Recovery(PathBuf),
    #[error(
        "Duplicate skill discovery at {0:?}; nothing was changed. Use separate standard folders or skills read."
    )]
    Duplicate(PathBuf),
    #[error("Preserved foreign, edited, linked, or incomplete skill files at {0:?}.")]
    Conflict(PathBuf),
    #[error("Another skill operation owns the lock at {0:?}.")]
    Busy(PathBuf),
    #[error(
        "Skills at {0:?} are on a different filesystem from HOME backups. Cross-filesystem installation is unsupported; files were preserved. Use azami skills read."
    )]
    CrossDevice(PathBuf),
    #[error(
        "Could not complete the operation at {path:?}; earlier destinations may have completed. Inspect skills show."
    )]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}
impl SkillsError {
    /// The file or directory involved in this skill operation, when known.
    pub fn path(&self) -> Option<&std::path::Path> {
        match self {
            Self::Layout(path)
            | Self::Linked(path)
            | Self::Recovery(path)
            | Self::Duplicate(path)
            | Self::Conflict(path)
            | Self::Busy(path)
            | Self::CrossDevice(path)
            | Self::Io { path, .. }
            | Self::DisabledByCodex { config: path, .. } => Some(path),
            Self::CodexHome => Some(std::path::Path::new("CODEX_HOME")),
            Self::NoAgent | Self::Home => None,
        }
    }

    pub(crate) fn classification(&self) -> (&'static str, bool, &'static str, u8) {
        match self {
            Self::NoAgent => (
                "skills_agent_required",
                false,
                "azami skills install --help",
                2,
            ),
            Self::Home => ("skills_layout_unsupported", false, "", 2),
            Self::Layout(_) | Self::Linked(_) | Self::CrossDevice(_) => {
                ("skills_layout_unsupported", false, "azami skills read", 2)
            }
            Self::CodexHome => ("skills_layout_unsupported", false, "azami skills show", 2),
            Self::DisabledByCodex { .. } => {
                ("skills_codex_disabled", false, "azami skills read", 2)
            }
            Self::Duplicate(_) => ("skills_duplicate", false, "azami skills read", 2),
            Self::Recovery(_) => ("skills_recovery_required", false, "azami skills install", 1),
            Self::Conflict(_) => ("skills_conflict", false, "azami skills show", 1),
            Self::Busy(_) => ("skills_busy", true, "azami skills show", 1),
            Self::Io { .. } => ("skills_io_failed", false, "azami skills show", 1),
        }
    }
    pub(crate) fn message(&self, language: Language) -> String {
        let (key, path) = match self {
            Self::NoAgent => ("cli-skills-agent-required", None),
            Self::Home => ("cli-skills-home", None),
            Self::CodexHome => ("cli-skills-codex-home", None),
            Self::Layout(p) => ("cli-skills-layout", Some(p)),
            Self::DisabledByCodex { skill, config } => {
                let path = format!("{config:?}");
                return localized(
                    language,
                    "cli-skills-codex-disabled",
                    &[
                        ("skill", azami_i18n::MessageValue::Text(skill)),
                        ("path", azami_i18n::MessageValue::Text(&path)),
                    ],
                );
            }
            Self::Linked(p) => ("cli-skills-linked", Some(p)),
            Self::CrossDevice(p) => ("cli-skills-cross-device", Some(p)),
            Self::Recovery(p) => ("cli-skills-recovery", Some(p)),
            Self::Duplicate(p) => ("cli-skills-duplicate", Some(p)),
            Self::Conflict(p) => ("cli-skills-conflict", Some(p)),
            Self::Busy(p) => ("cli-skills-busy", Some(p)),
            Self::Io { path, .. } => ("cli-skills-io", Some(path)),
        };
        let path = path.map_or_default(|p| format!("{p:?}"));
        let message = localized(
            language,
            key,
            &[("path", azami_i18n::MessageValue::Text(&path))],
        );
        match self {
            Self::Io { source, .. } => format!("{message} {source}."),
            _ => message,
        }
    }
}
fn io_error(path: &std::path::Path, source: io::Error) -> SkillsError {
    if source.kind() == io::ErrorKind::CrossesDevices {
        return SkillsError::CrossDevice(path.into());
    }
    SkillsError::Io {
        path: path.into(),
        source,
    }
}

/// Find a local integration using the current PATH.
pub fn executable_on_path(name: &str) -> Option<PathBuf> {
    env::split_paths(&env::var_os("PATH")?)
        .map(|directory| directory.join(name))
        .find(|path| {
            std::fs::metadata(path).is_ok_and(|metadata| {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt as _;
                    metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
                }
                #[cfg(not(unix))]
                metadata.is_file()
            })
        })
}

/// Inspect the configured provider location without treating access errors as absence.
pub fn probe_agent(agent: Agent) -> Result<bool, SkillsError> {
    use azami_config::user_home_from;
    let (variable, directory) = match agent {
        Agent::Codex => ("CODEX_HOME", ".codex"),
        Agent::Claude => ("CLAUDE_CONFIG_DIR", ".claude"),
    };
    let config = env::var_os(variable)
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .or_else(|| user_home_from(|key| env::var_os(key)).map(|home| home.join(directory)));
    if let Some(path) = config {
        match std::fs::metadata(&path) {
            Ok(metadata) if metadata.is_dir() => return Ok(true),
            Ok(_) => return Err(SkillsError::Layout(path)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(io_error(&path, error)),
        }
    }
    Ok(executable_on_path(agent.name()).is_some())
}

/// Check the installed skill paths with the standalone status checks.
pub fn inspect_agent_skills(agent: Agent) -> Result<(), SkillsError> {
    storage::Context::environment(Some(agent))?.inspect(agent)
}

/// Read the bundled skill entries through the standalone show operation.
pub fn installed_skills() -> Result<Vec<Entry>, SkillsError> {
    storage::Context::environment(None)?.run(SkillsCommand::Show, |_, _, _| {})
}

/// Execute without server, Worker, or provider configuration mutation.
pub fn execute(command: SkillsCommand, json: bool, language: Language) -> Result<(), Failure> {
    execute_to(command, json, language, io::stdout().lock(), true)
}

/// Run the same installer with a caller-provided result stream.
pub fn execute_to(
    command: SkillsCommand,
    json: bool,
    language: Language,
    mut out: impl Write,
    show_notices: bool,
) -> Result<(), Failure> {
    if let SkillsCommand::Read { role } = command {
        let bodies = match role {
            Some(Role::Coordinator) => &ROLE_GUIDES[..1],
            Some(Role::Member) => &ROLE_GUIDES[1..],
            None => &ROLE_GUIDES,
        };
        if json {
            write_json(&mut out, &SuccessReport { result: bodies })
                .map_err(Failure::OutputFailed)?;
        } else {
            if role.is_none() {
                writeln!(
                    out,
                    "{}",
                    localized(language, "cli-skills-choose-role", &[])
                )
                .map_err(Failure::OutputFailed)?;
            }
            for body in bodies {
                write!(out, "{body}").map_err(Failure::OutputFailed)?;
            }
        }
        return Ok(());
    }
    let selected = match command {
        SkillsCommand::Install { agent } | SkillsCommand::Uninstall { agent } => agent,
        _ => None,
    };
    let context = storage::Context::environment(selected)?;
    let result = context.run(command, |agent, path, notice| {
        if !show_notices {
            return;
        }
        if let storage::Notice::SkippedCodexSkill { skill, line } = notice {
            let location = format!("{path:?}:{line}");
            eprintln!(
                "{}",
                localized(
                    language,
                    "cli-skills-codex-disabled-skipped",
                    &[
                        ("skill", azami_i18n::MessageValue::Text(skill)),
                        ("path", azami_i18n::MessageValue::Text(&location)),
                    ],
                )
            );
            return;
        }
        if notice == storage::Notice::IgnoredCodexConfig {
            let path = format!("{path:?}");
            eprintln!(
                "{}",
                localized(
                    language,
                    "cli-skills-codex-config-ignored",
                    &[("path", azami_i18n::MessageValue::Text(&path))],
                )
            );
            return;
        }
        eprintln!(
            "{}: {} {path:?}",
            localized(
                language,
                if notice == storage::Notice::Retained {
                    "cli-skills-retained"
                } else {
                    "cli-skills-target"
                },
                &[]
            ),
            agent.name()
        );
    })?;
    if json {
        write_json(&mut out, &SuccessReport { result }).map_err(Failure::OutputFailed)?;
    } else {
        writeln!(out, "{}", localized(language, "cli-skills-scope", &[]))
            .map_err(Failure::OutputFailed)?;
        for item in result {
            for path in &item.retained_paths {
                writeln!(
                    out,
                    "{}: {path:?}",
                    localized(language, "cli-skills-retained", &[])
                )
                .map_err(Failure::OutputFailed)?;
            }
            writeln!(
                out,
                "{} / {}: {} ({:?})\n  installed: {} / {}; bundled: {} / {}",
                item.agent.name(),
                item.skill,
                state_label(&item.state, language),
                item.path,
                item.installed_version.as_deref().unwrap_or("-"),
                item.installed_revision.as_deref().unwrap_or("-"),
                env!("CARGO_PKG_VERSION"),
                item.bundled_revision
            )
            .map_err(Failure::OutputFailed)?;
            if item.disabled_by_codex {
                let path = format!("{:?}", context.codex_home.join("config.toml"));
                writeln!(
                    out,
                    "  {}",
                    localized(
                        language,
                        "cli-skills-codex-disabled-status",
                        &[("path", azami_i18n::MessageValue::Text(&path))],
                    )
                )
                .map_err(Failure::OutputFailed)?;
            }
        }
        writeln!(out, "{}", localized(language, "cli-skills-next", &[]))
            .map_err(Failure::OutputFailed)?;
    }
    Ok(())
}

fn localized(
    language: Language,
    key: &str,
    values: &[(&str, azami_i18n::MessageValue<'_>)],
) -> String {
    let render = |language| {
        crate::catalog::cached_product_catalog(language)?
            .render(key, values)
            .ok()
    };
    render(language)
        .or_else(|| render(Language::English))
        .unwrap_or_else(|| key.into())
}
fn state_label(state: &str, language: Language) -> String {
    localized(language, &format!("cli-skills-state-{state}"), &[])
}
