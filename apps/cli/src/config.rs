//! Explain the settings available to the local CLI invocation.

use std::{
    env,
    ffi::OsString,
    fs,
    io::{self, Write},
    path::Path,
};

use azami_config::{
    ConfigError, ConfigExplanation, ConfigFile, CredentialScope, CredentialStore, CredentialTarget,
    Environment, Execution, ExplainedSetting, ExplainedSource, Invocation, PublicValue,
    ResolveInputs, SYSTEM_CONFIG_PATH, SourceKind, SystemConfig, UserConfig,
    apply_saved_worker_origin, diagnostic_path, load_repository_config, load_system_config,
    load_user_config, resolve, worker_origin_path,
};
use azami_i18n::{
    ConfiguredLanguage, LanguageSource, ResolvedLanguage, resolve_native_language_with_source,
};
use clap::Subcommand;

use crate::{Failure, SuccessReport, write_json};

#[derive(Subcommand)]
pub enum ConfigCommand {
    /// Show effective public settings and their sources.
    Show,
}

#[derive(Subcommand)]
pub enum PluginCommand {
    /// Enable or repair the named integration.
    Install { id: String },
    /// Remove the named integration's managed registration.
    Uninstall { id: String },
}

/// Shared configuration files used by CLI processes.
pub struct LocalConfig {
    system: Option<ConfigFile<SystemConfig>>,
    user: Option<ConfigFile<UserConfig>>,
}

impl LocalConfig {
    /// Load the shared system and user configuration in their standard locations.
    pub fn load(xdg: Option<&Path>, home: Option<&Path>) -> Result<Self, ConfigError> {
        Ok(Self {
            system: load_system_config(Path::new(SYSTEM_CONFIG_PATH))?,
            user: load_user_config(xdg, home)?,
        })
    }

    /// Combine standard system settings with an independently opened user configuration.
    pub fn with_user_config(user: Option<ConfigFile<UserConfig>>) -> Result<Self, ConfigError> {
        Ok(Self {
            system: load_system_config(Path::new(SYSTEM_CONFIG_PATH))?,
            user,
        })
    }

    /// Get the Worker setting explicitly saved for this plugin.
    pub fn worker_adapter(&self, id: &str) -> Option<&azami_config::WorkerAdapterConfig> {
        self.user
            .as_ref()?
            .settings
            .plugins
            .get(id)?
            .worker
            .as_ref()
    }

    /// Supply the local settings to the shared configuration resolver.
    pub fn inputs(&self) -> ResolveInputs<'_> {
        ResolveInputs {
            system: self.system.as_ref(),
            execution: Execution::Local(self.user.as_ref()),
            ..ResolveInputs::default()
        }
    }
}

/// Resolve the Team's communication language, falling back to the display language.
pub fn formation_communication_tag(directory: Option<&Path>, display: crate::Language) -> String {
    let resolved = || {
        let current = env::current_dir();
        let directory = directory.map_or_else(|| current.as_deref().map_err(invalid_config), Ok)?;
        let xdg = env::var_os("XDG_CONFIG_HOME");
        let home = env::home_dir();
        let local = LocalConfig::load(xdg.as_deref().map(Path::new), home.as_deref())
            .map_err(invalid_config)?;
        let repository = repository_root(directory)?
            .map(load_repository_config)
            .transpose()
            .map_err(invalid_config)?
            .flatten();
        let environment = Environment::capture(|key| env::var_os(key));
        let values = resolve(
            ResolveInputs {
                repository: repository.as_ref(),
                ..local.inputs()
            },
            &environment,
            &Invocation::default(),
        )
        .map_err(invalid_config)?;
        Ok::<_, Failure>(values.workflow.communication.map(|tag| tag.value))
    };
    resolved()
        .ok()
        .flatten()
        .filter(|tag| azami_formation::valid_communication_tag(tag))
        .unwrap_or_else(|| display.tag().into())
}

/// Resolve public settings before writing any part of the explanation.
pub fn explain_config(
    json: bool,
    language_option: Option<OsString>,
    codex_socket: Option<&Path>,
    mut output: impl Write,
) -> Result<(), Failure> {
    with_public_config(language_option, |mut explanation, server| {
        let mut add = |key: String, status: &'static str, path: Option<std::path::PathBuf>| {
            explanation.settings.insert(
                key.into(),
                ExplainedSetting {
                    value: PublicValue::Text(status.into()),
                    source: ExplainedSource {
                        kind: if path.is_some() {
                            SourceKind::File
                        } else {
                            SourceKind::Default
                        },
                        identifier: None,
                        path: path.map(|path| {
                            diagnostic_path(&path).to_string_lossy().into_owned().into()
                        }),
                        layer: Some("user"),
                    },
                },
            );
        };
        for agent in crate::HookAgent::ALL {
            let (status, path) = hook_status(agent, codex_socket);
            add(
                format!("hooks.{}.user_settings", agent.name()),
                status,
                path,
            );
        }
        use crate::hook_settings::antigravity;
        if let Some(path) = antigravity::settings_path() {
            for (key, status, from_file) in antigravity::setting_status(&path) {
                add(key.into(), status, from_file.then(|| path.clone()));
            }
        }
        if let Some(server) = server {
            let target =
                CredentialTarget::new(server, CredentialScope::Worker).map_err(invalid_config)?;
            explanation.credential_source = CredentialStore::from_environment()
                .resolve(&target)
                .map_err(invalid_config)?
                .map(|credential| credential.source);
        }
        if json {
            write_json(
                output,
                &SuccessReport {
                    result: explanation,
                },
            )
            .map_err(Failure::OutputFailed)
        } else {
            let rendered = render(&explanation)
                .map_err(io::Error::from)
                .map_err(Failure::OutputFailed)?;
            writeln!(output, "{rendered}").map_err(Failure::OutputFailed)
        }
    })
}

/// Read the same public setting sources used by `config show`.
pub fn with_public_config<T>(
    language_option: Option<OsString>,
    read: impl FnOnce(ConfigExplanation<'_>, Option<&str>) -> Result<T, Failure>,
) -> Result<T, Failure> {
    let directory = env::current_dir().map_err(|error| Failure::InvalidConfiguration {
        diagnostic: format!("Cannot locate the working directory ({}).", error.kind()),
    })?;
    let xdg = env::var_os("XDG_CONFIG_HOME");
    let home = env::home_dir();
    let local = LocalConfig::load(xdg.as_deref().map(Path::new), home.as_deref())
        .map_err(invalid_config)?;
    let repository = repository_root(&directory)?
        .map(load_repository_config)
        .transpose()
        .map_err(invalid_config)?
        .flatten();
    let inputs = ResolveInputs {
        repository: repository.as_ref(),
        ..local.inputs()
    };
    let environment = Environment::capture(|key| env::var_os(key));
    let invocation = Invocation {
        lang: language_option
            .map(OsString::into_string)
            .transpose()
            .map_err(|_| invalid_config("--lang: The setting must be valid Unicode."))?,
        ..Invocation::default()
    };
    let mut settings = resolve(inputs, &environment, &invocation).map_err(invalid_config)?;
    let origin = worker_origin_path(xdg.as_deref().map(Path::new), home.as_deref());
    apply_saved_worker_origin(&mut settings, origin.as_deref()).map_err(invalid_config)?;
    let preference = settings
        .lang
        .as_ref()
        .map_or(ConfiguredLanguage::Unset, |lang| {
            ConfiguredLanguage::Value(&lang.value)
        });
    let language = resolve_native_language_with_source(None, None, preference);
    let mut explanation = settings.explain();
    explain_language(&mut explanation, language);
    read(
        explanation,
        settings
            .server_url
            .as_ref()
            .map(|origin| origin.value.as_str()),
    )
}

/// Inspect the managed Hook without editing the agent's settings.
pub fn agent_hook_status(
    agent: crate::skills::Agent,
    codex_socket: Option<&Path>,
) -> (&'static str, Option<std::path::PathBuf>) {
    let agent = match agent {
        crate::skills::Agent::Claude => crate::HookAgent::Claude,
        crate::skills::Agent::Codex => crate::HookAgent::Codex,
    };
    hook_status(agent, codex_socket)
}

fn hook_status(
    agent: crate::HookAgent,
    codex_socket: Option<&Path>,
) -> (&'static str, Option<std::path::PathBuf>) {
    use crate::hook_settings::{provider_hook_status, provider_path};
    let path = provider_path(agent);
    let status = path.as_deref().map_or("unavailable", |path| {
        provider_hook_status(agent, path, codex_socket)
    });
    (status, path)
}

fn explain_language(explanation: &mut ConfigExplanation<'_>, language: ResolvedLanguage) {
    let value = PublicValue::Text(language.language.tag().into());
    let identifier = match language.source {
        LanguageSource::Explicit => {
            if let Some(setting) = explanation.settings.get_mut("lang") {
                setting.value = value;
            }
            return;
        }
        LanguageSource::OsLocale => "os_locale",
        LanguageSource::EnglishFallback => "english_fallback",
    };
    explanation.settings.insert(
        "lang".into(),
        ExplainedSetting {
            value,
            source: ExplainedSource {
                kind: SourceKind::Default,
                identifier: Some(identifier.into()),
                path: None,
                layer: None,
            },
        },
    );
}

fn invalid_config(error: impl std::fmt::Display) -> Failure {
    Failure::InvalidConfiguration {
        diagnostic: error.to_string(),
    }
}

fn repository_root(directory: &Path) -> Result<Option<&Path>, Failure> {
    for ancestor in directory.ancestors() {
        let marker = ancestor.join(".git");
        match fs::metadata(&marker) {
            // Working trees use a directory or a gitfile pointing to the Git directory.
            Ok(metadata) if metadata.is_dir() || metadata.is_file() => return Ok(Some(ancestor)),
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(Failure::InvalidConfiguration {
                    diagnostic: format!(
                        "Cannot inspect {} ({}).",
                        diagnostic_path(&marker).display(),
                        error.kind()
                    ),
                });
            }
        }
    }
    Ok(None)
}

fn render(explanation: &ConfigExplanation<'_>) -> serde_json::Result<String> {
    let mut lines = Vec::with_capacity(1 + explanation.settings.len() + explanation.locks.len());
    lines.push("Effective public settings".to_owned());
    for (key, setting) in &explanation.settings {
        let value = serde_json::to_string(&setting.value)?;
        let source = display_source(&setting.source)?;
        lines.push(format!("{} = {value} ({source})", key.escape_debug()));
    }
    for lock in &explanation.locks {
        let source = display_source(&lock.source)?;
        lines.push(format!(
            "Declared lock for {} ({source})",
            lock.key.escape_debug()
        ));
    }
    if let Some(source) = explanation.credential_source {
        lines.push(format!("Credential source ({})", source.as_str()));
    }
    Ok(lines.join("\n"))
}

fn display_source(source: &ExplainedSource<'_>) -> serde_json::Result<String> {
    let mut description = source.kind.as_str().to_owned();
    if let Some(path) = &source.path {
        description.push(' ');
        description.push_str(&serde_json::to_string(path)?);
    }
    if let Some(identifier) = &source.identifier {
        description.push(' ');
        description.extend(identifier.escape_debug());
    }
    Ok(description)
}
