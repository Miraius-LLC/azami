//! Assemble the application libraries into the azami executable.

mod build_identity;
mod worker_notices;
mod worker_pairing;

use std::{
    ffi::OsString,
    io::{self, BufRead as _, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};

use azami_cli::{
    Command, ConfigCommand, Failure, HookSettingsResult, Language, LocalConfig, MemberArgs,
    ServerCommand, SuccessReport, TaskCommand, WorkerCommand, explain_config, member_client,
    operator_client, quote_shell_word, write_json, write_member_status, write_run_status,
};
use azami_client::{Client, ClientError, Credential};
use azami_config::{
    CLIENT_TOKEN_ENV, CredentialScope, CredentialStore, CredentialTarget, Environment, FileLayer,
    Invocation, Origin, Resolved, ResolvedSettings, WORKER_PROVIDER_SOCKET_ENV, WorkerDeployment,
    load_worker_deployment, load_worker_origin, resolve, resolve_worker, save_worker_origin,
    user_config_path,
};
use azami_plugin::{SessionId, TargetId, WorkerHost};
use azami_server::{
    LedgerReaderRegistrationTimeout, ListenerConfigError, MigrationRemediation, ReadinessError,
    ReadinessStatus, StorageError,
};
use secrecy::{ExposeSecret as _, SecretString};

#[cfg(target_os = "macos")]
mod worker_service;

fn main() -> ExitCode {
    if let Some(_hook) = azami_cli::hook_receipt_invocation() {
        #[cfg(unix)]
        run_hook_receipt(_hook);
        return ExitCode::SUCCESS;
    }
    let invocation = azami_cli::parse();
    if matches!(invocation.command, Ok(None)) {
        return ExitCode::SUCCESS;
    }
    #[cfg(target_os = "macos")]
    let _managed_logs = if matches!(
        &invocation.command,
        Ok(Some(Command::Worker {
            action: WorkerCommand::Start,
            ..
        }))
    ) {
        match worker_service::logging::start_from_environment() {
            Ok(guard) => guard,
            Err(error) => {
                let failure = Failure::Service(error);
                let report = failure.terminal_report(invocation.language);
                let _ = writeln!(io::stderr().lock(), "{report}");
                return ExitCode::from(report.exit_code);
            }
        }
    } else {
        None
    };
    let mut runtime = tokio::runtime::Builder::new_multi_thread();
    if !matches!(
        invocation.command,
        Ok(Some(Command::Server { .. } | Command::Worker { .. }))
    ) {
        runtime.worker_threads(1);
    }
    runtime
        .enable_all()
        .build()
        .expect("Failed building the runtime")
        .block_on(run_invocation(invocation))
}

#[cfg(unix)]
fn run_hook_receipt(hook: azami_cli::HookReceiptInvocation) {
    use azami_cli::HookReceiptInvocation;
    use azami_worker::hook_receipts::{HOOK_RECEIPT_BUDGET, socket_path, try_forward_until};
    use tokio::time::{Instant, timeout_at};

    let deadline = Instant::now() + HOOK_RECEIPT_BUDGET;
    let (socket, codex_home) = match hook {
        HookReceiptInvocation::Invalid => return,
        HookReceiptInvocation::Environment => {
            let Ok(socket) = socket_path() else {
                return;
            };
            (socket, None)
        }
        HookReceiptInvocation::InstalledCodex { socket, home } => (socket, Some(home)),
    };
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return;
    };
    runtime.block_on(async {
        let submission =
            tokio::task::spawn_blocking(|| azami_cli::read_hook_submission(io::stdin().lock()));
        if let Ok(Ok(Some(submission))) = timeout_at(deadline, submission).await
            && let Err((delivery_id, failure)) = try_forward_until(
                &socket,
                &submission.session_id,
                &submission.prompt,
                deadline,
            )
            .await
        {
            eprintln!("Hook receipt not acknowledged for Delivery {delivery_id}: {failure}");
            if let Some(home) = codex_home {
                // Bound the persisted ID as a frame can come from untrusted stdin.
                let delivery_id: String = delivery_id.chars().take(128).collect();
                let diagnostic =
                    format!("Hook receipt not acknowledged for Delivery {delivery_id}: {failure}");
                let write = tokio::task::spawn_blocking(move || {
                    azami_cli::record_codex_hook_failure(&home, &diagnostic)
                });
                // The installed hook has one second to exit. Reserve room for
                // process shutdown even when the Worker never acknowledges.
                let diagnostic_deadline = deadline + std::time::Duration::from_millis(75);
                let _ = timeout_at(diagnostic_deadline, write).await;
            }
        }
    });
    // A provider can leave its stdin pipe open. Runtime drop would wait for
    // the blocking reader even after the timeout.
    runtime.shutdown_background();
}

async fn run_invocation(invocation: azami_cli::ParsedInvocation) -> ExitCode {
    let writes_result = matches!(
        invocation.command,
        Ok(Some(
            Command::Config { .. }
                | Command::Run { .. }
                | Command::Pane { .. }
                | Command::Task(_)
                | Command::Report(_)
                | Command::Inbox(_)
                | Command::Hooks { .. }
                | Command::HookReceipt
        ))
    );
    #[cfg(target_os = "macos")]
    let service_result = matches!(
        &invocation.command,
        Ok(Some(Command::Worker {
            action: WorkerCommand::Install { .. }
                | WorkerCommand::Status
                | WorkerCommand::Restart
                | WorkerCommand::Uninstall,
            ..
        }))
    );
    let result = match invocation.command {
        Ok(None) => return ExitCode::SUCCESS,
        Ok(Some(command)) => {
            run(
                command,
                invocation.json,
                invocation.language,
                invocation.language_option,
            )
            .await
        }
        Err(failure) => Err(failure),
    };
    #[cfg(target_os = "macos")]
    let writes_result = writes_result || service_result;
    let result = result.and_then(|()| {
        if invocation.json && !writes_result {
            let report = SuccessReport { result: () };
            write_json(io::stdout().lock(), &report).map_err(Failure::OutputFailed)?;
        }
        Ok(())
    });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            let report = if invocation.json {
                let report = failure.report();
                let _ = write_json(io::stderr().lock(), &report);
                report
            } else {
                let report = failure.terminal_report(invocation.language);
                let _ = writeln!(io::stderr().lock(), "{report}");
                report
            };
            ExitCode::from(report.exit_code)
        }
    }
}

async fn run(
    command: Command,
    json: bool,
    language: Language,
    language_option: Option<OsString>,
) -> Result<(), Failure> {
    match command {
        Command::Server { config, action } => {
            let (listen, bind_address) = match &action {
                ServerCommand::Start {
                    listen,
                    bind_address,
                } => (listen.clone(), *bind_address),
                _ => (None, None),
            };
            tracing_subscriber::fmt()
                .json()
                .with_writer(std::io::stdout)
                .with_current_span(false)
                .with_span_list(false)
                .log_internal_errors(!json)
                .init();
            let config =
                azami_server::Config::load(config.as_deref(), listen.clone(), bind_address)
                    .map_err(|error| log_server_failure(error, None, None))?;
            let config_path = config.deployment_file();
            let command = if config.database_url_from_environment() {
                // Pass the original override through the shell without printing its value.
                r#"AZAMI_DATABASE_URL="${AZAMI_DATABASE_URL:?Restore the original AZAMI_DATABASE_URL}" azami server"#
            } else {
                "azami server"
            };
            let retry_command = server_retry_command(
                &format!("{command} start"),
                config_path,
                listen.as_deref(),
                bind_address,
            );
            let migration_command =
                server_retry_command(&format!("{command} migrate"), config_path, None, None);
            if let ServerCommand::Migrate = action {
                azami_server::migrate(config)
                    .await
                    .map_err(|error| log_server_failure(error, migration_command, None))?;
                tracing::info!("Ledger migrations are complete");
                return Ok(());
            }
            if matches!(action, ServerCommand::CheckReady) {
                return match azami_server::check_ready(&config).await {
                    Ok(ReadinessStatus::Ready) => Ok(()),
                    Ok(ReadinessStatus::Starting) => Err(Failure::ReadinessStarting {
                        retry_command: readiness_retry_command(config_path),
                    }),
                    Err(error) => Err(log_readiness_failure(&error)),
                };
            }

            build_identity::log("server");
            let herdr = azami_plugin_herdr::HerdrPlugin;
            let hooks = azami_core::Hooks::with_plugins(&[&herdr]);
            azami_server::serve(config, &hooks)
                .await
                .map_err(|error| log_server_failure(error, retry_command, migration_command))
        }
        Command::Config {
            action: ConfigCommand::Explain,
        } => explain_config(json, language_option, io::stdout().lock()),
        Command::Run {
            action:
                azami_cli::RunSubcommand::Status {
                    run,
                    as_member: Some(as_member),
                },
        } => {
            let actor = MemberArgs { run, as_member };
            let client = configured_member_client(&actor).await?;
            write_member_status(&client, actor, io::stdout().lock(), json, language).await
        }
        Command::Run {
            action:
                azami_cli::RunSubcommand::Status {
                    run,
                    as_member: None,
                },
        } => {
            let client = configured_operator_client()?;
            write_run_status(&client, run, io::stdout().lock(), json, language).await
        }
        Command::Pane {
            action: azami_cli::PaneCommand::List,
        } => {
            let client = configured_operator_client()?;
            azami_cli::list_panes(&client, io::stdout().lock(), json, language).await
        }
        Command::Run { action } => {
            let client = configured_operator_client()?;
            action
                .execute(&client, io::stdout().lock(), json, language)
                .await
        }
        Command::Task(TaskCommand::Create(args)) => {
            let client = configured_member_client(&args.actor).await?;
            args.execute(&client, io::stdout().lock(), json, language)
                .await
        }
        #[cfg(unix)]
        Command::Report(args) => {
            let actor = args.actor.clone();
            let configuration = MemberConfiguration::capture()?;
            let settings = configuration.resolve()?;
            args.execute_with(
                async |request| {
                    use std::time::Duration;

                    let mut binding = None;
                    Client::submit_report_with_member(
                        request,
                        Duration::from_millis(settings.non_replayable_unary_deadline_ms().get()),
                        Duration::from_millis(settings.unary_deadline_ms.value.get()),
                        async || {
                            configured_member_connection(
                                &actor,
                                &configuration.pane,
                                &settings,
                                &mut binding,
                            )
                            .await
                        },
                        |failure| match failure {
                            Failure::MemberConnection(error) => *error,
                            Failure::MemberPreparationTimedOut => ClientError::DeadlineExceeded,
                            _ => ClientError::MemberCredentialRejected,
                        },
                        Failure::MemberConnection,
                    )
                    .await
                },
                io::stdin().lock(),
                io::stdout().lock(),
                json,
                language,
            )
            .await
        }
        #[cfg(not(unix))]
        Command::Report(_) => Err(Failure::MemberConnection(
            ClientError::MemberCredentialRejected,
        )),
        Command::Task(TaskCommand::Close(args)) => {
            let client = configured_member_client(&args.actor).await?;
            args.execute(&client, io::stdout().lock(), json, language)
                .await
        }
        Command::Task(TaskCommand::Cancel(args)) => {
            let client = if let Some(actor) = args.member_actor() {
                configured_member_client(&actor).await?
            } else {
                configured_operator_client()?
            };
            args.execute(&client, io::stdout().lock(), json, language)
                .await
        }
        Command::Task(TaskCommand::Reports(args)) => {
            let client = configured_member_client(&args.actor).await?;
            args.execute(&client, io::stdout().lock(), json, language)
                .await
        }
        Command::Inbox(args) => {
            let client = configured_member_client(&args.actor).await?;
            args.execute(&client, io::stdout().lock(), json, language)
                .await
        }
        Command::Worker { config, action } => {
            run_worker(config.as_deref(), action, json, language).await
        }
        Command::Hooks {
            action: azami_cli::HooksCommand::Install,
        } => {
            #[cfg(unix)]
            let socket = Some(validated_receipt_socket_path(Failure::HookInstallFailed)?);
            #[cfg(not(unix))]
            let socket: Option<PathBuf> = None;
            write_hook_settings_result(
                azami_cli::install_agent_hooks(socket.as_deref())?,
                json,
                language,
            )
        }
        Command::Hooks {
            action: azami_cli::HooksCommand::Uninstall,
        } => write_hook_settings_result(azami_cli::uninstall_agent_hooks()?, json, language),
        Command::HookReceipt => Ok(()),
    }
}

fn write_hook_settings_result(
    result: HookSettingsResult,
    json: bool,
    language: Language,
) -> Result<(), Failure> {
    if json {
        result.write(io::stdout().lock(), json, language)
    } else {
        result.write(io::stderr().lock(), json, language)
    }
    .map_err(Failure::OutputFailed)
}

fn capture_config_environment<T>(
    prepare: impl FnOnce(Option<PathBuf>, Option<PathBuf>) -> Result<T, Failure>,
) -> Result<(T, Environment), Failure> {
    capture_config_environment_with(|key| std::env::var_os(key), prepare)
}

fn capture_config_environment_with<T>(
    mut read: impl FnMut(&str) -> Option<OsString>,
    prepare: impl FnOnce(Option<PathBuf>, Option<PathBuf>) -> Result<T, Failure>,
) -> Result<(T, Environment), Failure> {
    let xdg = read("XDG_CONFIG_HOME").map(PathBuf::from);
    let home = read("HOME").map(PathBuf::from);
    let prepared = prepare(xdg, home)?;
    Ok((prepared, Environment::capture(read)))
}

fn configured_operator_client() -> Result<Client, Failure> {
    use std::io::IsTerminal as _;

    fn config_failure(error: impl std::fmt::Display) -> Failure {
        Failure::InvalidConfiguration {
            diagnostic: error.to_string(),
        }
    }
    let (local, environment) = capture_config_environment(|xdg, home| {
        LocalConfig::load(xdg.as_deref(), home.as_deref()).map_err(config_failure)
    })?;
    let settings =
        resolve(local.inputs(), &environment, &Invocation::default()).map_err(config_failure)?;
    operator_client(
        &settings,
        &CredentialStore::from_environment(),
        None,
        std::env::var_os(CLIENT_TOKEN_ENV),
        io::stdin().is_terminal(),
    )
}

#[cfg(unix)]
#[derive(Clone, PartialEq, Eq)]
struct MemberConnectionBinding {
    origin: String,
    pane: TargetId,
    session: SessionId,
}

#[cfg(unix)]
struct MemberConfiguration {
    pane: TargetId,
    local: LocalConfig,
    origin_path: Option<PathBuf>,
    environment: Environment,
}

#[cfg(unix)]
impl MemberConfiguration {
    fn capture() -> Result<Self, Failure> {
        // Check for a local Member before reading Worker configuration. The
        // provider and the Worker still verify the pane session and server seat.
        let pane = std::env::var("HERDR_PANE_ID")
            .ok()
            .filter(|pane| !pane.trim().is_empty())
            .map(TargetId)
            .ok_or(Failure::MemberConnection(
                ClientError::MemberCredentialRejected,
            ))?;
        let ((local, origin_path), environment) = capture_config_environment(|xdg, home| {
            let local = LocalConfig::load(xdg.as_deref(), home.as_deref())
                .map_err(worker_config_failure)?;
            Ok((local, worker_origin_path(xdg.as_deref(), home.as_deref())))
        })?;
        Ok(Self {
            pane,
            local,
            origin_path,
            environment,
        })
    }

    fn resolve(&self) -> Result<ResolvedSettings<'_>, Failure> {
        let provider_socket = std::env::var_os(WORKER_PROVIDER_SOCKET_ENV);
        let mut settings = resolve_worker(
            self.local.inputs(),
            &self.environment,
            &Invocation::default(),
            None,
            provider_socket.as_deref().map(Path::new),
        )
        .map_err(worker_config_failure)?;
        apply_saved_worker_origin(&mut settings, self.origin_path.as_deref())?;
        Ok(settings)
    }
}

#[cfg(unix)]
async fn configured_member_client(actor: &MemberArgs) -> Result<Client, Failure> {
    let configuration = MemberConfiguration::capture()?;
    configured_member_connection(
        actor,
        &configuration.pane,
        &configuration.resolve()?,
        &mut None,
    )
    .await
}

#[cfg(not(unix))]
async fn configured_member_client(_: &MemberArgs) -> Result<Client, Failure> {
    Err(Failure::MemberConnection(
        ClientError::MemberCredentialRejected,
    ))
}

#[cfg(unix)]
async fn configured_member_connection(
    actor: &MemberArgs,
    pane: &TargetId,
    settings: &ResolvedSettings<'_>,
    verified_binding: &mut Option<MemberConnectionBinding>,
) -> Result<Client, Failure> {
    let (host, binding) = configured_member_binding(pane, settings, verified_binding).await?;
    formation_member_client(
        settings,
        host.as_ref(),
        &actor.run,
        &actor.as_member,
        &binding.pane,
        &binding.session,
    )
    .await
}

#[cfg(unix)]
async fn configured_member_binding(
    pane: &TargetId,
    settings: &ResolvedSettings<'_>,
    verified_binding: &mut Option<MemberConnectionBinding>,
) -> Result<(Box<dyn WorkerHost>, MemberConnectionBinding), Failure> {
    let no_binding = || Failure::MemberConnection(ClientError::MemberCredentialRejected);
    let provider = if settings.worker_provider_socket.is_none() {
        let socket = azami_worker::hook_receipts::socket_path()
            .and_then(|path| azami_worker::hook_receipts::active_provider_socket(&path))
            .map_err(|_| Failure::MemberConnection(ClientError::Unavailable))?;
        socket.map(azami_plugin_herdr::HerdrWorkerProvider::new)
    } else {
        None
    }
    .unwrap_or_default();
    let host = azami_worker::activate_provider(Some(&provider), settings)
        .map_err(|_| Failure::MemberConnection(ClientError::Unavailable))?
        .ok_or_else(no_binding)?;
    let deadline =
        std::time::Duration::from_millis(settings.non_replayable_unary_deadline_ms().get());
    let observation = tokio::time::timeout(deadline, host.observe())
        .await
        .map_err(|_| Failure::MemberPreparationTimedOut)?
        .map_err(|_| Failure::MemberConnection(ClientError::Unavailable))?;
    let mut matches = observation
        .initial
        .panes
        .iter()
        .filter(|item| &item.target == pane);
    let session = matches
        .next()
        .and_then(|item| item.session.as_ref())
        .filter(|session| !session.id.0.is_empty())
        .filter(|_| matches.next().is_none())
        .ok_or_else(no_binding)?;
    let binding = MemberConnectionBinding {
        origin: settings
            .server_url
            .as_ref()
            .ok_or(Failure::MemberConnection(ClientError::InvalidConfiguration))?
            .value
            .to_string(),
        pane: pane.clone(),
        session: session.id.clone(),
    };
    if verified_binding
        .as_ref()
        .is_some_and(|expected| expected != &binding)
    {
        return Err(no_binding());
    }
    // Pin the first locally verified binding before making any Server calls.
    let binding = verified_binding.get_or_insert(binding).clone();
    Ok((host, binding))
}

/// Internal discovery composition; no CLI command is exposed at this stage.
/// The result describes a point in time and is not a Member credential.
///
/// # Errors
/// Returns the existing configuration, observation or Worker connection failure.
#[cfg(unix)]
pub async fn configured_member_seats() -> Result<Vec<azami_client::DiscoveredMemberSeat>, Failure> {
    let configuration = MemberConfiguration::capture()?;
    let settings = configuration.resolve()?;
    let budget =
        std::time::Duration::from_millis(settings.non_replayable_unary_deadline_ms().get());
    tokio::time::timeout(budget, async {
        let (host, binding) =
            configured_member_binding(&configuration.pane, &settings, &mut None).await?;
        let worker = enrolled_worker_client(
            &binding.origin,
            settings.non_replayable_unary_deadline_ms().get(),
        )?;
        azami_worker::discover_member_seats(
            host.as_ref(),
            &worker,
            &binding.pane,
            &binding.session,
            budget,
        )
        .await
        .map_err(|error| match error {
            azami_worker::MemberCredentialExchangeError::ObservationTimedOut => {
                Failure::MemberPreparationTimedOut
            }
            azami_worker::MemberCredentialExchangeError::Client(error) => {
                Failure::MemberConnection(error)
            }
        })
    })
    .await
    .map_err(|_| Failure::MemberPreparationTimedOut)?
}

#[cfg(unix)]
fn validated_receipt_socket_path(resolution_failure: Failure) -> Result<PathBuf, Failure> {
    let path = azami_worker::hook_receipts::socket_path().map_err(|_| resolution_failure)?;
    std::os::unix::net::SocketAddr::from_pathname(&path).map_err(|_| {
        Failure::WorkerReceiptSocketPathTooLong {
            path: path.to_string_lossy().into_owned(),
        }
    })?;
    Ok(path)
}

async fn run_worker(
    deployment: Option<&Path>,
    action: WorkerCommand,
    json: bool,
    language: Language,
) -> Result<(), Failure> {
    #[cfg(target_os = "macos")]
    if let action @ (WorkerCommand::Install { .. }
    | WorkerCommand::Status
    | WorkerCommand::Restart
    | WorkerCommand::Uninstall) = &action
    {
        return worker_service::run(deployment, action, json, language).await;
    }
    let ((origin_path, xdg, home), environment) = capture_config_environment(|xdg, home| {
        let origin_path = worker_origin_path(xdg.as_deref(), home.as_deref())
            .ok_or_else(|| worker_failure(ClientError::InvalidConfiguration))?;
        Ok((origin_path, xdg, home))
    })?;
    let local =
        LocalConfig::load(xdg.as_deref(), home.as_deref()).map_err(worker_config_failure)?;
    let socket_environment = std::env::var_os(WORKER_PROVIDER_SOCKET_ENV);
    let invocation = Invocation {
        server_url: match &action {
            WorkerCommand::Join { server }
            | WorkerCommand::Recover { server }
            | WorkerCommand::Pairing { server }
            | WorkerCommand::Revoke { server, .. } => {
                // Preserve the client policy for the original CLI spelling.
                Client::validate_endpoint(server).map_err(worker_failure)?;
                Some(server.clone())
            }
            _ => None,
        },
        ..Invocation::default()
    };
    let loaded_deployment = match (&action, deployment) {
        (WorkerCommand::Start | WorkerCommand::Join { .. }, Some(path)) => {
            Some(load_worker_deployment(path).map_err(worker_config_failure)?)
        }
        _ => None,
    };
    let timing = || {
        loaded_deployment
            .as_ref()
            .unwrap_or(&WorkerDeployment::default())
            .resolve()
            .ok_or_else(|| worker_failure(ClientError::InvalidConfiguration))
    };
    // Enrollment validates timing. Only a running Worker selects a provider
    // from the deployment file.
    let provider_deployment = deployment
        .filter(|_| matches!(action, WorkerCommand::Start))
        .zip(loaded_deployment.as_ref());
    let mut settings = resolve_worker(
        local.inputs(),
        &environment,
        &invocation,
        provider_deployment,
        socket_environment.as_deref().map(Path::new),
    )
    .map_err(worker_config_failure)?;
    let unary_deadline_ms = settings.non_replayable_unary_deadline_ms().get();
    let explicit_origin = || {
        settings
            .server_url
            .as_ref()
            .map(|server| &server.value)
            .ok_or_else(|| worker_failure(ClientError::InvalidConfiguration))
    };
    match action {
        #[cfg(target_os = "macos")]
        WorkerCommand::Install { .. }
        | WorkerCommand::Status
        | WorkerCommand::Restart
        | WorkerCommand::Uninstall => Err(Failure::InvalidArguments),
        WorkerCommand::Join { .. } => {
            timing()?;
            let origin = explicit_origin()?.origin().ascii_serialization();
            let target = CredentialTarget::new(&origin, CredentialScope::Worker)
                .map_err(worker_config_failure)?;
            let issued = worker_pairing::enroll(&origin, unary_deadline_ms, json, language).await?;
            CredentialStore::from_environment()
                .save_enrollment(&target, Ok(issued.credential))
                .map_err(|_| Failure::WorkerCredentialStore)?;
            save_worker_origin(&origin_path, &origin).map_err(Failure::WorkerOriginSaveFailed)
        }
        WorkerCommand::Recover { .. } => {
            let origin = explicit_origin()?.origin().ascii_serialization();
            let client = enrolled_worker_client(&origin, unary_deadline_ms)?;
            // This authenticated handshake checks the saved credential
            // without opening a Worker connection generation.
            client
                .member_credential_exchange()
                .await
                .map_err(worker_failure)?;
            save_worker_origin(&origin_path, &origin).map_err(Failure::WorkerOriginSaveFailed)
        }
        WorkerCommand::Pairing { .. } => {
            // This command intentionally writes the one-use secret to the terminal.
            // Machine-readable diagnostics, logs and piped output must not carry it.
            use std::io::IsTerminal as _;
            if json || !io::stdout().is_terminal() {
                return Err(Failure::InvalidArguments);
            }
            let client = Client::new(
                explicit_origin()?.as_str(),
                unary_deadline_ms,
                Credential::Client(input_credential()?),
            )
            .map_err(worker_failure)?;
            let pairing = client
                .grant_worker_pairing()
                .await
                .map_err(worker_failure)?;
            azami_cli::write_worker_pairing(
                io::stdout().lock(),
                io::stderr().lock(),
                language,
                &pairing.node_id,
                pairing.pairing_input.expose_secret(),
                &explicit_origin()?.origin().ascii_serialization(),
            )
            .map_err(Failure::OutputFailed)
        }
        WorkerCommand::Revoke { node, .. } => {
            let client = Client::new(
                explicit_origin()?.as_str(),
                unary_deadline_ms,
                Credential::Client(input_credential()?),
            )
            .map_err(worker_failure)?;
            client.revoke_worker(&node).await.map_err(worker_failure)
        }
        WorkerCommand::Start => {
            let timing = timing()?;
            #[cfg(unix)]
            let receipt_socket =
                validated_receipt_socket_path(worker_failure(ClientError::InvalidConfiguration))?;
            apply_saved_worker_origin(&mut settings, Some(&origin_path))?;
            let origin = settings
                .server_url
                .as_ref()
                .ok_or_else(|| worker_failure(ClientError::AuthenticationFailed))?;
            let client = enrolled_worker_client(origin.value.as_str(), unary_deadline_ms)?;
            let shutdown = worker_shutdown()?;
            #[cfg(unix)]
            let host = azami_worker::activate_provider(
                Some(&azami_plugin_herdr::HerdrWorkerProvider::default()),
                &settings,
            )
            .map_err(|_| worker_failure(ClientError::InvalidConfiguration))?;
            #[cfg(not(unix))]
            let host = if settings.worker_provider_socket.is_some() {
                return Err(worker_failure(ClientError::InvalidConfiguration));
            } else {
                None
            };
            #[cfg(unix)]
            let host = host.map(std::sync::Arc::<dyn WorkerHost>::from);
            #[cfg(unix)]
            let observation_host = host
                .clone()
                .map(|host| Box::new(host) as Box<dyn WorkerHost>);
            #[cfg(not(unix))]
            let observation_host = host;
            #[cfg(unix)]
            let runtime_catalog =
                azami_worker::native_input::runtime_catalog(language).map_err(worker_failure)?;
            #[cfg(unix)]
            let delivery_budget =
                std::time::Duration::from_millis(settings.delivery_deadline_ms.value.get());
            let client = client.with_delivery_offers();
            #[cfg(unix)]
            let (hook_listener, hook_deadline) = {
                let listener = azami_worker::hook_receipts::Listener::bind(&receipt_socket)
                    .map_err(|_| worker_failure(ClientError::InvalidConfiguration))?;
                if let Some(socket) = &settings.worker_provider_socket {
                    listener
                        .publish_provider_socket(&socket.value)
                        .map_err(|_| worker_failure(ClientError::InvalidConfiguration))?;
                }
                let deadline =
                    std::time::Duration::from_millis(settings.delivery_deadline_ms.value.get());
                (listener, deadline)
            };
            #[cfg(unix)]
            let receipt_store = {
                let data_home = std::env::var_os("XDG_DATA_HOME");
                let directory = azami_config::credential_directory(
                    data_home.as_deref().map(Path::new),
                    home.as_deref(),
                )
                .ok_or_else(|| worker_failure(ClientError::InvalidConfiguration))?;
                let data_directory = directory
                    .parent()
                    .ok_or_else(|| worker_failure(ClientError::InvalidConfiguration))?;
                azami_worker::hook_receipts::ReceiptStore::open(
                    data_directory,
                    origin.value.as_str(),
                )
                .map_err(|error| {
                    eprintln!(
                        "Worker could not open its hook receipt queue: {}",
                        error.kind()
                    );
                    worker_failure(ClientError::InvalidConfiguration)
                })?
            };
            let receive_receipt = async || {
                #[cfg(unix)]
                loop {
                    let (request, peer) = hook_listener
                        .receive_for_ack(hook_deadline)
                        .await
                        .map_err(hook_accept_error)?;
                    let delivery_id = request
                        .receipt
                        .as_option()
                        .map(|receipt| receipt.delivery_id.clone());
                    match azami_worker::native_input::validate_hook_receipt_with_budget(
                        host.as_deref(),
                        request,
                        hook_deadline,
                    )
                    .await
                    {
                        Ok(request) => {
                            return Ok(azami_worker::hook_receipts::ReceiptIntake::from_peer(
                                request, peer,
                            ));
                        }
                        Err(error) => {
                            let delivery_id = delivery_id.as_deref().unwrap_or("unknown");
                            eprintln!("Hook receipt rejected for Delivery {delivery_id}: {error}");
                        }
                    }
                }
                #[cfg(not(unix))]
                std::future::pending().await
            };
            #[cfg(unix)]
            let run_connection =
                azami_worker::hook_receipts::run_connection_with_persistent_receipts_observed;
            #[cfg(not(unix))]
            let run_connection = azami_worker::run_connection_with_worker_and_receipts_observed;
            build_identity::log("worker");
            let notices = worker_notices::WorkerNotices::new(json, language);
            let result = notices
                .run(run_connection(
                    &client,
                    #[cfg(unix)]
                    receipt_store,
                    timing,
                    observation_host,
                    (shutdown, |event| notices.observe(event)),
                    async |connected, _gate, delivery| {
                        #[cfg(unix)]
                        if let Some(host) = host.as_deref() {
                            return azami_worker::native_input::handle_offer(
                                host,
                                &runtime_catalog,
                                connected,
                                _gate,
                                delivery,
                                delivery_budget,
                            )
                            .await;
                        }
                        azami_worker::defer_unroutable_offer(connected, delivery).await
                    },
                    receive_receipt,
                ))
                .await;
            result.map_err(|error| Failure::Worker {
                error,
                retry_command: deployment.is_none().then_some("azami worker start"),
            })
        }
    }
}

#[cfg(unix)]
fn hook_accept_error(error: io::Error) -> ClientError {
    // ENFILE and EMFILE have these values on Linux and macOS. Stable Rust
    // does not expose the corresponding ErrorKind yet.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    if matches!(error.raw_os_error(), Some(23 | 24)) {
        return ClientError::Unavailable;
    }

    match error.kind() {
        io::ErrorKind::Interrupted
        | io::ErrorKind::WouldBlock
        | io::ErrorKind::ConnectionAborted
        | io::ErrorKind::ConnectionReset
        | io::ErrorKind::OutOfMemory => ClientError::Unavailable,
        _ => ClientError::InvalidConfiguration,
    }
}

#[cfg(all(test, unix))]
#[test]
fn hook_accept_errors_distinguish_retryable_and_fatal_failures() {
    for kind in [io::ErrorKind::Interrupted, io::ErrorKind::ConnectionAborted] {
        assert_eq!(hook_accept_error(kind.into()), ClientError::Unavailable);
    }
    assert_eq!(
        hook_accept_error(io::ErrorKind::InvalidInput.into()),
        ClientError::InvalidConfiguration
    );
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    for errno in [23, 24] {
        assert_eq!(
            hook_accept_error(io::Error::from_raw_os_error(errno)),
            ClientError::Unavailable
        );
    }
}

/// Acquire a Member client at the configured origin for Formation command dispatch.
///
/// Dispatch supplies the selected local host and binding. Credential exchange
/// only acquires authority for a later Run operation.
///
/// # Errors
///
/// Returns a configuration, Worker enrollment, or Member exchange failure.
pub async fn formation_member_client(
    settings: &ResolvedSettings<'_>,
    host: &dyn WorkerHost,
    run_id: &str,
    member_id: &str,
    pane: &TargetId,
    session: &SessionId,
) -> Result<Client, Failure> {
    let server = settings
        .server_url
        .as_ref()
        .ok_or(Failure::MemberConnection(ClientError::InvalidConfiguration))?;
    let worker = enrolled_worker_client(
        server.value.as_str(),
        settings.non_replayable_unary_deadline_ms().get(),
    )?;
    let exchange = azami_worker::exchange_member_credential(
        host,
        &worker,
        run_id,
        member_id,
        pane,
        session,
        std::time::Duration::from_millis(settings.non_replayable_unary_deadline_ms().get()),
    )
    .await
    .map_err(|error| match error {
        azami_worker::MemberCredentialExchangeError::ObservationTimedOut => {
            Failure::MemberPreparationTimedOut
        }
        azami_worker::MemberCredentialExchangeError::Client(error) => {
            Failure::MemberConnection(error)
        }
    })?;
    member_client(settings, Ok(exchange))
}

fn enrolled_worker_client(origin: &str, unary_deadline_ms: u64) -> Result<Client, Failure> {
    Client::validate_endpoint(origin).map_err(worker_failure)?;
    let target =
        CredentialTarget::new(origin, CredentialScope::Worker).map_err(worker_config_failure)?;
    let credential = CredentialStore::from_environment()
        .resolve(&target, None, None, false)
        .map_err(|_| Failure::WorkerCredentialStore)?
        .ok_or_else(|| worker_failure(ClientError::AuthenticationFailed))?;
    Client::new(
        target.origin().as_str(),
        unary_deadline_ms,
        Credential::Worker(credential.secret),
    )
    .map_err(worker_failure)
}

fn worker_origin_path(xdg: Option<&Path>, home: Option<&Path>) -> Option<PathBuf> {
    user_config_path(xdg, home).map(|path| path.with_file_name("worker-origin"))
}

fn apply_saved_worker_origin<'a>(
    settings: &mut ResolvedSettings<'a>,
    path: Option<&'a Path>,
) -> Result<(), Failure> {
    if settings.server_url.is_none()
        && let Some(path) = path
    {
        match load_worker_origin(path) {
            Ok(origin) => {
                settings.server_url = Some(Resolved {
                    value: origin.parse().map_err(worker_config_failure)?,
                    origin: Origin::File(FileLayer::User, path),
                });
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(worker_config_failure(error)),
        }
    }
    Ok(())
}

fn input_credential() -> Result<SecretString, Failure> {
    read_credential(io::stdin().lock())
}

fn read_credential(input: impl io::BufRead) -> Result<SecretString, Failure> {
    let mut secret = String::new();
    input
        .take(4_097)
        .read_line(&mut secret)
        .map_err(worker_config_failure)?;
    let size = secret.trim_end_matches(['\r', '\n']).len();
    secret.truncate(size);
    if secret.is_empty() || secret.len() > 4_096 {
        return Err(worker_failure(ClientError::AuthenticationFailed));
    }
    Ok(SecretString::from(secret))
}

fn worker_shutdown() -> Result<impl Future<Output = ()>, Failure> {
    #[cfg(unix)]
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        .map_err(worker_config_failure)?;
    Ok(async move {
        #[cfg(unix)]
        tokio::select! {
            _ = terminate.recv() => {}
            _ = tokio::signal::ctrl_c() => {}
        }
        #[cfg(not(unix))]
        let _ = tokio::signal::ctrl_c().await;
    })
}

fn worker_failure(error: ClientError) -> Failure {
    Failure::Worker {
        error,
        retry_command: None,
    }
}

fn worker_config_failure(_: impl std::error::Error) -> Failure {
    worker_failure(ClientError::InvalidConfiguration)
}

fn readiness_retry_command(config: Option<&Path>) -> String {
    server_retry_command("azami server check-ready", config, None, None)
        .unwrap_or_else(|| "azami server --help".to_owned())
}

fn server_retry_command(
    command: &str,
    config: Option<&Path>,
    listen: Option<&str>,
    bind_address: Option<std::net::IpAddr>,
) -> Option<String> {
    let shell_word =
        |value: &str| (!value.chars().any(char::is_control)).then(|| quote_shell_word(value));
    let mut retry = command.to_owned();
    if let Some(config) = config {
        let path = config.to_str()?;
        retry.push_str(if path.starts_with('-') {
            " --config="
        } else {
            " --config "
        });
        retry.push_str(&shell_word(path)?);
    }
    if let Some(listen) = listen {
        retry.push_str(" --listen ");
        retry.push_str(&shell_word(listen)?);
    }
    if let Some(bind_address) = bind_address {
        retry.push_str(" --bind-address ");
        retry.push_str(&bind_address.to_string());
    }
    Some(retry)
}

fn log_readiness_failure(error: &ReadinessError) -> Failure {
    let failure = match error {
        ReadinessError::ClientSetup(_)
        | ReadinessError::Transport(_)
        | ReadinessError::UnexpectedStatus(_) => Failure::ReadinessCheckFailed,
    };
    let report = failure.report();
    let code = report.code;
    tracing::error!(%code, %error, retryable = report.retry_safe, next = report.next_commands[0]);
    failure
}

fn log_server_failure(
    error: io::Error,
    retry_command: Option<String>,
    migration_command: Option<String>,
) -> Failure {
    let cause = error.get_ref();
    let failure = if let Some(timeout) =
        cause.and_then(|cause| cause.downcast_ref::<LedgerReaderRegistrationTimeout>())
    {
        Failure::LedgerReaderRegistrationTimedOut {
            stage: timeout.stage(),
            budget_seconds: timeout.budget_seconds().to_string(),
            retry_command,
        }
    } else if let Some(error) = cause.and_then(|cause| cause.downcast_ref::<StorageError>()) {
        classify_storage_failure(error, retry_command, migration_command)
    } else {
        match cause.and_then(|cause| cause.downcast_ref::<ListenerConfigError>()) {
            Some(listener) => Failure::ServerListener {
                log_code: listener.code(),
            },
            None => Failure::ServerFailed,
        }
    };
    let report = failure.report();
    let code = report.log_code();
    if let Some(cause) = report.cause {
        tracing::error!(%code, %cause, %error, retryable = report.retry_safe, next = report.next_commands[0]);
    } else {
        tracing::error!(%code, %error, retryable = report.retry_safe, next = report.next_commands[0]);
    }
    failure
}

fn classify_storage_failure(
    error: &StorageError,
    retry_command: Option<String>,
    migration_command: Option<String>,
) -> Failure {
    use azami_server::ConnectionFailure;

    let connection_failure = match error {
        StorageError::Connect(_, cause) => *cause,
        StorageError::InvalidUrl => ConnectionFailure::InvalidConfiguration,
        StorageError::Migrate(_, migration) => {
            let recovery_action = match migration.remediation() {
                MigrationRemediation::RunMigration => {
                    return Failure::ServerMigrationRequired { migration_command };
                }
                MigrationRemediation::RetryStartup => {
                    return Failure::ServerMigrationTimedOut { retry_command };
                }
                MigrationRemediation::UseCompatibleRelease => "use_compatible_release",
                MigrationRemediation::RecoverLedger => "recover_ledger",
                MigrationRemediation::UseReleaseWithMigrationPolicy => {
                    "use_release_with_migration_policy"
                }
                MigrationRemediation::RestoreCompleteBackup => "restore_complete_backup",
                MigrationRemediation::CheckDatabaseAndRecover => "check_database_and_recover",
            };
            return Failure::ServerMigrationFailed {
                code: migration.code(),
                recovery_action,
            };
        }
    };
    Failure::LedgerUnavailable {
        cause: connection_failure.code(),
        retry_safe: connection_failure.retry_safe(),
        retry_command,
    }
}

#[cfg(test)]
mod config_environment_tests {
    use std::cell::RefCell;

    use super::*;

    #[test]
    fn listener_failures_keep_their_specific_log_codes() {
        for error in [
            ListenerConfigError::InvalidPort,
            ListenerConfigError::PortConflict,
        ] {
            let code = error.code();
            let failure = log_server_failure(io::Error::from(error), None, None);
            let report = failure.report();
            assert_eq!(report.log_code(), code);
            assert_eq!(report.code, "server_failed");
            assert!(!report.retry_safe);
            assert_eq!(report.next_commands, ["azami server --help"]);
            assert_eq!(report.exit_code, 1);
        }
    }

    #[test]
    fn migration_failure_reports_keep_the_storage_code_and_remediation() {
        use azami_storage::{Backend, MigrationFailure};

        let retry = "azami server start --config 'deployment.toml'";
        let migrate = "azami server --config 'deployment.toml' migrate";
        for (kind, action, retry_safe, next) in [
            (
                MigrationFailure::RequiresMigration,
                "run_migration",
                false,
                migrate,
            ),
            (
                MigrationFailure::StartupTimeout,
                "retry_after_contention",
                true,
                retry,
            ),
            (
                MigrationFailure::IncompatibleGeneration,
                "use_compatible_release",
                false,
                "azami server --help",
            ),
            (
                MigrationFailure::InvalidMetadata,
                "recover_ledger",
                false,
                "azami server --help",
            ),
            (
                MigrationFailure::InvalidHistory,
                "recover_ledger",
                false,
                "azami server --help",
            ),
            (
                MigrationFailure::MissingMigrationPolicy,
                "use_release_with_migration_policy",
                false,
                "azami server --help",
            ),
            (
                MigrationFailure::IncompleteSchema,
                "restore_complete_backup",
                false,
                "azami server --help",
            ),
            (
                MigrationFailure::Apply,
                "check_database_and_recover",
                false,
                "azami server --help",
            ),
        ] {
            let failure = classify_storage_failure(
                &StorageError::Migrate(Backend::Sqlite, kind),
                Some(retry.into()),
                Some(migrate.into()),
            );
            let english = failure.report();
            let japanese = failure.terminal_report(Language::Japanese);
            assert_ne!(english.message, japanese.message, "{}", kind.code());
            for report in [&english, &japanese] {
                assert_eq!(report.log_code(), kind.code());
                assert_eq!(report.code, kind.code());
                assert_eq!(report.recovery_action, Some(action));
                assert_eq!(report.retry_safe, retry_safe);
                assert_eq!(report.next_commands, [next]);
                assert_eq!(report.exit_code, 1);
            }

            let mut json = Vec::new();
            write_json(&mut json, &english).unwrap();
            let json = String::from_utf8(json).unwrap();
            assert!(
                json.contains(&format!(r#""code":"{}""#, kind.code())),
                "{json}"
            );
            assert!(
                json.contains(&format!(r#""recovery_action":"{action}""#)),
                "{json}"
            );
        }
    }

    #[test]
    fn migration_retry_never_falls_back_to_a_different_deployment() {
        use azami_storage::{Backend, MigrationFailure};

        for (kind, next) in [
            (
                MigrationFailure::RequiresMigration,
                "azami server migrate --help",
            ),
            (MigrationFailure::StartupTimeout, "azami server --help"),
        ] {
            let failure = classify_storage_failure(
                &StorageError::Migrate(Backend::Postgres, kind),
                None,
                None,
            );
            let report = failure.report();
            assert!(!report.retry_safe);
            assert_eq!(report.next_commands, [next]);
        }
        let retry = "azami server --config 'deployment.toml' migrate";
        let failure = classify_storage_failure(
            &StorageError::Migrate(Backend::Postgres, MigrationFailure::StartupTimeout),
            Some(retry.into()),
            None,
        );
        let report = failure.report();
        assert!(report.retry_safe);
        assert_eq!(report.next_commands, [retry]);
    }

    #[test]
    fn startup_reader_timeout_preserves_retry_safety_and_exit_code() {
        for retry_command in [
            None,
            Some("azami server start --listen 127.0.0.1".to_owned()),
        ] {
            let failure = Failure::LedgerReaderRegistrationTimedOut {
                budget_seconds: "2".into(),
                stage: "register",
                retry_command: retry_command.clone(),
            };
            let report = failure.report();
            assert_eq!(report.code, "ledger_reader_registration_timeout");
            assert_eq!(report.log_code(), report.code);
            assert_eq!(report.exit_code, 124);
            assert_eq!(report.retry_safe, retry_command.is_some());
            assert_eq!(
                report.next_commands,
                [retry_command.as_deref().unwrap_or("azami server --help")]
            );
        }
    }

    #[test]
    fn server_start_retry_preserves_explicit_configuration_and_listener() {
        assert_eq!(
            server_retry_command(
                "azami server start",
                Some(Path::new("with spaces and ' quote.toml")),
                Some("127.0.0.1:7420"),
                None,
            )
            .as_deref(),
            Some(
                r"azami server start --config 'with spaces and '\'' quote.toml' --listen '127.0.0.1:7420'"
            ),
        );
        assert_eq!(
            server_retry_command(
                "azami server start",
                None,
                None,
                Some("::1".parse().unwrap())
            )
            .as_deref(),
            Some("azami server start --bind-address ::1"),
        );
        assert_eq!(
            server_retry_command(
                "azami server start",
                Some(Path::new("-fixture.toml")),
                None,
                None
            )
            .as_deref(),
            Some("azami server start --config='-fixture.toml'"),
        );
        assert!(
            server_retry_command(
                "azami server start",
                Some(Path::new("newline\n.toml")),
                None,
                None
            )
            .is_none()
        );
        assert_eq!(
            readiness_retry_command(Some(Path::new("newline\n.toml"))),
            "azami server --help",
        );
    }

    #[cfg(unix)]
    #[test]
    fn server_recovery_uses_help_for_non_utf8_configuration() {
        use std::os::unix::ffi::OsStrExt as _;

        let config = Path::new(std::ffi::OsStr::from_bytes(b"/deploy-\xff.toml"));
        assert!(server_retry_command("azami server start", Some(config), None, None).is_none());
        assert_eq!(readiness_retry_command(Some(config)), "azami server --help");
    }

    #[test]
    fn config_environment_reads_resolver_keys_after_the_prerequisite() {
        let steps = RefCell::new(Vec::new());
        let result = capture_config_environment_with(
            |key| {
                steps.borrow_mut().push(key.to_owned());
                Some(OsString::from(key))
            },
            |xdg, home| {
                assert_eq!(xdg.as_deref(), Some(Path::new("XDG_CONFIG_HOME")));
                assert_eq!(home.as_deref(), Some(Path::new("HOME")));
                steps.borrow_mut().push("prerequisite".to_owned());
                Ok(())
            },
        );
        assert!(result.is_ok());
        assert_eq!(
            steps.into_inner(),
            [
                "XDG_CONFIG_HOME",
                "HOME",
                "prerequisite",
                "AZAMI_LANG",
                "AZAMI_SERVER_URL",
            ]
        );
    }

    #[test]
    fn config_environment_skips_resolver_keys_after_a_failed_prerequisite() {
        let mut keys = Vec::new();
        let result = capture_config_environment_with(
            |key| {
                keys.push(key.to_owned());
                None
            },
            |xdg, home| {
                assert!(xdg.is_none());
                assert!(home.is_none());
                Err::<(), _>(worker_failure(ClientError::InvalidConfiguration))
            },
        );
        assert!(matches!(
            result,
            Err(Failure::Worker {
                error: ClientError::InvalidConfiguration,
                ..
            })
        ));
        assert_eq!(keys, ["XDG_CONFIG_HOME", "HOME"]);
    }
}

#[cfg(test)]
mod formation_tests {
    use azami_config::ResolveInputs;
    use azami_plugin::{
        HostFuture, HostUnavailable, ObservationSubscription, Submission, SubmissionOutcome,
    };

    use super::*;

    struct UnexpectedHost;

    impl WorkerHost for UnexpectedHost {
        fn observe(&self) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>> {
            panic!("missing Formation settings must stop before host observation")
        }

        fn submit<'a>(&'a self, _: Submission<'a>) -> HostFuture<'a, SubmissionOutcome> {
            panic!("Member credential exchange must not submit input")
        }
    }

    #[tokio::test]
    async fn missing_formation_origin_stops_before_worker_exchange() {
        let environment = Environment::default();
        let invocation = Invocation::default();
        let settings = resolve(ResolveInputs::default(), &environment, &invocation).unwrap();
        let failure = formation_member_client(
            &settings,
            &UnexpectedHost,
            "run",
            "member",
            &TargetId("pane".into()),
            &SessionId("session".into()),
        )
        .await
        .err()
        .unwrap();

        assert_eq!(failure.report().code, "invalid_configuration");
    }
}
