//! Composition of the executable's optional host adapter.

#[cfg(any(target_os = "macos", target_os = "linux", all(test, windows)))]
pub(super) const CODEX_SHELL_ENVIRONMENT: [&str; 2] = ["HERDR_PANE_ID", "XDG_RUNTIME_DIR"];

pub(super) const TERMINAL_OBSERVATION_DIAGNOSTIC: &str = "azami_plugin_herdr::observation";

#[cfg(all(
    any(feature = "bundled-herdr", test),
    any(target_os = "linux", target_os = "macos")
))]
mod picker_entry;

#[cfg(all(
    feature = "bundled-herdr",
    any(target_os = "linux", target_os = "macos")
))]
mod seating;

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(super) fn approved_terminal<'a>(
    local: &'a azami_cli::LocalConfig,
    home: Option<&std::path::Path>,
    config: Option<&std::path::Path>,
) -> Result<Option<&'a azami_config::WorkerAdapterConfig>, azami_cli::ServiceFailure> {
    let Some(adapter) = super::worker_service_adapter() else {
        return Ok(None);
    };
    let approval = local
        .worker_adapter(adapter.id())
        .filter(|registration| registration.enabled);
    match approval {
        Some(_) => adapter
            .registered(home, config)
            .map(|registered| approval.filter(|_| registered))
            .map_err(|_| azami_cli::ServiceFailure::AdapterRegistrationUnverified),
        None => Ok(None),
    }
}

#[cfg(all(
    feature = "bundled-herdr",
    any(target_os = "linux", target_os = "macos")
))]
pub(super) const ADAPTER_CLAUDE_BINDING: azami_worker::claude::ConversationBinding =
    azami_worker::claude::ConversationBinding {
        encode: azami_plugin_herdr::claude_binding,
        decode: azami_plugin_herdr::parse_claude_binding,
    };

/// Return the native conversation ID of a Codex seat, or any other binding unchanged.
#[cfg(all(
    feature = "bundled-herdr",
    any(target_os = "linux", target_os = "macos")
))]
pub(super) fn native_codex_session(binding: String) -> String {
    azami_plugin_herdr::parse_codex_binding(&azami_plugin::SessionId(binding.clone()))
        .unwrap_or(binding)
}

#[cfg(all(windows, feature = "bundled-herdr"))]
pub(super) fn registered_terminal()
-> Result<Option<azami_config::WorkerAdapterConfig>, azami_config::ConfigError> {
    let id = azami_plugin::Plugin::name(&azami_plugin_herdr::HerdrPlugin);
    Ok(
        azami_config::load_user_config(None, std::env::home_dir().as_deref())?
            .and_then(|mut user| user.settings.plugins.remove(id))
            .and_then(|plugin| plugin.worker)
            .filter(|registration| registration.enabled),
    )
}

#[cfg(windows)]
pub(super) fn windows_worker_host(
    override_path: Option<&std::path::Path>,
    configured_path: Option<&std::path::Path>,
) -> Result<
    (
        Option<std::sync::Arc<super::owned_worker::windows::WindowsOwnedHost>>,
        Option<std::path::PathBuf>,
    ),
    azami_cli::Failure,
> {
    #[cfg(feature = "bundled-herdr")]
    {
        use super::owned_worker::windows::{WindowsOwnedHost, WindowsTerminal};
        use azami_plugin_herdr::windows_foreground::{
            FOREGROUND_CACHE_INTERVAL, WindowsTerminalHost,
        };
        use std::sync::Arc;

        let Some(registration) = registered_terminal().map_err(super::worker_config_failure)?
        else {
            return Ok((None, None));
        };
        let Some((endpoint, terminal)) = WindowsTerminalHost::from_registration(
            override_path,
            registration.socket.as_deref(),
            configured_path,
        )
        .map_err(super::worker_config_failure)?
        else {
            return Ok((None, None));
        };
        let terminal = Arc::new(terminal);
        let labels = Arc::clone(&terminal);
        let host = WindowsOwnedHost::new(
            move |pane| {
                let terminal = terminal.open()?;
                let instance = terminal.instance();
                let (foreground, running) = terminal.observe(pane);
                Ok(WindowsTerminal {
                    instance,
                    foreground: Box::pin(foreground),
                    running: Box::new(running),
                })
            },
            Box::new(move |pane, instance| {
                let terminal = Arc::clone(&labels);
                Box::pin(async move { terminal.pane_label(pane, instance).await })
            }),
            FOREGROUND_CACHE_INTERVAL,
        )
        .map_err(super::worker_config_failure)?;
        Ok((Some(Arc::new(host)), Some(endpoint)))
    }
    #[cfg(not(feature = "bundled-herdr"))]
    {
        let _ = (override_path, configured_path);
        Ok((None, None))
    }
}

#[cfg(unix)]
pub(super) fn hook_target() -> Option<String> {
    #[cfg(all(
        feature = "bundled-herdr",
        any(target_os = "linux", target_os = "macos")
    ))]
    {
        let target = azami_plugin_herdr::hook_target()?;
        active_terminal_endpoint()?;
        Some(target)
    }
    #[cfg(not(all(
        feature = "bundled-herdr",
        any(target_os = "linux", target_os = "macos")
    )))]
    {
        None
    }
}

#[cfg(all(
    feature = "bundled-herdr",
    any(target_os = "linux", target_os = "macos")
))]
pub(super) fn active_terminal_endpoint() -> Option<std::path::PathBuf> {
    use azami_worker::hook_receipts::{active_provider_socket, socket_path};

    super::capture_config_environment(|config, home| {
        let local = azami_cli::LocalConfig::load(config.as_deref(), home.as_deref())
            .map_err(super::worker_config_failure)?;
        approved_terminal(&local, home.as_deref(), config.as_deref())
            .map(|approval| approval.is_some())
            .map_err(azami_cli::Failure::Service)
    })
    .ok()
    .filter(|(approved, _)| *approved)?;

    active_provider_socket(&socket_path().ok()?).ok().flatten()
}

#[cfg(windows)]
pub(super) fn windows_codex_launch_target()
-> Result<Option<azami_plugin::TargetId>, azami_cli::Failure> {
    #[cfg(feature = "bundled-herdr")]
    {
        Ok(registered_terminal()
            .map_err(super::worker_config_failure)?
            .and_then(|_| std::env::var("HERDR_PANE_ID").ok())
            .filter(|id| !id.is_empty())
            .map(azami_plugin::TargetId))
    }
    #[cfg(not(feature = "bundled-herdr"))]
    Ok(None)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(super) async fn managed_codex_directory()
-> Result<Option<std::path::PathBuf>, super::managed_claude::LaunchError> {
    #[cfg(feature = "bundled-herdr")]
    if let Some((socket, pane)) = codex_launch_pane().await {
        return Ok(Some(
            tokio::time::timeout(
                std::time::Duration::from_secs(1),
                azami_plugin_herdr::codex_launch_directory_at(&socket, &pane.0),
            )
            .await
            .map_err(std::io::Error::other)?
            .map_err(std::io::Error::other)?,
        ));
    }
    Ok(None)
}

pub(super) fn is_host_environment_variable(uppercase: &str) -> bool {
    // A standalone child must not publish itself through inherited provider hooks.
    uppercase.starts_with("HERDR_")
}

#[cfg(all(
    feature = "bundled-herdr",
    any(target_os = "linux", target_os = "macos")
))]
async fn codex_launch_pane() -> Option<(std::path::PathBuf, azami_plugin::TargetId)> {
    use std::{env, path::Path};

    let adapter = super::worker_service_adapter()?;
    adapter
        .invoking_target()
        .filter(|target| !target.is_empty())?;
    let config = env::var_os("XDG_CONFIG_HOME");
    let home = env::home_dir();
    let config = config.as_deref().map(Path::new);
    let local = azami_cli::LocalConfig::load(config, home.as_deref()).ok()?;
    let endpoint = env::var_os(azami_config::WORKER_PROVIDER_SOCKET_ENV);
    let explicit = endpoint.as_deref().filter(|value| !value.is_empty());
    let endpoint = super::worker_service::resolve_adapter(
        &local,
        explicit.map(Path::new),
        explicit.is_some(),
        home.as_deref(),
        config,
        false,
    )
    .ok()??;
    azami_plugin_herdr::current_unix_pane(endpoint.path).await
}

#[cfg(all(
    feature = "bundled-herdr",
    any(target_os = "linux", target_os = "macos")
))]
pub(super) fn run_terminal_popup() -> Option<std::process::ExitCode> {
    let name = std::ffi::OsStr::new(azami_plugin_herdr::picker::POPUP_ENTRY);
    let (language, json, options) = azami_cli::private_invocation(name)?;
    let result = options.and_then(|()| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .map_err(azami_cli::Failure::OutputFailed)?
            .block_on(seating::run(language, json))
    });
    Some(
        result
            .map_or_else(|error| super::report_failure(error, json, language), |()| 0)
            .into(),
    )
}

#[cfg(all(
    feature = "bundled-herdr",
    any(target_os = "linux", target_os = "macos")
))]
pub(super) fn missing_target() -> azami_cli::Failure {
    azami_cli::Failure::MemberConnection(azami_client::ClientError::MemberBinding(
        azami_client::MemberBindingFailure::ObservationMissing,
    ))
}

#[cfg(all(
    feature = "bundled-herdr",
    any(target_os = "linux", target_os = "macos")
))]
pub(super) async fn adapter_targets(
    sources: Vec<String>,
) -> Result<Vec<azami_worker::target_resolution::Target>, azami_cli::Failure> {
    use azami_cli::Failure;
    use azami_client::{ClientError, MemberBindingFailure, MemberObservationStage};
    use azami_worker::target_resolution::{self, Request};

    let socket = super::validated_receipt_socket_path(missing_target())?;
    let deadline = std::time::Instant::now() + target_resolution::BUDGET;
    target_resolution::call(&socket, &Request { sources })
        .await
        .map_err(|error| match error.kind() {
            std::io::ErrorKind::TimedOut => Failure::MemberPreparationTimedOut { deadline },
            std::io::ErrorKind::PermissionDenied => {
                Failure::MemberConnection(ClientError::MemberCredentialRejected)
            }
            _ => Failure::MemberConnection(ClientError::MemberBinding(
                MemberBindingFailure::ObservationUnavailable(Some(
                    MemberObservationStage::LocalObservation,
                )),
            )),
        })
}

#[cfg(all(
    feature = "bundled-herdr",
    any(target_os = "linux", target_os = "macos")
))]
pub(super) struct ResolvedAdapterMember {
    resolution: azami_worker::target_resolution::Target,
}

#[cfg(all(
    feature = "bundled-herdr",
    any(target_os = "linux", target_os = "macos")
))]
impl ResolvedAdapterMember {
    pub(super) fn new(resolution: azami_worker::target_resolution::Target) -> Self {
        Self { resolution }
    }
}

#[cfg(all(
    feature = "bundled-herdr",
    any(target_os = "linux", target_os = "macos")
))]
impl azami_plugin::WorkerHost for ResolvedAdapterMember {
    fn submit<'a>(
        &'a self,
        _: azami_plugin::Submission<'a>,
    ) -> azami_plugin::HostFuture<'a, azami_plugin::SubmissionOutcome> {
        Box::pin(std::future::ready(
            azami_plugin::SubmissionOutcome::Unavailable,
        ))
    }

    fn observe(
        &self,
    ) -> azami_plugin::HostFuture<
        '_,
        Result<azami_plugin::ObservationSubscription, azami_plugin::HostUnavailable>,
    > {
        Box::pin(std::future::ready(Err(azami_plugin::HostUnavailable)))
    }

    fn member_binding_at<'a>(
        &'a self,
        target: &'a azami_plugin::TargetId,
        expected: Option<&'a azami_plugin::SessionId>,
    ) -> azami_plugin::HostFuture<
        'a,
        Result<Option<azami_plugin::SessionId>, azami_plugin::HostUnavailable>,
    > {
        Box::pin(async move {
            let Some(session) = self.resolution.session.as_ref() else {
                return Ok(None);
            };
            if target.0 != self.resolution.target
                || expected.is_some_and(|expected| &expected.0 != session)
            {
                return Ok(None);
            }
            match verify_adapter_target(&self.resolution).await {
                Ok(_) => Ok(Some(azami_plugin::SessionId(session.clone()))),
                Err(azami_cli::Failure::MemberConnection(
                    azami_client::ClientError::MemberBinding(
                        azami_client::MemberBindingFailure::ObservationMissing,
                    ),
                )) => Ok(None),
                Err(_) => Err(azami_plugin::HostUnavailable),
            }
        })
    }
}

#[cfg(all(
    feature = "bundled-herdr",
    any(target_os = "linux", target_os = "macos")
))]
pub(super) async fn verify_adapter_target(
    target: &azami_worker::target_resolution::Target,
) -> Result<azami_worker::target_resolution::Target, azami_cli::Failure> {
    adapter_targets(vec![target.source.clone()])
        .await?
        .into_iter()
        .find(|observed| observed == target)
        .ok_or_else(missing_target)
}
