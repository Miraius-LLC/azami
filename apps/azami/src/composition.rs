//! Composition of the executable's optional host adapter.

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(super) fn approved_terminal<'a>(
    local: &'a azami_cli::LocalConfig,
    home: Option<&std::path::Path>,
    config: Option<&std::path::Path>,
) -> Option<&'a azami_config::WorkerAdapterConfig> {
    let adapter = super::worker_service_adapter()?;
    local
        .worker_adapter(adapter.id())
        .filter(|registration| registration.enabled && adapter.registered(home, config))
}

#[cfg(windows)]
pub(super) fn plugin_home() -> Option<std::path::PathBuf> {
    std::env::var_os("USERPROFILE").map(std::path::PathBuf::from)
}

#[cfg(all(windows, feature = "bundled-herdr"))]
pub(super) fn registered_terminal()
-> Result<Option<azami_config::WorkerAdapterConfig>, azami_config::ConfigError> {
    let id = azami_plugin::Plugin::name(&azami_plugin_herdr::HerdrPlugin);
    Ok(
        azami_config::load_user_config(None, plugin_home().as_deref())?
            .and_then(|mut user| user.settings.plugins.remove(id))
            .and_then(|plugin| plugin.worker)
            .filter(|registration| registration.enabled),
    )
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
        Ok(approved_terminal(&local, home.as_deref(), config.as_deref()).is_some())
    })
    .ok()
    .filter(|(approved, _)| *approved)?;

    active_provider_socket(&socket_path().ok()?).ok().flatten()
}

#[cfg(all(
    feature = "bundled-herdr",
    any(target_os = "linux", target_os = "macos")
))]
pub(super) async fn terminal_pane() -> Option<(std::path::PathBuf, azami_plugin::TargetId)> {
    azami_plugin_herdr::current_unix_pane(active_terminal_endpoint()?).await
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
            .block_on(super::herdr_picker::run(language, json))
    });
    Some(
        result
            .map_or_else(|error| super::report_failure(error, json, language), |()| 0)
            .into(),
    )
}
