//! Read settings through the same sources as the standalone CLI.

use azami_cli::{Failure, skills::Agent};
use azami_config::{Environment, Invocation, PublicValue, ResolveInputs, resolve};
use azami_plugin_herdr::picker::bundled::{
    AgentSettings, IntegrationState, NodeName, Settings, SettingsDetails, WorkerSettings,
    WorkerState,
};

pub(super) fn public_settings() -> Result<Settings, Failure> {
    azami_cli::with_public_config(None, |public, _| {
        let source = |key| {
            public.settings.get(key).map(|setting| {
                setting
                    .source
                    .identifier
                    .as_deref()
                    .unwrap_or(setting.source.kind.as_str())
                    .to_owned()
            })
        };
        let endpoint = public
            .settings
            .get("server_url")
            .and_then(|setting| match &setting.value {
                PublicValue::Text(value) => Some(value.to_string()),
                _ => None,
            });
        let defaults = resolve(
            ResolveInputs::default(),
            &Environment::capture(|_| None),
            &Invocation::default(),
        )
        .map_err(|error| Failure::InvalidConfiguration {
            diagnostic: error.to_string(),
        })?;
        let defaults = defaults.explain();
        let delivery_overrides = [
            "client.unary_deadline_ms",
            "delivery.deadline_ms",
            "shipping.automatic",
        ]
        .into_iter()
        .any(|key| {
            let value = |settings: &azami_config::ConfigExplanation<'_>| {
                settings
                    .settings
                    .get(key)
                    .and_then(|entry| match entry.value {
                        PublicValue::Integer(value) => Some(value),
                        PublicValue::Boolean(value) => Some(u64::from(value)),
                        _ => None,
                    })
            };
            value(&public) != value(&defaults)
        });
        Ok(Settings {
            endpoint,
            endpoint_source: source("server_url"),
            language_source: source("lang"),
            delivery_overrides,
        })
    })
}

pub(super) async fn details(registration: Result<(), &'static str>) -> SettingsDetails {
    let runtime = tokio::runtime::Handle::current();
    let settings = tokio::task::spawn_blocking(|| (public_settings().ok(), agent_settings()));
    let status = tokio::task::spawn_blocking(move || {
        runtime.block_on(crate::worker_service::inspect()).ok()
    })
    .await
    .ok()
    .flatten();
    let node = match status
        .as_ref()
        .map(|status| status.configured_display_name())
    {
        Some(Ok(Some(name))) => NodeName::Named(name),
        Some(Ok(None)) => NodeName::Unset,
        Some(Err(_)) | None => NodeName::Unavailable,
    };
    let worker = status.map(|status| {
        let running = status.running_version();
        let selected = status.selected_version();
        let selected_upgrade = running.as_ref().and_then(|running| {
            selected
                .as_ref()
                .filter(|selected| *selected != running)
                .cloned()
        });
        WorkerSettings {
            state: match (
                status.installed(),
                status.running(),
                status.delivery_ready(),
            ) {
                (false, _, _) => WorkerState::Unconfigured,
                (_, false, _) => WorkerState::Stopped,
                (_, _, Some(true)) => WorkerState::Ready,
                (_, _, Some(false)) => WorkerState::Preparing,
                (_, _, None) => WorkerState::Unavailable,
            },
            login_start: status.login_start(),
            restart_after_failure: status.restart_after_failure(),
            version: running.or(selected),
            selected_upgrade,
        }
    });
    let (config, agents) = settings.await.unwrap_or_default();
    SettingsDetails {
        config,
        registration: Some(registration),
        node,
        worker,
        agents,
    }
}

fn agent_settings() -> Vec<AgentSettings> {
    let Ok(definitions) = azami_agent_runtime::bundled_definitions() else {
        return Vec::new();
    };
    let skills = azami_cli::skills::installed_skills().ok();
    let socket = azami_worker::hook_receipts::socket_path().ok();
    definitions
        .into_iter()
        .filter_map(|definition| {
            let agent = Agent::for_runtime(definition.id.as_str())?;
            let hooks = match azami_cli::agent_hook_status(agent, socket.as_deref()).0 {
                "configured" => IntegrationState::Current,
                "not_configured" => IntegrationState::Missing,
                "needs_update" => IntegrationState::NeedsUpdate,
                _ => IntegrationState::Unavailable,
            };
            let skills = match &skills {
                Some(entries) => skill_state(
                    entries
                        .iter()
                        .filter(|entry| entry.agent == agent)
                        .map(|entry| (entry.state.as_str(), entry.disabled_by_codex)),
                ),
                None => IntegrationState::Unavailable,
            };
            let repair = |state| {
                matches!(
                    state,
                    IntegrationState::NeedsUpdate | IntegrationState::Missing
                )
            };
            Some(AgentSettings {
                name: definition.display_name,
                hooks,
                skills,
                repair_hooks: repair(hooks)
                    .then(|| format!("azami hooks install --agent {}", agent.name())),
                repair_skills: repair(skills)
                    .then(|| format!("azami skills install --agent {}", agent.name())),
            })
        })
        .collect()
}

fn skill_state<'a>(mut entries: impl Iterator<Item = (&'a str, bool)> + Clone) -> IntegrationState {
    if entries.clone().any(|(_, disabled)| disabled) {
        IntegrationState::Disabled
    } else if entries.clone().all(|(state, _)| state == "absent") {
        IntegrationState::Missing
    } else if entries
        .clone()
        .all(|(state, disabled)| state == "current" && !disabled)
    {
        IntegrationState::Current
    } else {
        IntegrationState::NeedsUpdate
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_disabled_skill_does_not_offer_install() {
        assert!(matches!(
            skill_state([("current", true)].into_iter()),
            IntegrationState::Disabled
        ));
    }
}
