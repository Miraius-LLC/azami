//! Assemble the application libraries into the azami executable.

#[cfg(any(target_os = "macos", target_os = "linux"))]
pub mod brand_logo;
mod build_identity;
mod code_enrollment;
#[cfg(any(unix, windows))]
mod composition;
mod formation_copy;
#[cfg(unix)]
mod formation_entry;
#[cfg(all(
    feature = "bundled-herdr",
    any(target_os = "macos", target_os = "linux")
))]
mod herdr_picker;
mod open_wait_checkpoint;
#[cfg(unix)]
mod private_state;
mod server_copy;
mod setup;
mod team_messages;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod terminal_screen;
mod worker_notices;
mod worker_output;
mod worker_registration;

#[cfg(feature = "bundled-herdr")]
const PLUGINS: &[&dyn azami_plugin::Plugin] = &[&azami_plugin_herdr::HerdrPlugin];

#[cfg(not(feature = "bundled-herdr"))]
const PLUGINS: &[&dyn azami_plugin::Plugin] = &[];

use std::{
    ffi::OsString,
    io::{self, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};

#[cfg(any(unix, test))]
use azami_cli::member_client;
use azami_cli::{
    Command, ConfigCommand, Failure, HookSettingsResult, Language, LocalConfig, MemberArgs,
    NodeCommand, OperatorCommand, OperatorRead, ServerCommand, ServerShowSubject, SuccessReport,
    TaskCommand, WorkerAction, WorkerCommand, explain_config, operator_client, quote_shell_word,
    write_json, write_member_status, write_run_status,
};
use azami_client::{Client, ClientError, Credential, MemberBindingFailure};
use azami_config::{
    CredentialScope, CredentialStore, CredentialTarget, Environment, Invocation, ResolvedSettings,
    WORKER_PROVIDER_SOCKET_ENV, WorkerDeployment, load_worker_deployment, load_worker_origin,
    resolve, resolve_worker, worker_origin_path,
};
#[cfg(any(unix, test))]
use azami_plugin::{SessionId, TargetId, WorkerHost};
use azami_server::{
    LedgerReaderRegistrationTimeout, ListenerConfigError, MigrationRemediation, ReadinessError,
    ReadinessStatus, StorageError,
};

#[cfg(all(test, unix))]
#[path = "../../../tests/support/executable.rs"]
mod executable_fixture;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod managed_claude;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod managed_codex;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod managed_worker;
#[cfg(any(target_os = "macos", target_os = "linux", windows))]
mod owned_codex;
// On Unix the standalone build retains the client protocol for local Codex,
// while the owned relay currently needs the bundled adapter.
#[cfg_attr(all(unix, not(feature = "bundled-herdr")), allow(dead_code))]
#[cfg(any(target_os = "macos", target_os = "linux", windows))]
mod owned_mcp;
#[cfg_attr(all(unix, not(feature = "bundled-herdr")), allow(dead_code))]
#[cfg(any(target_os = "macos", target_os = "linux", windows))]
mod owned_worker;
#[cfg(windows)]
mod windows_worker_service;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod worker_service;

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn worker_service_adapter() -> Option<&'static dyn azami_plugin::worker::WorkerServiceAdapter> {
    #[cfg(feature = "bundled-herdr")]
    {
        Some(&azami_plugin_herdr::service::ServiceAdapter)
    }
    #[cfg(not(feature = "bundled-herdr"))]
    None
}

fn main() -> ExitCode {
    #[cfg(windows)]
    if let Some(code) = windows_worker_service::invocation() {
        return code;
    }
    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    if let Some(code) = owned_mcp::invocation() {
        return code;
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    if let Some(code) = owned_codex::supervisor_invocation() {
        return code;
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    if let Some(code) = managed_codex::internal_invocation() {
        return code;
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    if let Some(code) = managed_claude::internal_invocation() {
        return code;
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    if managed_worker::probe_invocation() {
        return ExitCode::SUCCESS;
    }
    if let Some(_hook) = azami_cli::hook_receipt_invocation() {
        #[cfg(unix)]
        run_hook_receipt(_hook, composition::hook_target);
        return ExitCode::SUCCESS;
    }
    #[cfg(all(
        feature = "bundled-herdr",
        any(target_os = "linux", target_os = "macos")
    ))]
    if let Some(code) = composition::run_terminal_popup() {
        return code;
    }
    ExitCode::from(run_parsed(azami_cli::parse()))
}

fn run_parsed(invocation: azami_cli::ParsedInvocation) -> u8 {
    if matches!(invocation.command, Ok(None)) {
        return 0;
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    let managed_logs = if matches!(
        &invocation.command,
        Ok(Some(Command::Worker {
            action: WorkerCommand::Start { .. },
            ..
        }))
    ) {
        match worker_service::managed_start() {
            Ok(guard) => guard,
            Err(error) => {
                let failure = Failure::Service(error);
                let report = failure.terminal_report(invocation.language);
                let _ = writeln!(io::stderr().lock(), "{report}");
                return report.exit_code;
            }
        }
    } else {
        None
    };
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    let codex_launch = matches!(
        &invocation.command,
        Ok(Some(Command::Agent {
            action: azami_cli::AgentCommand::Create {
                runtime: azami_cli::ManagedAgentRuntime::Codex,
                ..
            },
        }))
    );
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let codex_launch = false;
    let mut runtime = if codex_launch {
        tokio::runtime::Builder::new_current_thread()
    } else {
        tokio::runtime::Builder::new_multi_thread()
    };
    if !codex_launch
        && !matches!(
            invocation.command,
            Ok(Some(Command::Server { .. } | Command::Worker { .. }))
        )
    {
        runtime.worker_threads(1);
    }
    let mut worker_output = worker_output::WorkerOutput::default();
    let code = runtime
        .enable_all()
        .build()
        .expect("Failed building the runtime")
        .block_on(Box::pin(run_invocation(invocation, &mut worker_output)));
    #[cfg(target_os = "macos")]
    if let Some(mut logs) = managed_logs
        && let Some(deadline) = worker_output.deadline
    {
        logs.use_shutdown_deadline(deadline, worker_output.writer_finished);
    }
    #[cfg(target_os = "linux")]
    let _ = managed_logs;
    code
}

#[cfg(unix)]
fn run_hook_receipt(hook: azami_cli::HookReceiptInvocation, hook_target: fn() -> Option<String>) {
    use azami_cli::HookReceiptInvocation;
    use azami_worker::hook_receipts::{
        HOOK_RECEIPT_BUDGET, HookUseReport, forward_use_until, socket_path, try_forward_until,
    };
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
    let installed_codex = codex_home.is_some();
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return;
    };
    runtime.block_on(async {
        let submission = tokio::task::spawn_blocking(move || {
            let input = io::stdin().lock();
            if installed_codex {
                azami_cli::read_hook_submission(input).map(azami_cli::ClaudeHook::Prompt)
            } else {
                azami_cli::read_claude_hook(input)
            }
        });
        let Ok(Ok(Some(submission))) = timeout_at(deadline, submission).await else {
            return;
        };
        let submission = match submission {
            azami_cli::ClaudeHook::Prompt(submission) => submission,
            azami_cli::ClaudeHook::Observed(session) => {
                let report = match hook_target() {
                    Some(target) => HookUseReport::from_session_start_hint(session, target),
                    None => HookUseReport::from_session_start(session),
                };
                if let Some(report) = report {
                    let _ = forward_use_until(&socket, &report, deadline).await;
                }
                return;
            }
            azami_cli::ClaudeHook::ClearStart(session) => {
                if let Some(report) = HookUseReport::from_clear_start(session) {
                    let _ = forward_use_until(&socket, &report, deadline).await;
                }
                return;
            }
            azami_cli::ClaudeHook::ClearEnd(session) => {
                if let Some(report) = HookUseReport::from_clear_end(session) {
                    let _ = forward_use_until(&socket, &report, deadline).await;
                }
                return;
            }
        };
        if !installed_codex
            && let Some(prompt_id) = submission.claude_prompt_id
            && let Some(report) =
                HookUseReport::from_prompt(&submission.session_id, prompt_id, &submission.prompt)
        {
            let _ = forward_use_until(&socket, &report, deadline).await;
            return;
        }
        if let Err((delivery_id, failure)) = try_forward_until(
                &socket,
                &submission.session_id,
                &submission.prompt,
                deadline,
            )
            .await
        {
            // The hook frame comes from stdin. Keep its identifier bounded.
            let delivery_id: String = delivery_id.chars().take(128).collect();
            eprintln!("Hook receipt not acknowledged for Delivery {delivery_id}: {failure}");
            let home = codex_home.or_else(|| {
                std::env::var_os("CLAUDE_CONFIG_DIR")
                    .filter(|path| !path.is_empty())
                    .map(PathBuf::from)
                    .or_else(|| std::env::home_dir().map(|home| home.join(".claude")))
                    .filter(|path| path.is_absolute())
            });
            if let Some(home) = home {
                let diagnostic = if installed_codex {
                    format!("Hook receipt not acknowledged for Delivery {delivery_id}: {failure}. Run azami node show.")
                } else {
                    let reason = failure.code();
                    format!("Claude Code hook receipt not acknowledged ({reason}): {failure}. Run azami node show.")
                };
                let write = tokio::task::spawn_blocking(move || {
                    azami_cli::record_hook_failure(&home, &diagnostic)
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

async fn run_invocation(
    mut invocation: azami_cli::ParsedInvocation,
    worker_output: &mut worker_output::WorkerOutput,
) -> u8 {
    let writes_result = matches!(
        invocation.command,
        Ok(Some(
            Command::Member(_)
                | Command::Server {
                    action: ServerCommand::Show { .. },
                    ..
                }
                | Command::Config { .. }
                | Command::Plugin { .. }
                | Command::Operator { .. }
                | Command::Run { .. }
                | Command::Pane { .. }
                | Command::Task(_)
                | Command::Message(_)
                | Command::Node { .. }
                | Command::Hooks { .. }
                | Command::Skills { .. }
                | Command::Setup { .. }
                | Command::HookReceipt
        ))
    );

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let writes_result = writes_result
        || matches!(
            invocation.command,
            Ok(Some(Command::Server {
                action: ServerCommand::Node { .. } | ServerCommand::Stop | ServerCommand::Restart,
                ..
            }))
        );
    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    let service_result = matches!(
        &invocation.command,
        Ok(Some(Command::Worker {
            action: WorkerCommand::Stop | WorkerCommand::Restart,
            ..
        }))
    );
    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    let writes_result = writes_result
        || matches!(
            &invocation.command,
            Ok(Some(Command::Agent {
                action: azami_cli::AgentCommand::Create {
                    runtime: azami_cli::ManagedAgentRuntime::Codex,
                    ..
                }
            }))
        );
    let result = match invocation.command {
        Ok(None) => return 0,
        Ok(Some(Command::Setup { yes, agent, .. })) => {
            setup::run(
                yes,
                agent,
                invocation.json,
                &mut invocation.language,
                PLUGINS,
                invocation.language_option.is_some(),
            )
            .await
        }
        Ok(Some(command)) => {
            use std::io::IsTerminal as _;
            let interactive = !invocation.json
                && io::stdin().is_terminal()
                && io::stderr().is_terminal()
                && io::stdout().is_terminal()
                && matches!(
                    &command,
                    Command::Run { .. }
                        | Command::Member(_)
                        | Command::Task(_)
                        | Command::Pane { .. }
                );
            let waiting_for_reports = matches!(&command, Command::Task(TaskCommand::Wait(_)));
            let language = invocation.language;
            let work = Box::pin(run(
                command,
                invocation.json,
                invocation.language,
                invocation.language_option,
                worker_output,
            ));
            if interactive {
                SERVER_WAIT_NOTICE
                    .scope(
                        ServerWaitNotice {
                            language,
                            shown: std::cell::Cell::new(false),
                        },
                        async {
                            if waiting_for_reports {
                                work.await
                            } else {
                                observe_server_response(work).await
                            }
                        },
                    )
                    .await
            } else {
                work.await
            }
        }
        Err(failure) => Err(failure),
    };
    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    let writes_result = writes_result || service_result;
    if worker_output.deadline.is_some() {
        return worker_output.finish(result, invocation.json, invocation.language);
    }
    let result = result.and_then(|()| {
        if invocation.json && !writes_result {
            let report = SuccessReport { result: () };
            write_json(io::stdout().lock(), &report).map_err(Failure::OutputFailed)?;
        }
        Ok(())
    });
    match result {
        Ok(()) => 0,
        Err(failure) => {
            #[cfg(unix)]
            let failure = team_messages::complete_invalid_destination(failure).await;
            report_failure(failure, invocation.json, invocation.language)
        }
    }
}

fn report_failure(failure: Failure, json: bool, language: Language) -> u8 {
    if json {
        let report = failure.report();
        let _ = write_json(io::stderr().lock(), &report);
        report.exit_code
    } else {
        let report = failure.terminal_report(language);
        let _ = writeln!(io::stderr().lock(), "{report}");
        report.exit_code
    }
}

async fn resolve_member_selection(
    actor: &mut MemberArgs,
    binding: &mut Option<MemberConnectionBinding>,
) -> Result<(), Failure> {
    if actor.run.is_empty() || actor.as_member.is_empty() || team_selector_is_name(&actor.run) {
        let seats = configured_member_seats_with_binding(binding)
            .await
            .map_err(|error| Failure::SelectedActor {
                mode: "member",
                error: Box::new(error),
            })?;
        resolve_member_selection_from_seats(actor, seats)?;
    }
    Ok(())
}

fn resolve_member_selection_from_seats(
    actor: &mut MemberArgs,
    mut seats: Vec<azami_client::DiscoveredMemberSeat>,
) -> Result<(), Failure> {
    if team_selector_is_name(&actor.run) {
        seats.retain(|seat| actor.as_member.is_empty() || seat.member_id == actor.as_member);
        select_team_seats(&mut seats, Some(&actor.run))?;
        actor.run.clone_from(&seats[0].run_id);
    }
    *actor = azami_cli::member_selection::resolve(actor, &seats).map_err(|error| {
        Failure::SelectedActor {
            mode: "member",
            error: Box::new(
                if error == azami_cli::member_selection::SelectionError::NoMatch
                    && !actor.run.is_empty()
                {
                    Failure::ExplicitTeamSeatUnavailable {
                        inspect: format!(
                            "azami team show --operator {}",
                            azami_cli::quote_shell_word(&actor.run)
                        ),
                    }
                } else {
                    Failure::MemberSelection(error)
                },
            ),
        }
    })?;
    Ok(())
}

fn team_selector_is_name(value: &str) -> bool {
    azami_cli::TeamName::parse(value).is_ok()
}

fn ambiguous_team_ids(mut ids: Vec<String>) -> Failure {
    ids.sort();
    ids.dedup();
    Failure::TeamNameAmbiguous {
        candidates: format_candidates(&ids),
    }
}

fn format_candidates(ids: &[String]) -> String {
    ids.iter()
        .take(5)
        .map(|id| id.escape_debug().to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

fn select_team_seats(
    seats: &mut Vec<azami_client::DiscoveredMemberSeat>,
    team: Option<&str>,
) -> Result<(), Failure> {
    let Some(team) = team else {
        return Ok(());
    };
    if !team_selector_is_name(team) {
        seats.retain(|seat| seat.run_id == team);
        return Ok(());
    }
    seats.retain(|seat| seat.team_name.as_deref() == Some(team));
    let mut ids: Vec<_> = seats.iter().map(|seat| seat.run_id.clone()).collect();
    ids.sort();
    ids.dedup();
    match ids.len() {
        0 => Err(Failure::TeamNameNotFound { operator: false }),
        1 => Ok(()),
        _ => Err(ambiguous_team_ids(ids)),
    }
}

async fn operator_team_id(client: &Client, team: &str) -> Result<String, Failure> {
    let name = azami_cli::TeamName::parse(team).map_err(|_| Failure::InvalidArguments)?;
    client
        .resolve_team_id(name.as_str())
        .await
        .map_err(|error| {
            if error.code() == "team_name_not_found" {
                Failure::TeamNameNotFound { operator: true }
            } else {
                Failure::OperatorConnection(error)
            }
        })
}

async fn inspect_unconfirmed_team(team: &str, operator: bool) -> Result<(), Failure> {
    if !team_selector_is_name(team) {
        return Err(Failure::InvalidArguments);
    }
    let run = if operator {
        operator_team_id(&configured_operator_client()?, team).await?
    } else {
        let mut seats = configured_member_seats_with_binding(&mut None).await?;
        select_team_seats(&mut seats, Some(team))?;
        seats[0].run_id.clone()
    };
    Err(Failure::TeamTargetIdRequired {
        inspect: azami_cli::team_inspection_command(&run, operator),
    })
}

#[cfg(unix)]
fn reject_task_create_input() -> Result<(), Failure> {
    use rustix::fs::{FileType, SeekFrom, fstat, seek};
    use std::io::IsTerminal as _;

    let stdin = io::stdin();
    if stdin.is_terminal() {
        return Ok(());
    }

    // Inspect the currently buffered byte count without reading or changing
    // flags on the caller's file description. An open empty pipe is valid.
    let pending = if let Ok(stat) = fstat(&stdin)
        && FileType::from_raw_mode(stat.st_mode) == FileType::RegularFile
    {
        let size = u64::try_from(stat.st_size).unwrap_or_default();
        seek(&stdin, SeekFrom::Current(0)).is_ok_and(|offset| offset < size)
    } else {
        rustix::io::ioctl_fionread(&stdin).is_ok_and(|bytes| bytes != 0)
    };
    if pending {
        Err(Failure::TaskCreateInput)
    } else {
        Ok(())
    }
}

struct ServerWaitNotice {
    language: Language,
    shown: std::cell::Cell<bool>,
}

tokio::task_local! {
    static SERVER_WAIT_NOTICE: ServerWaitNotice;
}

// Observe one command, or one request phase of a polling command. Nothing
// observes the idle interval between report polls.
async fn observe_server_response<T>(work: impl std::future::Future<Output = T>) -> T {
    if !SERVER_WAIT_NOTICE
        .try_with(|notice| !notice.shown.get())
        .unwrap_or(false)
    {
        return work.await;
    }
    tokio::pin!(work);
    tokio::select! {
        biased;
        result = &mut work => return result,
        () = tokio::time::sleep(std::time::Duration::from_secs(1)) => {}
    }
    SERVER_WAIT_NOTICE.with(|notice| {
        if notice.shown.replace(true) {
            return;
        }
        let text = azami_cli::product_catalog(notice.language)
            .and_then(|catalog| catalog.render("formation-recovery-waiting", &[]))
            .unwrap_or_else(|_| String::from("Waiting for the Azami server to respond."));
        let _ = writeln!(io::stderr().lock(), "{text}");
    });
    work.await
}

fn wait_preparation_deadline(
    wait_deadline: tokio::time::Instant,
) -> Result<tokio::time::Instant, Failure> {
    let (local, environment) = capture_config_environment(|xdg, home| {
        LocalConfig::load(xdg.as_deref(), home.as_deref()).map_err(formation_configuration_failure)
    })?;
    let settings = resolve(local.inputs(), &environment, &Invocation::default())
        .map_err(formation_configuration_failure)?;
    azami_client::formation_entry::deadline_within_invocation(std::time::Duration::from_millis(
        settings.unary_deadline_ms.value.get(),
    ))
    .map(|deadline| deadline.min(wait_deadline))
    .map_err(Failure::MemberConnection)
}

async fn run(
    command: Command,
    json: bool,
    language: Language,
    language_option: Option<OsString>,
    worker_output: &mut worker_output::WorkerOutput,
) -> Result<(), Failure> {
    #[cfg(unix)]
    if matches!(command, Command::Task(TaskCommand::Create(_))) {
        reject_task_create_input()?;
    }
    let deadline = formation_invocation_deadline(&command)?;
    let work = Box::pin(run_with_context(
        command,
        json,
        language,
        language_option,
        worker_output,
    ));
    if let Some(deadline) = deadline {
        azami_client::formation_entry::with_invocation_deadline(deadline, work).await
    } else {
        work.await
    }
}

fn formation_invocation_deadline(
    command: &Command,
) -> Result<Option<tokio::time::Instant>, Failure> {
    use std::time::Duration;

    let started = tokio::time::Instant::now();
    if let Command::Task(TaskCommand::Wait(args)) = command {
        return started
            .checked_add(Duration::from_secs(args.timeout))
            .map(Some)
            .ok_or(Failure::InvalidArguments);
    }
    if !matches!(
        command,
        Command::Run { .. }
            | Command::Member(_)
            | Command::Task(_)
            | Command::Pane { .. }
            | Command::Message(_)
    ) {
        return Ok(None);
    }
    // The command's entry point owns configuration diagnostics. In particular,
    // Member commands check the local pane before reporting configuration errors.
    let Ok((local, environment)) = capture_config_environment(|xdg, home| {
        LocalConfig::load(xdg.as_deref(), home.as_deref()).map_err(formation_configuration_failure)
    }) else {
        return Ok(None);
    };
    let Ok(settings) = resolve(local.inputs(), &environment, &Invocation::default()) else {
        return Ok(None);
    };
    let budget = if matches!(
        command,
        Command::Task(TaskCommand::Write(_))
            | Command::Run {
                action: azami_cli::RunSubcommand::Status { operator: true, .. }
                    | azami_cli::RunSubcommand::List(_)
            }
            | Command::Pane { .. }
    ) {
        settings.unary_deadline_ms.value
    } else {
        settings.non_replayable_unary_deadline_ms()
    };
    let notice_wait = if matches!(
        command,
        Command::Run {
            action: azami_cli::RunSubcommand::End { .. }
        }
    ) {
        azami_client::TEAM_CLOSE_NOTICE_WAIT
    } else {
        Duration::ZERO
    };
    started
        .checked_add(Duration::from_millis(budget.get()) + notice_wait)
        .map(Some)
        .ok_or(Failure::InvalidArguments)
}

fn formation_configuration_failure(error: impl std::fmt::Display) -> Failure {
    Failure::InvalidConfiguration {
        diagnostic: error.to_string(),
    }
}

async fn run_with_context(
    command: Command,
    json: bool,
    language: Language,
    language_option: Option<OsString>,
    worker_output: &mut worker_output::WorkerOutput,
) -> Result<(), Failure> {
    let mut binding = None;
    let mut command = match command {
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        Command::Member(azami_cli::member_current::MemberCommand::Move(args))
            if args.opens_fresh() =>
        {
            Command::Member(azami_cli::member_current::MemberCommand::Move(args))
        }
        #[cfg(any(unix, windows))]
        Command::Member(azami_cli::member_current::MemberCommand::Move(args))
            if args.moves_here() =>
        {
            return move_to_calling_window(args.into_here()?, &mut binding, json, language).await;
        }
        #[cfg(unix)]
        Command::Member(azami_cli::member_current::MemberCommand::Move(args)) => {
            return formation_entry::move_member(args.into_seat()?, &mut binding, json, language)
                .await;
        }
        other => other,
    };
    #[cfg(unix)]
    let mut report_input = None;
    #[cfg(unix)]
    if formation_entry::dispatch_team_mutation(&command, &mut binding, json, language).await? {
        return Ok(());
    }
    #[cfg(unix)]
    if Box::pin(formation_entry::dispatch_single_task(
        &mut command,
        &mut binding,
        &mut report_input,
        json,
        language,
    ))
    .await?
    {
        return Ok(());
    }
    command = match command {
        Command::Message(args) => return Box::pin(team_messages::run(args, json, language)).await,
        Command::Task(TaskCommand::List(args)) => {
            args.validate_continuation()?;
            return run_scoped_read(Some(args), None, json, language).await;
        }
        Command::Run {
            action:
                azami_cli::RunSubcommand::Status {
                    run,
                    operator: false,
                    ..
                },
        } => return run_scoped_read(None, run, json, language).await,
        command => command,
    };
    let wait = if let Command::Task(TaskCommand::Wait(args)) = &mut command {
        let deadline = azami_client::formation_entry::invocation_deadline()
            .expect("the Task wait deadline was selected at entry");
        #[cfg(unix)]
        let mut checkpoint = None;
        #[cfg(not(unix))]
        let checkpoint = None;
        #[cfg(unix)]
        let (reader, open) = {
            use azami_client::formation_entry::ReportWaitStart;
            let preparation = task_wait_step(
                deadline,
                observe_server_response(formation_entry::wait_reader(
                    args,
                    &mut binding,
                    None,
                    deadline,
                    &mut checkpoint,
                )),
                tokio::signal::ctrl_c(),
                "azami task wait --help".into(),
            )
            .await
            .map_err(|error| match error {
                Failure::TaskWaitTimeout { .. } if args.tasks.is_empty() => {
                    args.open_wait_timeout(None, json)
                }
                error if args.tasks.is_empty() && !matches!(error, Failure::OpenTaskWaitCursor) => {
                    args.open_wait_failure(error)
                }
                error => error,
            })?;
            match preparation {
                (actor, ReportWaitStart::Match(report)) => {
                    args.actor = actor;
                    let pending = open_wait_checkpoint::update(checkpoint, &report);
                    open_wait_checkpoint::check_stdout(&pending).map_err(Failure::OutputFailed)?;
                    let mut output = io::stdout().lock();
                    args.write_open_match(*report, &mut output, json, language)?;
                    return open_wait_checkpoint::finish(output, pending, language)
                        .map_err(Failure::OutputFailed);
                }
                (actor, ReportWaitStart::Reader(reader, open)) => {
                    args.actor = actor;
                    if args
                        .tasks
                        .iter()
                        .any(|task| azami_formation::ShortReference::parse(task).is_some())
                    {
                        args.tasks = reader.target_ids().to_vec();
                    }
                    (
                        TaskWaitReader {
                            reader: TaskWaitChannel::Prepared(reader),
                            binding: binding.clone().expect("verified binding"),
                        },
                        open,
                    )
                }
            }
        };
        #[cfg(not(unix))]
        let open = {
            let _ = args;
            None
        };
        Some(TaskWaitPreparation {
            deadline,
            #[cfg(unix)]
            reader,
            open,
            checkpoint,
        })
    } else {
        None
    };
    let actor = match &mut command {
        #[cfg(not(unix))]
        Command::Task(TaskCommand::Create(args)) => Some(&mut args.actor),
        Command::Task(TaskCommand::Reports(args)) => Some(&mut args.actor),
        Command::Task(TaskCommand::Wait(args)) => Some(&mut args.actor),
        #[cfg(not(unix))]
        Command::Task(TaskCommand::Write(args)) => Some(&mut args.actor),
        _ => None,
    };
    let mut selected = if let Some(actor) = actor {
        let resolution = if cfg!(unix) && wait.is_some() {
            Ok(())
        } else if let Some(wait) = &wait {
            let deadline = wait_preparation_deadline(wait.deadline)?;
            observe_server_response(azami_client::formation_entry::with_invocation_deadline(
                deadline,
                async {
                    tokio::time::timeout_at(deadline, resolve_member_selection(actor, &mut binding))
                        .await
                        .map_err(|_| Failure::MemberPreparationTimedOut {
                            deadline: deadline.into_std(),
                        })?
                },
            ))
            .await
        } else {
            resolve_member_selection(actor, &mut binding).await
        };
        let selected_actor = actor.clone();
        resolution.map_err(|error| match &command {
            Command::Task(TaskCommand::Write(args)) => args.selection_failure(error),
            _ => error,
        })?;
        Some(selected_actor)
    } else {
        None
    };
    match &mut command {
        Command::Run { action } => {
            action.validate_proposed_name()?;
            let member_seats: Option<Vec<azami_client::DiscoveredMemberSeat>> = None;
            #[cfg(windows)]
            if matches!(
                action,
                azami_cli::RunSubcommand::Start {
                    operator: false,
                    run: None,
                    ..
                }
            ) {
                return create_from_windows_launch(action, json, language).await;
            }
            #[cfg(unix)]
            let member_seats = if matches!(
                action,
                azami_cli::RunSubcommand::Start {
                    operator: false,
                    run: None,
                    ..
                }
            ) {
                let Some(seats) =
                    create_from_enrolled_pane(action, &mut binding, json, language).await?
                else {
                    return Ok(());
                };
                Some(seats)
            } else {
                member_seats
            };
            if let Some((team, operator)) = action.unconfirmed_target() {
                return inspect_unconfirmed_team(team, operator).await;
            }
            if let Some(mut actor) = action.member_actor() {
                if let Some(seats) = member_seats {
                    resolve_member_selection_from_seats(&mut actor, seats)?;
                } else if matches!(action, azami_cli::RunSubcommand::Rename { .. }) {
                    resolve_member_selection(&mut actor, &mut binding)
                        .await
                        .map_err(|error| {
                            if error.report().code == "member_selection_no_match" {
                                Failure::TeamRenameAuthorityLost {
                                    inspect: azami_cli::team_inspection_command(&actor.run, true),
                                }
                            } else {
                                error
                            }
                        })?;
                } else {
                    resolve_member_selection(&mut actor, &mut binding).await?;
                }
                action.set_member_actor(&actor);
                selected = Some(actor);
            }
        }
        Command::Task(TaskCommand::Cancel(args)) => {
            if let Some(mut actor) = args.member_actor() {
                resolve_member_selection(&mut actor, &mut binding).await?;
                args.set_member_actor(&actor);
                selected = Some(actor);
            } else if !args.has_run() {
                return Err(Failure::InvalidArguments);
            }
        }
        _ => {}
    }
    let inferred = match &mut command {
        #[cfg(not(unix))]
        Command::Task(TaskCommand::Write(args)) if args.task.is_empty() => {
            Some((&args.actor, &mut args.task))
        }
        Command::Task(TaskCommand::Reports(args)) if args.task.is_empty() => {
            Some((&args.actor, &mut args.task))
        }
        _ => None,
    };
    if let Some((actor, task)) = inferred {
        let client = configured_member_client(actor, &mut binding)
            .await
            .map_err(|error| error.for_member(actor))?;
        let status = client
            .read_run_status(azami_client::ReadRunStatusRequest {
                run_id: actor.run.clone(),
                ..Default::default()
            })
            .await
            .map_err(|error| Failure::MemberConnection(error).for_member(actor))?;
        *task = azami_cli::task_selection::held_task(&status, &actor.run, &actor.as_member)
            .map_err(|error| error.for_member(actor))?;
    }
    let operator_mode = !matches!(
        &command,
        Command::Run {
            action: azami_cli::RunSubcommand::List(_)
        }
    ) && selected.is_none()
        && matches!(
            &command,
            Command::Run { .. } | Command::Task(TaskCommand::Cancel(_))
        );
    let source_run = match &command {
        Command::Run {
            action: azami_cli::RunSubcommand::Start { run, .. },
        } => run.clone(),
        _ => None,
    };
    let mode = if selected.is_some() {
        Some("member")
    } else if operator_mode {
        Some("operator")
    } else {
        None
    };
    let mut output = CommandOutput::default();
    let result = run_command(
        command,
        &mut output,
        json,
        language,
        language_option,
        FormationDispatch {
            binding,
            #[cfg(unix)]
            report_input,
            wait,
        },
        worker_output,
    )
    .await;
    if let Some(mode) = mode {
        let classify = |error: Failure| {
            if let Some(actor) = &selected {
                error.for_member(actor)
            } else {
                error.for_operator()
            }
        };
        result.map_err(&classify)?;
        open_wait_checkpoint::check_stdout(&output.checkpoint).map_err(Failure::OutputFailed)?;
        let mut stdout = io::stdout().lock();
        return publish_selected_output(
            &mut stdout,
            &output,
            selected.as_ref(),
            mode,
            source_run.as_deref(),
            json,
        )
        .and_then(|()| {
            open_wait_checkpoint::finish(stdout, output.checkpoint.take(), language)
                .map_err(Failure::OutputFailed)
        })
        .map_err(|error| match &output.recorded {
            Some(recorded) => classify(recorded.output_failure(error)),
            None => error,
        });
    }
    result?;
    open_wait_checkpoint::check_stdout(&output.checkpoint).map_err(Failure::OutputFailed)?;
    let mut stdout = io::stdout().lock();
    stdout
        .write_all(&output.bytes)
        .map_err(Failure::OutputFailed)?;
    open_wait_checkpoint::finish(stdout, output.checkpoint, language).map_err(Failure::OutputFailed)
}

#[derive(Default)]
struct CommandOutput {
    bytes: Vec<u8>,
    recorded: Option<azami_cli::RecordedWrite>,
    checkpoint: open_wait_checkpoint::CheckpointUpdate,
}

fn publish_selected_output(
    mut stdout: impl Write,
    output: &CommandOutput,
    selected: Option<&MemberArgs>,
    mode: &str,
    source_run: Option<&str>,
    json: bool,
) -> Result<(), Failure> {
    let output = &output.bytes;
    if json {
        let _: serde_json::Value = serde_json::from_slice(output)
            .map_err(|_| Failure::OutputFailed(io::Error::other("invalid command output")))?;
        let end = output
            .iter()
            .rposition(|byte| *byte == b'}')
            .ok_or_else(|| Failure::OutputFailed(io::Error::other("invalid command output")))?;
        stdout
            .write_all(&output[..end])
            .map_err(Failure::OutputFailed)?;
        stdout
            .write_all(b",\"actor\":")
            .map_err(Failure::OutputFailed)?;
        let actor = selected.map_or_else(|| serde_json::json!({"mode":mode}), |actor| serde_json::json!({"mode":mode, "team_id":actor.run, "member_id":actor.as_member}));
        serde_json::to_writer(&mut stdout, &actor)
            .map_err(|error| Failure::OutputFailed(io::Error::other(error)))?;
        if let Some(source) = source_run {
            stdout
                .write_all(b",\"source_team_id\":")
                .map_err(Failure::OutputFailed)?;
            serde_json::to_writer(&mut stdout, &source)
                .map_err(|error| Failure::OutputFailed(io::Error::other(error)))?;
        }
        writeln!(stdout, "}}").map_err(Failure::OutputFailed)
    } else {
        if let Some(actor) = selected {
            writeln!(
                stdout,
                "Member: {} | Team: {}",
                actor.as_member.escape_debug(),
                actor.run.escape_debug()
            )
            .map_err(Failure::OutputFailed)?;
        } else {
            writeln!(stdout, "Operator").map_err(Failure::OutputFailed)?;
        }
        if let Some(source) = source_run {
            writeln!(stdout, "source_team_id: {}", source.escape_debug())
                .map_err(Failure::OutputFailed)?;
        }
        stdout.write_all(output).map_err(Failure::OutputFailed)
    }
}

#[cfg(unix)]
async fn move_to_calling_window(
    args: azami_cli::MoveHere,
    binding: &mut Option<MemberConnectionBinding>,
    json: bool,
    language: Language,
) -> Result<(), Failure> {
    if args.team.starts_with("run:") {
        use azami_cli::member_current::ReconnectFailure;

        let result = move_coordinator(&args, binding, json, language).await;
        let ordinary_member = matches!(&result, Err(Failure::MemberConnection(error))
            if error.code() == "run_actor_required");
        let no_recovery_record = args.reconcile
            && matches!(
                &result,
                Err(Failure::CoordinatorRecovery {
                    error: azami_cli::CoordinatorRecoveryFailure::Unknown,
                    ..
                })
            );
        if !ordinary_member && !no_recovery_record {
            return result;
        }
        return match reconnect_member(args, &mut io::stdout(), json, language).await {
            Err(Failure::Reconnect {
                error: ReconnectFailure::Unsupported | ReconnectFailure::NoPlacement,
                ..
            }) => result,
            recovered => recovered,
        };
    }
    reconnect_member(args, &mut io::stdout(), json, language).await
}

#[cfg(windows)]
async fn move_to_calling_window(
    args: azami_cli::MoveHere,
    binding: &mut Option<MemberConnectionBinding>,
    json: bool,
    language: Language,
) -> Result<(), Failure> {
    if !args.team.starts_with("run:") {
        return Err(Failure::InvalidArguments);
    }
    move_coordinator(&args, binding, json, language).await
}

#[cfg(unix)]
async fn reconnect_member(
    args: azami_cli::MoveHere,
    output: &mut impl std::io::Write,
    json: bool,
    language: Language,
) -> Result<(), Failure> {
    use azami_cli::member_current::ReconnectFailure as Reason;
    use azami_worker::reconnect::{self, CallError, Reply, Request};

    let request = Request {
        command: args.command_id,
        lookup: args.reconcile,
        team: (!args.team.is_empty()).then_some(args.team),
        member: args.member,
    };
    if !request.valid() {
        return Err(Failure::InvalidArguments);
    }
    let mut no_response = false;
    let result = match azami_worker::hook_receipts::socket_path() {
        Ok(path) => match reconnect::call(&path, &request).await {
            Ok(result) => result,
            Err(CallError::BeforeSend) => Reply::WorkerUnavailable,
            Err(CallError::NoResponse) => {
                no_response = true;
                Reply::CannotConfirm
            }
            Err(CallError::Uncertain) => Reply::CannotConfirm,
        },
        Err(_) => Reply::WorkerUnavailable,
    };
    let manual = || vec!["azami member move --help".into()];
    let move_command = format!(
        "azami member move {}",
        azami_cli::quote_shell_word(&request.member),
    );
    let command_for_team = |team: Option<&str>| {
        if let Some(team) = team {
            format!(
                "{move_command} --team {}",
                azami_cli::quote_shell_word(team)
            )
        } else {
            move_command.clone()
        }
    };
    let inspect = || {
        format!(
            "{} --command-id {}",
            command_for_team(request.team.as_deref()),
            azami_cli::quote_shell_word(&request.command),
        )
    };
    let retry = || {
        vec![if request.lookup {
            inspect()
        } else {
            command_for_team(request.team.as_deref())
        }]
    };
    let (error, next) = match result {
        Reply::Moved { team, member } => {
            let tasks = format!(
                "azami task list --team {}",
                azami_cli::quote_shell_word(&team)
            );
            let result = if json {
                azami_cli::write_json(
                    output,
                    &azami_cli::SuccessReport {
                        result: serde_json::json!({
                            "team_id": team, "member_id": member, "command_id": request.command,
                            "next_commands": [tasks],
                        }),
                    },
                )
            } else {
                writeln!(
                    output,
                    "{}
Member: {} | Team: {}
command_id: {}
{} {tasks}",
                    azami_cli::service_message(language, "member-reconnect-recorded"),
                    member.escape_debug(),
                    team.escape_debug(),
                    request.command,
                    azami_cli::service_message(language, "member-reconnect-list-tasks"),
                )
            };
            return result.map_err(|error| Failure::RecordedOutput {
                summary_key: "cli-service-member-reconnect-recorded",
                recorded_id: request.command.clone(),
                command_id: request.command.clone(),
                inspect: inspect(),
                error,
            });
        }
        Reply::WorkerUnavailable => (Reason::WorkerUnavailable, vec!["azami node show".into()]),
        Reply::Unsupported => (Reason::Unsupported, manual()),
        Reply::CallerUnverified => (Reason::CallerUnverified, retry()),
        Reply::DestinationPending => (Reason::DestinationPending, retry()),
        Reply::SourceAlive => (Reason::SourceAlive, retry()),
        Reply::SourceUnknown => (Reason::SourceUnknown, manual()),
        Reply::MissingHistory => (Reason::MissingHistory, manual()),
        Reply::DifferentTerminal => (Reason::DifferentTerminal, manual()),
        Reply::Ambiguous { teams } if teams.len() > 1 => (
            Reason::Ambiguous,
            teams
                .into_iter()
                .map(|team| command_for_team(Some(&team)))
                .collect(),
        ),
        Reply::NoPlacement | Reply::Ambiguous { .. } => (Reason::NoPlacement, manual()),
        Reply::CannotConfirm => (Reason::CannotConfirm, vec![inspect()]),
    };
    Err(Failure::Reconnect {
        error,
        no_response,
        command: request.command,
        next,
    })
}

struct FormationDispatch {
    binding: Option<MemberConnectionBinding>,
    #[cfg(unix)]
    report_input: Option<String>,
    wait: Option<TaskWaitPreparation>,
}

async fn run_command(
    command: Command,
    output: &mut CommandOutput,
    json: bool,
    language: Language,
    language_option: Option<OsString>,
    formation: FormationDispatch,
    worker_output: &mut worker_output::WorkerOutput,
) -> Result<(), Failure> {
    let CommandOutput {
        bytes: output,
        recorded,
        checkpoint,
    } = output;
    let FormationDispatch {
        mut binding,
        #[cfg(unix)]
        report_input,
        wait,
    } = formation;
    match command {
        Command::Message(_) | Command::Task(TaskCommand::List(_)) => Err(Failure::InvalidArguments),
        Command::Member(azami_cli::member_current::MemberCommand::Current(args)) => {
            write_member_contexts(
                args.team.as_deref(),
                Some(args.member.as_deref().unwrap_or("self")),
                args.operator,
                args.equivalent.as_deref(),
                &mut *output,
                json,
                language,
            )
            .await
        }
        Command::Member(azami_cli::member_current::MemberCommand::List(args)) => {
            write_member_contexts(
                args.team.as_deref(),
                None,
                args.operator,
                None,
                &mut *output,
                json,
                language,
            )
            .await
        }
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        Command::Member(azami_cli::member_current::MemberCommand::Move(args))
            if args.opens_fresh() =>
        {
            managed_claude::request_restart(
                args.into_restart()?,
                &mut binding,
                output,
                json,
                language,
            )
            .await
        }
        Command::Task(TaskCommand::Wait(args)) => {
            run_task_wait(
                args,
                json,
                language,
                output,
                checkpoint,
                binding,
                wait.expect("Task wait preparation"),
            )
            .await
        }
        Command::Member(_) => Err(Failure::InvalidArguments),
        Command::Setup { .. } => {
            unreachable!("setup shares its selected language with the final diagnostic")
        }
        Command::Skills { action } => azami_cli::skills::execute(action, json, language),
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        Command::Server {
            config,
            action: ServerCommand::Node { action },
        } => {
            code_enrollment::admin::run(config.as_deref(), action, json, language, &mut *output)
                .await
        }
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        Command::Server {
            config,
            action: action @ (ServerCommand::Stop | ServerCommand::Restart),
        } => {
            let action = if matches!(action, ServerCommand::Stop) {
                azami_server::ProcessAction::Stop
            } else {
                azami_server::ProcessAction::Restart
            };
            code_enrollment::admin::control_process(
                config.as_deref(),
                action,
                json,
                language,
                &mut *output,
            )
            .await
        }
        Command::Server { config, action } => {
            let (listen, bind_address) = match &action {
                ServerCommand::Start {
                    listen,
                    bind_address,
                }
                | ServerCommand::Show {
                    subject:
                        Some(ServerShowSubject::Config {
                            listen,
                            bind_address,
                        }),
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
            let load = if matches!(
                action,
                ServerCommand::Start { .. }
                    | ServerCommand::Show {
                        subject: Some(ServerShowSubject::Config { .. })
                    }
            ) {
                azami_server::Config::load_for_startup
            } else {
                azami_server::Config::load
            };
            let config = load(config.as_deref(), listen.clone(), bind_address)
                .map_err(|error| log_server_failure(error, None, None))?;
            let config_path = config.deployment_file();
            let configuration_command = server_retry_command(
                "azami server show config",
                config_path,
                listen.as_deref(),
                bind_address,
            );
            if matches!(
                action,
                ServerCommand::Show {
                    subject: Some(ServerShowSubject::Config { .. })
                }
            ) {
                azami_server::check_config(config)
                    .await
                    .map_err(|error| log_server_failure(error, None, configuration_command))?;
                return if json {
                    write_json(
                        output,
                        &SuccessReport {
                            result: serde_json::json!({"configuration": "valid"}),
                        },
                    )
                    .map_err(Failure::OutputFailed)
                } else {
                    writeln!(
                        output,
                        "{}",
                        azami_cli::service_message(language, "server-configuration-valid")
                    )
                    .map_err(Failure::OutputFailed)
                };
            }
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
            if matches!(action, ServerCommand::Show { subject: None }) {
                return match azami_server::check_ready(&config).await {
                    Ok(ReadinessStatus::Ready) if json => write_json(
                        &mut *output,
                        &SuccessReport {
                            result: serde_json::json!({"readiness": "ready"}),
                        },
                    )
                    .map_err(Failure::OutputFailed),
                    Ok(ReadinessStatus::Ready) => writeln!(
                        output,
                        "{}",
                        azami_cli::service_message(language, "readiness-ready")
                    )
                    .map_err(Failure::OutputFailed),
                    Ok(ReadinessStatus::Starting) => Err(Failure::ReadinessStarting {
                        retry_command: readiness_retry_command(config_path),
                    }),
                    Err(error) => Err(log_readiness_failure(
                        &error,
                        readiness_retry_command(config_path),
                    )),
                };
            }

            let check_command = readiness_retry_command(config_path);
            let config = server_copy::configure_server(config);
            build_identity::log("server");
            let hooks = azami_core::Hooks::default();
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            let served = azami_server::serve_with_process_control(config, &hooks).await;
            #[cfg(not(any(target_os = "linux", target_os = "macos")))]
            let served = azami_server::serve(config, &hooks)
                .await
                .map(|_| azami_server::ProcessAction::Stop);
            let finished = served.map_err(|error| {
                if let Some(failure) = error
                    .get_ref()
                    .and_then(|cause| cause.downcast_ref::<azami_server::ReaderRenewalFailure>())
                {
                    return Failure::LedgerReaderRenewal {
                        code: failure.code(),
                        stage: failure.stage.code(),
                        check_command,
                    };
                }
                log_server_failure(error, retry_command.clone(), configuration_command.clone())
            })?;
            match finished {
                #[cfg(any(target_os = "linux", target_os = "macos"))]
                azami_server::ProcessAction::Restart => {
                    use std::os::unix::process::CommandExt as _;
                    let error = std::env::current_exe().map_or_else(
                        |error| error,
                        |executable| {
                            std::process::Command::new(executable)
                                .args(std::env::args_os().skip(1))
                                .exec()
                        },
                    );
                    Err(log_server_failure(
                        error,
                        retry_command,
                        configuration_command,
                    ))
                }
                _ => Ok(()),
            }
        }
        Command::Config {
            action: ConfigCommand::Show,
        } => {
            #[cfg(unix)]
            let socket = azami_worker::hook_receipts::socket_path().ok();
            #[cfg(not(unix))]
            let socket: Option<PathBuf> = None;
            explain_config(json, language_option, socket.as_deref(), &mut *output)
        }
        Command::Plugin { action } => {
            setup::manage_plugin(action, PLUGINS, json, language, &mut *output).await
        }
        Command::Operator {
            action: OperatorCommand::Forget,
        } => manage_operator_credential(json, language, output),
        Command::Run {
            action:
                azami_cli::RunSubcommand::Status {
                    run,
                    as_member: Some(as_member),
                    ..
                },
        } => {
            let actor = MemberArgs {
                run: run.ok_or(Failure::InvalidArguments)?,
                as_member,
            };
            let client = configured_member_client(&actor, &mut binding).await?;
            write_member_status(&client, actor, &mut *output, json, language).await
        }
        Command::Run {
            action:
                azami_cli::RunSubcommand::Status {
                    run,
                    as_member: None,
                    ..
                },
        } => {
            let client = configured_operator_client()?;
            write_run_status(
                &client,
                run.ok_or(Failure::InvalidArguments)?,
                &mut *output,
                json,
                language,
            )
            .await
        }
        Command::Pane {
            action: azami_cli::PaneCommand::List { node, operator },
        } => write_target_contexts(node.as_deref(), operator, &mut *output, json, language).await,
        Command::Run {
            action: azami_cli::RunSubcommand::List(args),
        } => {
            if args.operator {
                let client = configured_operator_client().map_err(Failure::for_operator)?;
                azami_cli::team_directory::write(
                    &client,
                    args,
                    &mut *output,
                    json,
                    serde_json::json!({"mode":"operator"}),
                )
                .await
                .map_err(Failure::for_operator)
            } else {
                write_seated_team_list(args, &mut binding, &mut *output, json).await
            }
        }
        Command::Run { action } => {
            let client = if let Some(actor) = action.member_actor() {
                configured_member_client(&actor, &mut binding)
                    .await
                    .map_err(|error| {
                        if matches!(action, azami_cli::RunSubcommand::Rename { .. })
                            && matches!(
                                error.report().code,
                                "client_member_credential_rejected"
                                    | "team_ended"
                                    | "seat_binding_changed"
                            )
                        {
                            Failure::TeamRenameAuthorityLost {
                                inspect: azami_cli::team_inspection_command(&actor.run, true),
                            }
                        } else {
                            error
                        }
                    })?
            } else {
                configured_operator_client()
                    .map_err(|error| operator_create_origin(error, &action))?
            };
            *recorded = action
                .execute(&client, &mut *output, json, language)
                .await?;
            Ok(())
        }
        Command::Task(TaskCommand::Create(args)) => {
            let client = configured_member_client(&args.actor, &mut binding).await?;
            *recorded = Some(args.execute(&client, &mut *output, json, language).await?);
            Ok(())
        }
        #[cfg(unix)]
        Command::Task(TaskCommand::Write(args)) => {
            let actor = args.actor.clone();
            let configuration = MemberConfiguration::capture().await?;
            let settings = configuration.resolve()?;
            *recorded = Some(
                args.execute_with(
                    async |request| {
                        use std::time::Duration;

                        Client::submit_report_with_member(
                            request,
                            Duration::from_millis(
                                settings.non_replayable_unary_deadline_ms().get(),
                            ),
                            Duration::from_millis(settings.unary_deadline_ms.value.get()),
                            async || {
                                configured_member_connection(
                                    &actor,
                                    &configuration,
                                    &settings,
                                    &mut binding,
                                )
                                .await
                            },
                            |failure| match failure {
                                Failure::MemberConnection(error) => *error,
                                Failure::MemberPreparationTimedOut { .. } => {
                                    ClientError::DeadlineExceeded
                                }
                                _ => ClientError::MemberCredentialRejected,
                            },
                            Failure::MemberConnection,
                        )
                        .await
                    },
                    report_input.map_or_else(
                        || Box::new(io::stdin().lock()) as Box<dyn io::Read>,
                        |body| Box::new(io::Cursor::new(body)),
                    ),
                    &mut *output,
                    json,
                    language,
                )
                .await?,
            );
            Ok(())
        }
        #[cfg(not(unix))]
        Command::Task(TaskCommand::Write(_)) => Err(Failure::MemberConnection(
            ClientError::MemberCredentialRejected,
        )),
        Command::Task(TaskCommand::Close(_)) => Err(Failure::MemberConnection(
            ClientError::MemberCredentialRejected,
        )),
        Command::Task(TaskCommand::Cancel(args)) => {
            let client = if let Some(actor) = args.member_actor() {
                configured_member_client(&actor, &mut binding).await?
            } else {
                configured_operator_client()?
            };
            *recorded = Some(args.execute(&client, &mut *output, json, language).await?);
            Ok(())
        }
        Command::Task(TaskCommand::Reports(args)) => {
            let client = configured_member_client(&args.actor, &mut binding).await?;
            args.execute(&client, &mut *output, json, language).await
        }
        Command::Node { action } => {
            run_node(action, json, language, &mut *output, worker_output).await
        }
        Command::Worker { action } => {
            let (config, action) = match action {
                WorkerCommand::Start { config } => (config, WorkerAction::Start),
                WorkerCommand::Stop => (None, WorkerAction::Stop),
                WorkerCommand::Restart => (None, WorkerAction::Restart),
            };
            run_worker(
                config.as_deref(),
                action,
                json,
                language,
                worker_output,
                #[cfg(windows)]
                None,
            )
            .await
        }
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        Command::Agent {
            action:
                azami_cli::AgentCommand::Create {
                    runtime: azami_cli::ManagedAgentRuntime::Claude,
                    team,
                    member: _,
                    arguments,
                },
        } => {
            if json || team.is_some() || !arguments.is_empty() {
                return Err(Failure::InvalidArguments);
            }
            managed_claude::run()
                .await
                .map_err(|error| Failure::AgentLaunch {
                    diagnostic: error.to_string(),
                })
        }
        #[cfg(any(target_os = "macos", target_os = "linux", windows))]
        Command::Agent {
            action:
                azami_cli::AgentCommand::Create {
                    runtime: azami_cli::ManagedAgentRuntime::Codex,
                    team,
                    member,
                    arguments,
                },
        } => {
            #[cfg(all(
                feature = "bundled-herdr",
                any(target_os = "macos", target_os = "linux")
            ))]
            let terminal = if json {
                None
            } else {
                composition::terminal_pane().await
            };
            #[cfg(all(
                not(feature = "bundled-herdr"),
                any(target_os = "macos", target_os = "linux")
            ))]
            let terminal = None;
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            if !json && team.is_none() && (!arguments.is_empty() || terminal.is_some()) {
                return managed_codex::run(arguments, language, terminal)
                    .await
                    .map_err(|error| Failure::AgentLaunch {
                        diagnostic: error.to_string(),
                    });
            }
            if !arguments.is_empty() {
                return Err(Failure::InvalidArguments);
            }
            let selection = azami_client::formation_entry::FormationEntryActor {
                team_id: team.unwrap_or_default(),
                member_id: member.unwrap_or_default(),
                ..Default::default()
            };
            if json && !selection.team_id.is_empty() {
                return Err(Failure::InvalidArguments);
            }
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            let target = terminal.map(|(_, target)| target);
            #[cfg(all(windows, feature = "bundled-herdr"))]
            let target = composition::registered_terminal()
                .map_err(worker_config_failure)?
                .and_then(|_| std::env::var("HERDR_PANE_ID").ok())
                .filter(|id| !id.is_empty())
                .map(azami_plugin::TargetId);
            #[cfg(all(windows, not(feature = "bundled-herdr")))]
            let target = None;
            owned_codex::run(json, language, selection, target)
                .await
                .map_err(|error| Failure::AgentLaunch {
                    diagnostic: error.to_string(),
                })
        }
        Command::Help { .. } => Err(Failure::InvalidArguments),
        Command::Hooks {
            action: azami_cli::HooksCommand::Install { agent },
        } => {
            let result = install_hooks(agent)?;
            if json {
                result.write(&mut *output, true, language)
            } else {
                result
                    .write_install_status(&mut *output, language)
                    .and_then(|()| result.write(io::stderr().lock(), false, language))
            }
            .map_err(Failure::OutputFailed)
        }
        Command::Hooks {
            action: azami_cli::HooksCommand::Uninstall,
        } => {
            #[cfg(unix)]
            let socket = azami_worker::hook_receipts::socket_path().ok();
            #[cfg(not(unix))]
            let socket: Option<PathBuf> = None;
            write_hook_settings_result(
                azami_cli::uninstall_agent_hooks(socket.as_deref())?,
                json,
                language,
            )
        }
        Command::HookReceipt => Ok(()),
    }
}

fn install_hooks(agent: Option<azami_cli::skills::Agent>) -> Result<HookSettingsResult, Failure> {
    #[cfg(unix)]
    let socket = Some(validated_receipt_socket_path(Failure::HookInstallFailed)?);
    #[cfg(not(unix))]
    let socket: Option<PathBuf> = None;
    match agent {
        Some(agent) => azami_cli::install_agent_hooks_for(agent, socket.as_deref()),
        None => azami_cli::install_agent_hooks(socket.as_deref()),
    }
}

async fn run_scoped_read(
    inbox: Option<azami_cli::InboxArgs>,
    team: Option<String>,
    json: bool,
    language: Language,
) -> Result<(), Failure> {
    let team = inbox
        .as_ref()
        .map(|args| args.actor.run.as_str())
        .filter(|id| !id.is_empty())
        .or(team.as_deref());
    let mut binding = None;
    #[cfg(windows)]
    if inbox.is_none()
        && let Some(team) = team
    {
        let summary = read_enrolled_team_summary(team, &mut binding).await?;
        return write_enrolled_team_summary(summary, io::stdout(), json);
    }
    #[cfg(unix)]
    let prepared = formation_entry::contexts(
        team,
        inbox
            .as_ref()
            .map_or(azami_client::formation_entry::Intent::TeamShow, |args| {
                azami_client::formation_entry::Intent::TaskList {
                    cursor: args.cursor(),
                    open_only: !args.all,
                }
            }),
        &mut binding,
    )
    .await;
    #[cfg(unix)]
    if inbox.is_none()
        && let Some(team) = team
        && matches!(
            &prepared,
            Err(Failure::MemberConnection(client)) if client.code() == "member_pane_unseated"
        )
    {
        let summary = read_enrolled_team_summary(team, &mut binding).await?;
        return write_enrolled_team_summary(summary, io::stdout(), json);
    }
    #[cfg(unix)]
    if let Some(prepared) = prepared.map_err(|error| match (&inbox, error) {
        (Some(args), Failure::MemberConnection(error))
            if error.code() == "invalid_task_list_cursor" =>
        {
            Failure::InvalidTaskListCursor {
                restart: args.start_command(),
            }
        }
        (None, Failure::MemberConnection(error)) if error.code() == "member_pane_unseated" => {
            no_read_seat(OperatorRead::TeamShow)
        }
        (
            None,
            error @ Failure::MemberSelection(azami_cli::member_selection::SelectionError::NoMatch),
        ) if team.is_some() => error,
        (None, error) => error.for_operator_read(OperatorRead::TeamShow),
        (_, error) => error,
    })? {
        return formation_entry::write_prepared_scoped_read(
            prepared,
            inbox.as_ref(),
            json,
            language,
        );
    }
    let mut seats = configured_member_seats_with_binding(&mut binding)
        .await
        .map_err(|error| {
            if inbox.is_none() {
                error.for_operator_read(OperatorRead::TeamShow)
            } else {
                error
            }
        })?;
    if seats.is_empty() && inbox.is_none() {
        return Err(no_read_seat(OperatorRead::TeamShow));
    }
    select_team_seats(&mut seats, team)?;
    if team.is_none() && inbox.is_none() && seats.len() > 1 {
        let mut candidates: Vec<_> = seats.iter().map(|seat| seat.run_id.clone()).collect();
        candidates.sort();
        candidates.dedup();
        return Err(Failure::PositionalTeamAmbiguous {
            candidates: format_candidates(&candidates),
            help: "azami team show --help",
        });
    }
    seats.sort_by(|a, b| (&a.run_id, &a.member_id).cmp(&(&b.run_id, &b.member_id)));
    if seats.is_empty() {
        return Err(Failure::MemberSelection(
            azami_cli::member_selection::SelectionError::NoMatch,
        ));
    }
    let mut values = Vec::new();
    let mut terminal = Vec::new();
    for seat in seats {
        let actor = MemberArgs {
            run: seat.run_id,
            as_member: seat.member_id,
        };
        let client = configured_member_client(&actor, &mut binding)
            .await
            .map_err(|error| error.for_member(&actor))?;
        let mut bytes = Vec::new();
        if let Some(args) = &inbox {
            let mut args = args.clone();
            args.actor = actor.clone();
            args.execute(&client, &mut bytes, json, language)
                .await
                .map_err(|error| error.for_member(&actor))?;
        } else {
            write_member_status(&client, actor.clone(), &mut bytes, json, language)
                .await
                .map_err(|error| error.for_member(&actor))?;
        }
        append_scoped_context(&actor, bytes, json, &mut values, &mut terminal)?;
    }
    if json {
        serde_json::to_writer(
            io::stdout().lock(),
            &serde_json::json!({"result":{"contexts":values}}),
        )
        .map_err(|error| Failure::OutputFailed(io::Error::other(error)))
    } else {
        io::stdout()
            .lock()
            .write_all(&terminal)
            .map_err(Failure::OutputFailed)
    }
}

fn append_scoped_context(
    actor: &MemberArgs,
    body: Vec<u8>,
    json: bool,
    values: &mut Vec<serde_json::Value>,
    terminal: &mut Vec<u8>,
) -> Result<(), Failure> {
    if json {
        let mut value: serde_json::Value = serde_json::from_slice(&body)
            .map_err(|error| Failure::OutputFailed(io::Error::other(error)))?;
        value["actor"] =
            serde_json::json!({"mode":"member","team_id":actor.run,"member_id":actor.as_member});
        values.push(value);
    } else {
        writeln!(
            terminal,
            "Member: {} | Team: {}",
            actor.as_member.escape_debug(),
            actor.run.escape_debug()
        )
        .map_err(Failure::OutputFailed)?;
        terminal.extend(body);
    }
    Ok(())
}

async fn write_member_contexts(
    team: Option<&str>,
    target: Option<&str>,
    operator: bool,
    equivalent: Option<&str>,
    output: &mut dyn io::Write,
    json: bool,
    language: Language,
) -> Result<(), Failure> {
    let mut binding = None;
    let message_recipients_only = !operator && team.is_some() && target.is_none();
    let operator_read = match target {
        Some("self") => None,
        Some(_) => Some(OperatorRead::MemberShow),
        None => Some(OperatorRead::MemberList),
    };
    let classify_read = |error: Failure| match (operator_read, error) {
        (read, Failure::MemberConnection(error)) if error.code() == "member_pane_unseated" => {
            let no_match =
                Failure::MemberSelection(azami_cli::member_selection::SelectionError::NoMatch);
            read.map_or(no_match, no_read_seat)
        }
        (
            _,
            error @ Failure::MemberSelection(azami_cli::member_selection::SelectionError::NoMatch),
        ) if team.is_some() => error,
        (Some(read), error) => error.for_operator_read(read),
        (None, error) => error,
    };
    #[cfg(unix)]
    let prepared = if operator {
        Ok(None)
    } else {
        formation_entry::contexts(
            team,
            if target.is_none() {
                azami_client::formation_entry::Intent::MemberList
            } else {
                azami_client::formation_entry::Intent::MemberShow
            },
            &mut binding,
        )
        .await
    };
    #[cfg(unix)]
    if let Some(team) = team
        && target != Some("self")
        && equivalent != Some("self")
        && matches!(
            &prepared,
            Err(Failure::MemberConnection(client)) if client.code() == "member_pane_unseated"
        )
    {
        let mut summary = read_enrolled_team_summary(team, &mut binding).await?;
        summary.roles.retain(|role| role.member_id.is_some());
        let select = |selector: &str| {
            if selector == "coordinator" {
                summary
                    .roles
                    .iter()
                    .find(|role| role.coordinator)
                    .and_then(|role| role.member_id.as_deref())
            } else {
                azami_formation::select_member(
                    selector,
                    summary.roles.iter().filter_map(|role| {
                        let member = role.member_id.as_deref()?;
                        Some((member, role.role_id.as_str(), member))
                    }),
                )
            }
        };
        if let Some(target) = target {
            let member = select(target).ok_or(Failure::MemberSelection(
                azami_cli::member_selection::SelectionError::NoMatch,
            ))?;
            if equivalent.is_some_and(|other| select(other) != Some(member)) {
                return Err(Failure::ConflictingTarget {
                    flag: "--member",
                    help: "azami member show --help".into(),
                });
            }
            let member = member.to_owned();
            summary
                .roles
                .retain(|role| role.member_id.as_deref() == Some(member.as_str()));
        }
        return write_enrolled_team_summary(summary, output, json);
    }
    #[cfg(unix)]
    let mut prepared = prepared.map_err(classify_read)?;
    if !operator && target.is_none() {
        #[cfg(unix)]
        if prepared.is_none() {
            return Err(formation_entry::incompatible());
        }
        #[cfg(not(unix))]
        return Err(classify_read(unsupported_seated_list()));
    }
    let contexts = if operator {
        vec![MemberArgs {
            run: team.ok_or(Failure::InvalidArguments)?.into(),
            as_member: String::new(),
        }]
    } else {
        #[cfg(unix)]
        let mut seats = if let Some(prepared) = &prepared {
            prepared
                .actors
                .iter()
                .map(|actor| azami_client::DiscoveredMemberSeat {
                    run_id: actor.run.clone(),
                    member_id: actor.as_member.clone(),
                    ..Default::default()
                })
                .collect()
        } else {
            configured_member_seats_with_binding(&mut binding)
                .await
                .map_err(classify_read)?
        };
        #[cfg(not(unix))]
        let mut seats = configured_member_seats_with_binding(&mut binding)
            .await
            .map_err(classify_read)?;
        if seats.is_empty()
            && let Some(read) = operator_read
        {
            return Err(no_read_seat(read));
        }
        #[cfg(unix)]
        if prepared.is_none() {
            select_team_seats(&mut seats, team)?;
        }
        #[cfg(not(unix))]
        select_team_seats(&mut seats, team)?;
        if team.is_none() && target != Some("self") && seats.len() > 1 {
            let mut candidates: Vec<_> = seats.iter().map(|seat| seat.run_id.clone()).collect();
            candidates.sort();
            candidates.dedup();
            return Err(Failure::ReadSeatAmbiguous {
                candidates: format_candidates(&candidates),
            });
        }
        seats.sort_by(|a, b| (&a.run_id, &a.member_id).cmp(&(&b.run_id, &b.member_id)));
        if seats.is_empty() {
            if team.is_none() && target == Some("self") {
                return azami_cli::member_current::write_current(seats, output, json, language);
            }
            return Err(Failure::MemberSelection(
                azami_cli::member_selection::SelectionError::NoMatch,
            ));
        }
        seats
            .into_iter()
            .map(|seat| MemberArgs {
                run: seat.run_id,
                as_member: seat.member_id,
            })
            .collect()
    };
    let mut values = Vec::new();
    let mut terminal = Vec::new();
    #[cfg(unix)]
    let mut statuses = match prepared.as_mut().map(|prepared| &mut prepared.views) {
        Some(formation_entry::ContextViews::Status(statuses)) => {
            std::mem::take(statuses).into_iter()
        }
        Some(_) => return Err(formation_entry::incompatible()),
        None => Vec::new().into_iter(),
    };
    for actor in contexts {
        let classify = |error: Failure| {
            if operator {
                error.for_operator()
            } else {
                error.for_member(&actor)
            }
        };
        #[cfg(unix)]
        let current = statuses
            .next()
            .zip(prepared.as_ref().map(|view| view.origin.clone()));
        #[cfg(not(unix))]
        let current = None;
        let (status, origin) = if let Some(current) = current {
            current
        } else {
            let client = if operator {
                configured_operator_client()
            } else {
                configured_member_client(&actor, &mut binding).await
            }
            .map_err(classify)?;
            let team_name = operator
                .then(|| azami_cli::TeamName::parse(&actor.run).ok())
                .flatten()
                .map(Into::into);
            let status = client
                .read_run_status(azami_client::ReadRunStatusRequest {
                    run_id: if team_name.is_some() {
                        String::new()
                    } else {
                        actor.run.clone()
                    },
                    team_name,
                    message_recipients_only,
                    ..Default::default()
                })
                .await
                .map_err(|error| {
                    classify(if error.code() == "team_name_not_found" {
                        Failure::TeamNameNotFound { operator }
                    } else {
                        Failure::MemberConnection(error)
                    })
                })?;
            (status, client.origin().to_string())
        };
        if status.run_id != actor.run
            && !(operator && status.team_name.as_deref() == Some(actor.run.as_str()))
        {
            return Err(classify(Failure::MemberConnection(
                ClientError::ProtocolIncompatible,
            )));
        }
        if message_recipients_only {
            let ids = &status.message_recipients.member_ids;
            let recipients = &status.message_recipients.recipients;
            if json {
                let mut value = serde_json::json!({
                    "team_id": actor.run,
                    "message_recipient_ids": ids,
                });
                if !recipients.is_empty() {
                    value["message_recipients"] = serde_json::json!(
                        recipients
                            .iter()
                            .map(|row| serde_json::json!({
                                "member_id": row.member_id,
                                "role_id": row.role_id,
                                "window_label": row.window_label,
                            }))
                            .collect::<Vec<_>>()
                    );
                }
                values.push(value);
            } else {
                writeln!(
                    terminal,
                    "{} | {}",
                    azami_cli::team_messages::render(
                        language,
                        "cli-member-message-recipients",
                        &[]
                    ),
                    actor.run.escape_debug()
                )
                .map_err(Failure::OutputFailed)?;
                if recipients.is_empty() {
                    for id in ids {
                        writeln!(terminal, "{}", id.escape_debug())
                            .map_err(Failure::OutputFailed)?;
                    }
                }
                for row in recipients {
                    write!(
                        terminal,
                        "{} | {}",
                        row.member_id.escape_debug(),
                        row.role_id.escape_debug()
                    )
                    .map_err(Failure::OutputFailed)?;
                    if let Some(label) = &row.window_label {
                        write!(terminal, " | {}", label.escape_debug())
                            .map_err(Failure::OutputFailed)?;
                    }
                    writeln!(terminal).map_err(Failure::OutputFailed)?;
                }
            }
            continue;
        }
        let own = (!operator).then_some(actor.as_member.as_str());
        let overview =
            azami_cli::member_current::select_overview(&status, own, target).map_err(classify)?;
        if let Some(other) = equivalent {
            let other = azami_cli::member_current::select_overview(&status, own, Some(other))
                .map_err(classify)?;
            if overview
                .members
                .iter()
                .map(|row| &row.member_id)
                .ne(other.members.iter().map(|row| &row.member_id))
            {
                return Err(classify(Failure::ConflictingTarget {
                    flag: "--member",
                    help: "azami member show --help".into(),
                }));
            }
        }
        let mut bytes = Vec::new();
        azami_cli::member_current::write_overview(
            &overview, &actor.run, own, &origin, &mut bytes, json, language,
        )?;
        if json {
            values.push(
                serde_json::from_slice::<serde_json::Value>(&bytes)
                    .map_err(|error| Failure::OutputFailed(io::Error::other(error)))?,
            );
        } else {
            terminal.extend(bytes);
        }
    }
    if json {
        serde_json::to_writer(output, &serde_json::json!({"result":{"contexts":values}}))
            .map_err(|error| Failure::OutputFailed(io::Error::other(error)))
    } else {
        output.write_all(&terminal).map_err(Failure::OutputFailed)
    }
}

async fn write_target_contexts(
    node: Option<&str>,
    operator: bool,
    output: &mut dyn io::Write,
    json: bool,
    language: Language,
) -> Result<(), Failure> {
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    if !operator && let Some(caller) = owned_mcp::native_caller().await {
        let (target, session, _) = &caller;
        let configuration = LocalWorkerConfiguration::load()?;
        let settings = configuration.resolve()?;
        let origin = settings
            .server_url
            .as_ref()
            .ok_or(Failure::WorkerEnrollmentMissing)?;
        let worker = enrolled_worker_client(
            origin.value.as_str(),
            settings.unary_deadline_ms.value.get(),
        )?;
        let source = azami_cli::enrolled_create_source((target, session), &())?;
        let view = azami_cli::read_enrolled_panes(&worker, &source)
            .await
            .map_err(Failure::MemberConnection)?;
        if owned_mcp::native_caller().await.as_ref() != Some(&caller) {
            return Err(Failure::MemberConnection(ClientError::MemberBinding(
                MemberBindingFailure::BindingChanged,
            )));
        }
        let targets = view.panes.iter().filter(|pane| {
            pane.freshness == azami_client::ObservationFreshness::Current
                && pane.binding_revision.as_deref().is_some_and(|revision| !revision.is_empty())
                && pane.seating_issue.as_option().is_none()
                && node.is_none_or(|node| pane.node_id == node)
                && pane.pane.target_kind == azami_client::ObservedTargetKind::NativeTerminal
        }).map(|pane| {
            let is_self = &pane.pane.pane_id == target
                && &pane.pane.session.session_id == session;
            serde_json::json!({"target_id":pane.pane.pane_id, "is_self":is_self, "label":pane.pane.label})
        }).collect::<Vec<_>>();
        if json {
            return serde_json::to_writer(
                output,
                &serde_json::json!({"result":{"targets":targets}}),
            )
            .map_err(|error| Failure::OutputFailed(io::Error::other(error)));
        }
        for row in targets {
            write_target_line(
                output,
                row["target_id"].as_str().unwrap_or_default(),
                row["label"].as_str(),
                row["is_self"] == true,
            )?;
        }
        return Ok(());
    }
    let mut bytes = Vec::new();
    write_pane_contexts(node, operator, &mut bytes, true, language).await?;
    let inventory = serde_json::from_slice(&bytes)
        .map_err(|error| Failure::OutputFailed(io::Error::other(error)))?;
    write_eligible_target_inventory(inventory, output, json)
}

fn write_eligible_target_inventory(
    mut inventory: serde_json::Value,
    output: &mut dyn io::Write,
    json: bool,
) -> Result<(), Failure> {
    let result = &mut inventory["result"];
    if let Some(contexts) = result
        .get_mut("contexts")
        .and_then(serde_json::Value::as_array_mut)
    {
        for context in contexts {
            relabel_target_inventory(&mut context["result"], output, json)?;
        }
    } else {
        relabel_target_inventory(result, output, json)?;
    }
    if json {
        serde_json::to_writer(output, &inventory)
            .map_err(|error| Failure::OutputFailed(io::Error::other(error)))?;
    }
    Ok(())
}

fn relabel_target_inventory(
    result: &mut serde_json::Value,
    output: &mut dyn io::Write,
    json: bool,
) -> Result<(), Failure> {
    let mut panes = result["panes"].take();
    result
        .as_object_mut()
        .ok_or(Failure::InvalidArguments)?
        .remove("panes");
    let targets = panes.as_array_mut().ok_or(Failure::InvalidArguments)?;
    targets.retain(|pane| {
        pane["freshness"] == "current"
            && (pane["seating"]["status"] == "ready"
                // The Server can issue a seating revision for a verified
                // empty window, before any conversation is running in it.
                || pane["binding_revision"]
                    .as_str()
                    .is_some_and(|revision| !revision.is_empty()))
    });
    for pane in targets {
        let id = pane["pane_id"].take();
        pane.as_object_mut()
            .ok_or(Failure::InvalidArguments)?
            .remove("pane_id");
        if !json {
            write_target_line(
                output,
                id.as_str().unwrap_or_default(),
                pane["label"].as_str(),
                false,
            )?;
        }
        pane["target_id"] = id;
    }
    result["targets"] = panes;
    Ok(())
}

fn write_target_line(
    output: &mut dyn io::Write,
    id: &str,
    label: Option<&str>,
    is_self: bool,
) -> Result<(), Failure> {
    write!(output, "{}", id.escape_debug()).map_err(Failure::OutputFailed)?;
    if let Some(label) = label.filter(|label| !label.is_empty()) {
        write!(output, "\t{}", label.escape_debug()).map_err(Failure::OutputFailed)?;
    }
    if is_self {
        write!(output, " (current launch)").map_err(Failure::OutputFailed)?;
    }
    writeln!(output).map_err(Failure::OutputFailed)
}

#[cfg(test)]
#[test]
fn target_inventory_filters_ineligible_operator_and_member_panes() {
    use serde_json::json;

    let operator = json!({"actor":{"mode":"operator"},"result":{"panes":[
        {"pane_id":"eligible","label":"ready window","freshness":"current","binding_revision":"revision","seating":{"status":"ready"}},
        {"pane_id":"empty","freshness":"current","binding_revision":"empty-window-revision","seating":{"status":"unknown"}},
        {"pane_id":"expired","freshness":"stale","binding_revision":null,"seating":{"status":"stale"}},
        {"pane_id":"no-revision","freshness":"current","binding_revision":null,"seating":{"status":"unknown"}}
    ]}});
    let member = json!({"result":{"contexts":[{"actor":{"mode":"member"},"result":{"panes":[
        {"pane_id":"eligible","label":"ready window","freshness":"current","eligible":true,"seating":{"status":"ready"}},
        {"pane_id":"expired","freshness":"stale","eligible":false,"seating":{"status":"stale"}},
        {"pane_id":"occupied","freshness":"current","eligible":false,"seating":{"status":"unknown"}}
    ]}}]}});
    for (input, path, expected_ids, expected_output) in [
        (
            operator,
            "/result/targets",
            &["eligible", "empty"][..],
            "eligible\tready window\nempty\n",
        ),
        (
            member,
            "/result/contexts/0/result/targets",
            &["eligible"][..],
            "eligible\tready window\n",
        ),
    ] {
        let mut output = Vec::new();
        write_eligible_target_inventory(input.clone(), &mut output, false).unwrap();
        assert_eq!(output, expected_output.as_bytes());
        output.clear();
        write_eligible_target_inventory(input, &mut output, true).unwrap();
        let value: serde_json::Value = serde_json::from_slice(&output).unwrap();
        let targets = value.pointer(path).unwrap().as_array().unwrap();
        assert_eq!(
            targets
                .iter()
                .map(|target| target["target_id"].as_str().unwrap())
                .collect::<Vec<_>>(),
            expected_ids
        );
        assert!(targets.iter().all(|target| target.get("pane_id").is_none()));
    }
}

/// Buffer every authorized context before exposing any inventory.
async fn write_pane_contexts(
    node: Option<&str>,
    operator: bool,
    output: &mut dyn io::Write,
    json: bool,
    language: Language,
) -> Result<(), Failure> {
    let mut terminal = Vec::new();
    if operator {
        let client = configured_operator_client().map_err(|error| Failure::SelectedActor {
            mode: "operator",
            error: Box::new(error),
        })?;
        let mut bytes = Vec::new();
        azami_cli::list_panes(&client, &mut bytes, node, json, language)
            .await
            .map_err(|error| Failure::SelectedActor {
                mode: "operator",
                error: Box::new(error),
            })?;
        if json {
            let mut value: serde_json::Value = serde_json::from_slice(&bytes)
                .map_err(|error| Failure::OutputFailed(io::Error::other(error)))?;
            value["actor"] = serde_json::json!({"mode":"operator"});
            return serde_json::to_writer(output, &value)
                .map_err(|error| Failure::OutputFailed(io::Error::other(error)));
        }
        writeln!(terminal, "Operator").map_err(Failure::OutputFailed)?;
        terminal.extend(bytes);
    } else {
        #[cfg(not(windows))]
        let classify = |error| Failure::SelectedActor {
            mode: "member",
            error: Box::new(seated_list_failure(error, OperatorRead::PaneList)),
        };
        #[cfg(unix)]
        {
            let mut contexts = Vec::new();
            let mut binding = None;
            let prepared = formation_entry::contexts(
                None,
                azami_client::formation_entry::Intent::PaneList,
                &mut binding,
            )
            .await;
            if matches!(
                &prepared,
                Err(Failure::MemberConnection(client)) if client.code() == "member_pane_unseated"
            ) {
                return write_enrolled_panes(&mut binding, output, node, json, language).await;
            }
            let prepared = prepared
                .map_err(classify)?
                .ok_or_else(|| classify(formation_entry::incompatible()))?;
            let formation_entry::ContextViews::Panes(view) = prepared.views else {
                return Err(classify(formation_entry::incompatible()));
            };
            for actor in prepared.actors {
                let mut bytes = Vec::new();
                azami_cli::write_member_panes(&view, &mut bytes, node, json, language)
                    .map_err(|error| error.for_member(&actor))?;
                append_scoped_context(&actor, bytes, json, &mut contexts, &mut terminal)?;
            }
            if json {
                return serde_json::to_writer(
                    output,
                    &serde_json::json!({"result":{"contexts":contexts}}),
                )
                .map_err(|error| Failure::OutputFailed(io::Error::other(error)));
            }
        }
        #[cfg(windows)]
        return write_enrolled_panes(&mut None, output, node, json, language).await;
        #[cfg(not(any(unix, windows)))]
        return Err(classify(unsupported_seated_list()));
    }
    output.write_all(&terminal).map_err(Failure::OutputFailed)
}

#[cfg(any(unix, windows))]
async fn write_enrolled_panes(
    binding: &mut Option<MemberConnectionBinding>,
    output: &mut dyn io::Write,
    node: Option<&str>,
    json: bool,
    language: Language,
) -> Result<(), Failure> {
    let view = read_enrolled_view(
        azami_client::ReadPickerViewRequest {
            enrolled_current_panes: true,
            ..Default::default()
        },
        binding,
    )
    .await?;
    let view = azami_client::ListMemberPanesResponse {
        panes: view
            .panes
            .into_iter()
            .map(|pane| azami_client::MemberPane {
                node_id: pane.node_id,
                pane_id: pane.pane.pane_id.clone(),
                label: pane.pane.label.clone(),
                freshness: pane.freshness,
                eligible: pane.binding_revision.is_some() && !pane.seating_issue.is_set(),
                seating_issue: pane.seating_issue,
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    };
    azami_cli::write_member_panes(&view, output, node, json, language)
}

#[cfg(unix)]
async fn write_seated_team_list(
    args: azami_cli::team_directory::ListArgs,
    binding: &mut Option<MemberConnectionBinding>,
    output: &mut dyn io::Write,
    json: bool,
) -> Result<(), Failure> {
    let request = args.request();
    let prepared = formation_entry::contexts(
        None,
        azami_client::formation_entry::Intent::TeamList(&request),
        binding,
    )
    .await;
    if matches!(
        &prepared,
        Err(Failure::MemberConnection(client)) if client.code() == "member_pane_unseated"
    ) {
        let mut view = read_enrolled_view(
            azami_client::ReadPickerViewRequest {
                enrolled_team_directory: Some(request).into(),
                ..Default::default()
            },
            binding,
        )
        .await
        .map_err(|error| team_directory_failure(error, &args))?;
        let directory = view
            .enrolled_team_directory
            .take()
            .ok_or_else(formation_entry::incompatible)?;
        return azami_cli::team_directory::render(
            directory,
            output,
            json,
            serde_json::json!({"mode": "enrolled_node"}),
        );
    }
    let prepared = prepared
        .map_err(|error| team_directory_failure(error, &args))?
        .ok_or_else(formation_entry::incompatible)?;
    let formation_entry::ContextViews::Teams(directory) = prepared.views else {
        return Err(formation_entry::incompatible());
    };
    let contexts = prepared
        .actors
        .iter()
        .map(|actor| serde_json::json!({"team_id":actor.run,"member_id":actor.as_member}))
        .collect::<Vec<_>>();
    azami_cli::team_directory::render(
        directory,
        output,
        json,
        serde_json::json!({"mode":"member","contexts":contexts}),
    )
}

#[cfg(unix)]
async fn move_coordinator(
    args: &azami_cli::MoveHere,
    binding: &mut Option<MemberConnectionBinding>,
    json: bool,
    language: Language,
) -> Result<(), Failure> {
    let configuration = MemberConfiguration::capture().await?;
    let settings = configuration.resolve()?;
    let (_, caller) = configured_member_binding(&configuration, &settings, binding).await?;
    let client = enrolled_worker_client(
        &caller.origin,
        settings.non_replayable_unary_deadline_ms().get(),
    )?;
    move_enrolled_coordinator(
        &client,
        args,
        caller.pane.0,
        caller.session.0,
        json,
        language,
    )
    .await
}

#[cfg(windows)]
async fn move_coordinator(
    args: &azami_cli::MoveHere,
    _: &mut Option<MemberConnectionBinding>,
    json: bool,
    language: Language,
) -> Result<(), Failure> {
    let (pane, session, _) = owned_mcp::native_caller()
        .await
        .ok_or(Failure::MemberConnection(ClientError::MemberBinding(
            MemberBindingFailure::NoPaneContext,
        )))?;
    let configuration = LocalWorkerConfiguration::load()?;
    let settings = configuration.resolve()?;
    let origin = settings
        .server_url
        .as_ref()
        .ok_or(Failure::WorkerEnrollmentMissing)?;
    let client = enrolled_worker_client(
        origin.value.as_str(),
        settings.non_replayable_unary_deadline_ms().get(),
    )?;
    move_enrolled_coordinator(&client, args, pane, session, json, language).await
}

#[cfg(any(unix, windows))]
async fn move_enrolled_coordinator(
    client: &Client,
    args: &azami_cli::MoveHere,
    pane: String,
    session: String,
    json: bool,
    language: Language,
) -> Result<(), Failure> {
    use azami_cli::{CoordinatorRecoveryFailure, quote_shell_word};

    let id = &args.command_id;
    let move_command = format!(
        "azami member move {} --team {}",
        quote_shell_word(&args.member),
        quote_shell_word(&args.team),
    );
    let command = format!("{move_command} --command-id {}", quote_shell_word(id));
    let retry = if args.reconcile {
        &command
    } else {
        &move_command
    };
    let failure = |error, next| Failure::CoordinatorRecovery {
        error,
        next,
        command_id: Some(id.clone()),
    };
    let response = client
        .move_coordinator(azami_client::MoveCoordinatorRequest {
            team_id: args.team.clone(),
            member_id: args.member.clone(),
            pane_id: pane,
            session_id: session,
            command_id: id.clone(),
            lookup: args.reconcile,
            ..Default::default()
        })
        .await
        .map_err(|error| match error {
            ClientError::DeadlineExceeded
            | ClientError::Unavailable
            | ClientError::OutcomeUnknown
            | ClientError::ServerErrorUnknown => {
                failure(CoordinatorRecoveryFailure::Unknown, command.clone())
            }
            _ if error.code() == "target_session_ineligible" => {
                failure(CoordinatorRecoveryFailure::Ineligible, retry.clone())
            }
            _ if error.code() == "seat_binding_changed" => {
                failure(CoordinatorRecoveryFailure::Changed, retry.clone())
            }
            _ => Failure::MemberConnection(error),
        })?;
    let restored = response
        .restored
        .as_option()
        .ok_or_else(|| failure(CoordinatorRecoveryFailure::Unknown, command.clone()))?;
    let mut output = io::stdout().lock();
    if json {
        write_json(output, &SuccessReport { result: serde_json::json!({
            "command_id": id,
            "restored": { "member": restored.member_id, "pane": restored.pane_id, "session": restored.session_id },
            "commands_waiting": response.unsent_task_ids.len(),
        }) })
    } else {
        writeln!(output, "{} {} @ {} ({}), Command ID: {id}",
            azami_cli::service_message(language, "coordinator-recovery-recorded"),
            restored.member_id.escape_debug(), restored.pane_id.escape_debug(), restored.session_id.escape_debug())
    }.map_err(Failure::OutputFailed)
}

#[cfg(unix)]
async fn read_enrolled_view(
    mut request: azami_client::ReadPickerViewRequest,
    binding: &mut Option<MemberConnectionBinding>,
) -> Result<azami_client::ReadPickerViewResponse, Failure> {
    let configuration = MemberConfiguration::capture().await?;
    let settings = configuration.resolve()?;
    let (_, caller) = configured_member_binding(&configuration, &settings, binding).await?;
    let client = enrolled_worker_client(&caller.origin, settings.unary_deadline_ms.value.get())?;
    request.worker_create = Some(azami_cli::enrolled_create_source(
        (&caller.pane.0, &caller.session.0),
        &(),
    )?)
    .into();
    let view = client
        .read_picker_view(request)
        .await
        .map_err(Failure::MemberConnection)?;
    let (_, observed) = observe_member_connection(&configuration, &settings).await?;
    verify_selected_binding(Some(&caller), &observed)?;
    Ok(view)
}

#[cfg(windows)]
async fn read_enrolled_view(
    mut request: azami_client::ReadPickerViewRequest,
    _: &mut Option<MemberConnectionBinding>,
) -> Result<azami_client::ReadPickerViewResponse, Failure> {
    let caller = owned_mcp::native_caller()
        .await
        .ok_or(Failure::MemberConnection(ClientError::MemberBinding(
            MemberBindingFailure::NoPaneContext,
        )))?;
    let configuration = LocalWorkerConfiguration::load()?;
    let settings = configuration.resolve()?;
    let origin = settings
        .server_url
        .as_ref()
        .ok_or(Failure::WorkerEnrollmentMissing)?;
    let client = enrolled_worker_client(
        origin.value.as_str(),
        settings.unary_deadline_ms.value.get(),
    )?;
    request.worker_create = Some(azami_cli::enrolled_create_source(
        (&caller.0, &caller.1),
        &(),
    )?)
    .into();
    let view = client
        .read_picker_view(request)
        .await
        .map_err(Failure::MemberConnection)?;
    if owned_mcp::native_caller().await.as_ref() != Some(&caller) {
        return Err(Failure::MemberConnection(ClientError::MemberBinding(
            MemberBindingFailure::BindingChanged,
        )));
    }
    Ok(view)
}

#[cfg(any(unix, windows))]
async fn read_enrolled_team_summary(
    team: &str,
    binding: &mut Option<MemberConnectionBinding>,
) -> Result<azami_client::EnrolledTeamSummary, Failure> {
    let status = if team.starts_with("run:") {
        azami_client::ReadRunStatusRequest {
            run_id: team.into(),
            ..Default::default()
        }
    } else {
        azami_client::ReadRunStatusRequest {
            team_name: Some(team.into()),
            ..Default::default()
        }
    };
    let mut view = read_enrolled_view(
        azami_client::ReadPickerViewRequest {
            enrolled_team_status: Some(status).into(),
            ..Default::default()
        },
        binding,
    )
    .await?;
    view.enrolled_team_status
        .take()
        .ok_or(Failure::MemberConnection(ClientError::ProtocolIncompatible))
}

#[cfg(any(unix, windows))]
fn write_enrolled_team_summary(
    summary: azami_client::EnrolledTeamSummary,
    mut output: impl io::Write,
    json: bool,
) -> Result<(), Failure> {
    if json {
        let roles: Vec<_> = summary.roles.iter().map(|role| serde_json::json!({
            "role_id": role.role_id, "member_id": role.member_id, "coordinator": role.coordinator,
        })).collect();
        return serde_json::to_writer(
            output,
            &serde_json::json!({
                "actor": { "mode": "enrolled_node" },
                "result": {
                    "team_id": summary.team_id, "team_name": summary.team_name,
                    "formation_id": summary.formation_id, "has_open_work": summary.has_open_work,
                    "roles": roles,
                },
            }),
        )
        .map_err(|error| Failure::OutputFailed(io::Error::other(error)));
    }
    writeln!(
        output,
        "Team: {} ({})",
        summary.team_name.escape_debug(),
        summary.team_id.escape_debug()
    )
    .map_err(Failure::OutputFailed)?;
    writeln!(output, "role_id\tmember_id\tcoordinator").map_err(Failure::OutputFailed)?;
    for role in summary.roles {
        writeln!(
            output,
            "{}\t{}\t{}",
            role.role_id.escape_debug(),
            role.member_id.as_deref().unwrap_or_default().escape_debug(),
            role.coordinator
        )
        .map_err(Failure::OutputFailed)?;
    }
    Ok(())
}

#[cfg(any(unix, windows))]
fn team_directory_failure(error: Failure, args: &azami_cli::team_directory::ListArgs) -> Failure {
    match error {
        Failure::MemberConnection(ref client)
            if client.code() == "invalid_team_directory_cursor" =>
        {
            Failure::TeamDirectoryCursor {
                restart: args.first_page_command(),
            }
        }
        error => seated_list_failure(error, OperatorRead::TeamList),
    }
}

#[cfg(windows)]
async fn write_seated_team_list(
    args: azami_cli::team_directory::ListArgs,
    binding: &mut Option<MemberConnectionBinding>,
    output: &mut dyn io::Write,
    json: bool,
) -> Result<(), Failure> {
    let mut view = read_enrolled_view(
        azami_client::ReadPickerViewRequest {
            enrolled_team_directory: Some(args.request()).into(),
            ..Default::default()
        },
        binding,
    )
    .await
    .map_err(|error| team_directory_failure(error, &args))?;
    let directory = view
        .enrolled_team_directory
        .take()
        .ok_or(Failure::MemberConnection(ClientError::ProtocolIncompatible))?;
    azami_cli::team_directory::render(
        directory,
        output,
        json,
        serde_json::json!({"mode": "enrolled_node"}),
    )
}

#[cfg(not(any(unix, windows)))]
async fn write_seated_team_list(
    _: azami_cli::team_directory::ListArgs,
    _: &mut Option<MemberConnectionBinding>,
    _: &mut dyn io::Write,
    _: bool,
) -> Result<(), Failure> {
    Err(seated_list_failure(
        unsupported_seated_list(),
        OperatorRead::TeamList,
    ))
}

#[cfg(not(unix))]
fn unsupported_seated_list() -> Failure {
    Failure::MemberConnection(ClientError::MemberCredentialRejected)
}

fn seated_list_failure(error: Failure, read: OperatorRead) -> Failure {
    match error {
        Failure::MemberConnection(ref client) if client.code() == "member_pane_unseated" => {
            no_read_seat(read)
        }
        Failure::MemberSelection(azami_cli::member_selection::SelectionError::NoMatch) => {
            no_read_seat(read)
        }
        error => error.for_operator_read(read),
    }
}

fn no_read_seat(operator_read: OperatorRead) -> Failure {
    Failure::MemberSelection(azami_cli::member_selection::SelectionError::NoMatch)
        .for_operator_read(operator_read)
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
    let home = azami_config::user_home_from(&mut read);
    let prepared = prepare(xdg, home)?;
    Ok((prepared, Environment::capture(read)))
}

fn operator_configuration() -> Result<(LocalConfig, Environment), Failure> {
    capture_config_environment(|xdg, home| {
        LocalConfig::load(xdg.as_deref(), home.as_deref()).map_err(formation_configuration_failure)
    })
}

fn configured_operator_client() -> Result<Client, Failure> {
    Failure::reject_legacy_operator_token()?;
    let (local, environment) = operator_configuration()?;
    let settings = resolve(local.inputs(), &environment, &Invocation::default())
        .map_err(formation_configuration_failure)?;
    operator_client(&settings, &CredentialStore::from_environment())
}

fn manage_operator_credential(
    json: bool,
    language: Language,
    mut output: impl Write,
) -> Result<(), Failure> {
    Failure::require_local_protected_state("azami operator forget --help")?;
    let (local, environment) = operator_configuration()?;
    let settings = resolve(local.inputs(), &environment, &Invocation::default())
        .map_err(formation_configuration_failure)?;
    let origin = settings
        .server_url
        .ok_or(Failure::MissingFormationServerOrigin)?;
    let origin = origin.value.as_str();
    let store = CredentialStore::from_environment();
    let _lock = code_enrollment::lock_operator_store(&store, origin, "azami operator forget")?;
    let removal = store
        .forget_client(origin)
        .map_err(formation_configuration_failure)?;
    if !removal.confirmed() {
        return Err(Failure::OperatorCredentialForget(removal));
    }
    let result = serde_json::json!({
        "origin": origin, "operation": "forgotten", "credential_removal": removal
    });
    if json {
        write_json(output, &SuccessReport { result })
    } else {
        let message = azami_cli::product_catalog(language)
            .and_then(|catalog| {
                catalog.render(
                    "cli-operator-forgotten",
                    &[("origin", azami_i18n::MessageValue::Text(origin))],
                )
            })
            .map_err(io::Error::other)
            .map_err(Failure::OutputFailed)?;
        writeln!(output, "{message}")
    }
    .map_err(Failure::OutputFailed)
}

fn operator_create_origin(error: Failure, action: &azami_cli::RunSubcommand) -> Failure {
    if !matches!(error, Failure::MissingFormationServerOrigin)
        || !matches!(
            action,
            azami_cli::RunSubcommand::Start { operator: true, .. }
        )
    {
        return error;
    }
    let xdg = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let Some(origin) = worker_origin_path(xdg.as_deref(), home.as_deref())
        .and_then(|path| load_worker_origin(&path).ok())
    else {
        return error;
    };
    let Ok(target) = CredentialTarget::new(&origin, CredentialScope::Worker) else {
        return error;
    };
    if !matches!(
        CredentialStore::from_environment().resolve(&target),
        Ok(Some(_))
    ) {
        return error;
    }
    action.operator_create_at(&origin).map_or(error, |command| {
        Failure::OperatorCreateOriginRequired { command }
    })
}

#[cfg(unix)]
async fn create_from_enrolled_pane(
    action: &azami_cli::RunSubcommand,
    verified_binding: &mut Option<MemberConnectionBinding>,
    json: bool,
    language: Language,
) -> Result<Option<Vec<azami_client::DiscoveredMemberSeat>>, Failure> {
    let configuration = MemberConfiguration::capture().await?;
    let settings = configuration.resolve()?;
    let (_, binding) =
        configured_member_binding(&configuration, &settings, verified_binding).await?;
    let client = enrolled_worker_client(
        &binding.origin,
        settings.non_replayable_unary_deadline_ms().get(),
    )?;
    let source = (binding.pane.0.as_str(), binding.session.0.as_str());
    let mut output = Vec::new();
    let recorded = if let Some(recorded) = action
        .execute_enrolled_create(&client, source, true, &mut output, json, language)
        .await?
    {
        recorded
    } else {
        if binding.owned_generation.is_empty() {
            match configured_member_seats_with_binding(verified_binding).await {
                Ok(seats) if !seats.is_empty() => return Ok(Some(seats)),
                Ok(_) | Err(Failure::MemberConnection(ClientError::MemberCredentialRejected)) => {
                    // The enrolled creation path verifies the pinned foreground and
                    // its vacancy independently of the former Member placement.
                }
                Err(error) => return Err(error),
            }
        }
        action
            .execute_enrolled_create(&client, source, false, &mut output, json, language)
            .await?
            .ok_or(Failure::InvalidArguments)?
    };
    io::stdout()
        .lock()
        .write_all(&output)
        .map_err(|error| recorded.output_failure(Failure::OutputFailed(error)))?;
    Ok(None)
}

#[cfg(windows)]
async fn create_from_windows_launch(
    action: &azami_cli::RunSubcommand,
    json: bool,
    language: Language,
) -> Result<(), Failure> {
    let caller = owned_mcp::native_caller()
        .await
        .ok_or(Failure::MemberConnection(ClientError::MemberBinding(
            MemberBindingFailure::NoPaneContext,
        )))?;
    let configuration = LocalWorkerConfiguration::load()?;
    let settings = configuration.resolve()?;
    let origin = settings
        .server_url
        .as_ref()
        .ok_or(Failure::WorkerEnrollmentMissing)?;
    let client = enrolled_worker_client(
        origin.value.as_str(),
        settings.non_replayable_unary_deadline_ms().get(),
    )?;
    let source = (caller.0.as_str(), caller.1.as_str());
    let mut output = Vec::new();
    let recorded = if let Some(recorded) = action
        .execute_enrolled_create(&client, source, true, &mut output, json, language)
        .await?
    {
        recorded
    } else {
        if owned_mcp::native_caller().await.as_ref() != Some(&caller) {
            return Err(Failure::MemberConnection(ClientError::MemberBinding(
                MemberBindingFailure::BindingChanged,
            )));
        }
        action
            .execute_enrolled_create(&client, source, false, &mut output, json, language)
            .await?
            .ok_or(Failure::InvalidArguments)?
    };
    io::stdout()
        .lock()
        .write_all(&output)
        .map_err(|error| recorded.output_failure(Failure::OutputFailed(error)))
}

#[cfg(not(unix))]
struct MemberConnectionBinding;

#[cfg(unix)]
#[derive(Clone, PartialEq, Eq)]
struct MemberConnectionBinding {
    origin: String,
    pane: TargetId,
    session: SessionId,
    owned_generation: String,
}

#[cfg(unix)]
struct MemberConfiguration {
    pane: TargetId,
    caller: MemberCaller,
    claude_session: Option<OsString>,
    worker: LocalWorkerConfiguration,
}

#[cfg(unix)]
enum MemberCaller {
    Adapter,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    Native,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    Owned(String),
}

#[cfg(any(unix, windows))]
struct LocalWorkerConfiguration {
    local: LocalConfig,
    origin_path: Option<PathBuf>,
    environment: Environment,
}

#[cfg(unix)]
impl MemberConfiguration {
    async fn capture() -> Result<Self, Failure> {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if let Some((pane, _, generation)) = owned_mcp::native_caller().await {
            return Self::new(TargetId(pane), MemberCaller::Owned(generation), None);
        }

        let claude_session = std::env::var_os("CLAUDE_CODE_SESSION_ID");
        #[cfg(feature = "bundled-herdr")]
        if let Some(pane) = composition::hook_target().filter(|pane| !pane.trim().is_empty()) {
            return Self::new(TargetId(pane), MemberCaller::Adapter, claude_session);
        }
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        {
            let pane = claude_session
                .as_deref()
                .and_then(std::ffi::OsStr::to_str)
                .and_then(azami_worker::claude::ClaudeHost::local_caller_target)
                .or_else(|| {
                    let root = configured_native_codex_root()?;
                    azami_worker::claude::native_codex_caller_target(&root)
                });
            if let Some(pane) = pane {
                return Self::new(pane, MemberCaller::Native, claude_session);
            }
        }
        Err(Failure::MemberConnection(ClientError::MemberBinding(
            MemberBindingFailure::NoPaneContext,
        )))
    }

    fn for_pane(pane: TargetId) -> Result<Self, Failure> {
        Self::new(pane, MemberCaller::Adapter, None)
    }

    fn new(
        pane: TargetId,
        caller: MemberCaller,
        claude_session: Option<OsString>,
    ) -> Result<Self, Failure> {
        Ok(Self {
            pane,
            caller,
            claude_session,
            worker: LocalWorkerConfiguration::load()?,
        })
    }

    fn resolve(&self) -> Result<ResolvedSettings<'_>, Failure> {
        self.worker.resolve()
    }
}

#[cfg(any(unix, windows))]
impl LocalWorkerConfiguration {
    fn load() -> Result<Self, Failure> {
        let ((local, origin_path), environment) = capture_config_environment(|xdg, home| {
            let local = LocalConfig::load(xdg.as_deref(), home.as_deref())
                .map_err(worker_config_failure)?;
            Ok((local, worker_origin_path(xdg.as_deref(), home.as_deref())))
        })?;
        Ok(Self {
            local,
            origin_path,
            environment,
        })
    }

    fn resolve(&self) -> Result<ResolvedSettings<'_>, Failure> {
        let mut settings = resolve_worker(
            self.local.inputs(),
            &self.environment,
            &Invocation::default(),
            None,
            None,
        )
        .map_err(worker_config_failure)?;
        apply_saved_worker_origin(&mut settings, self.origin_path.as_deref())?;
        Ok(settings)
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn configured_native_codex_root() -> Option<PathBuf> {
    let configuration = LocalWorkerConfiguration::load().ok()?;
    let settings = configuration.resolve().ok()?;
    native_codex_root(
        &azami_worker::hook_receipts::socket_path().ok()?,
        settings.server_url?.value.as_str(),
    )
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn native_codex_root(receipt_socket: &Path, origin: &str) -> Option<PathBuf> {
    let data = std::env::var_os("XDG_DATA_HOME");
    let home = azami_config::user_home_from(|key| std::env::var_os(key));
    let credentials =
        azami_config::credential_directory(data.as_deref().map(Path::new), home.as_deref())?;
    let target = CredentialTarget::new(origin, CredentialScope::Worker).ok()?;
    Some(azami_worker::claude::native_codex_root(
        receipt_socket,
        &credentials,
        target.origin().as_str(),
    ))
}

#[cfg(unix)]
async fn configured_member_client(
    actor: &MemberArgs,
    binding: &mut Option<MemberConnectionBinding>,
) -> Result<Client, Failure> {
    let configuration = MemberConfiguration::capture().await?;
    configured_member_connection(actor, &configuration, &configuration.resolve()?, binding).await
}

#[cfg(not(unix))]
async fn configured_member_client(
    _: &MemberArgs,
    _: &mut Option<MemberConnectionBinding>,
) -> Result<Client, Failure> {
    Err(Failure::MemberConnection(
        ClientError::MemberCredentialRejected,
    ))
}

#[cfg(unix)]
async fn configured_member_connection(
    actor: &MemberArgs,
    configuration: &MemberConfiguration,
    settings: &ResolvedSettings<'_>,
    verified_binding: &mut Option<MemberConnectionBinding>,
) -> Result<Client, Failure> {
    let (host, binding) =
        configured_member_binding(configuration, settings, verified_binding).await?;
    formation_member_client(
        settings,
        &host,
        &actor.run,
        &actor.as_member,
        &binding.pane,
        &binding.session,
    )
    .await
}

#[cfg(unix)]
async fn configured_member_binding(
    configuration: &MemberConfiguration,
    settings: &ResolvedSettings<'_>,
    verified_binding: &mut Option<MemberConnectionBinding>,
) -> Result<(std::sync::Arc<dyn WorkerHost>, MemberConnectionBinding), Failure> {
    let (host, binding) = observe_member_connection(configuration, settings).await?;
    verify_selected_binding(verified_binding.as_ref(), &binding)?;
    // Pin the first locally verified binding before making any Server calls.
    let binding = verified_binding.get_or_insert(binding).clone();
    Ok((host, binding))
}

#[cfg(unix)]
fn verify_selected_binding(
    expected: Option<&MemberConnectionBinding>,
    observed: &MemberConnectionBinding,
) -> Result<(), Failure> {
    if expected.is_some_and(|expected| expected != observed) {
        return Err(Failure::MemberConnection(ClientError::MemberBinding(
            MemberBindingFailure::BindingChanged,
        )));
    }
    Ok(())
}

#[cfg(all(test, unix))]
#[test]
fn selected_binding_cannot_follow_the_same_seat_into_another_session() {
    let selected = MemberConnectionBinding {
        origin: "http://127.0.0.1:9999".into(),
        pane: TargetId("pane".into()),
        session: SessionId("discovered-session".into()),
        owned_generation: String::new(),
    };
    assert!(verify_selected_binding(Some(&selected), &selected).is_ok());
    for observed in [
        MemberConnectionBinding {
            session: SessionId("replacement-session".into()),
            ..selected.clone()
        },
        MemberConnectionBinding {
            pane: TargetId("other-pane".into()),
            ..selected.clone()
        },
        MemberConnectionBinding {
            origin: "http://127.0.0.1:9998".into(),
            ..selected.clone()
        },
    ] {
        assert_eq!(
            verify_selected_binding(Some(&selected), &observed)
                .unwrap_err()
                .report()
                .code,
            "client_member_credential_rejected"
        );
        // A fresh explicit invocation may validate this binding; the invocation
        // which discovered the old binding must never adopt it instead.
        assert!(verify_selected_binding(None, &observed).is_ok());
    }
}

#[cfg(unix)]
async fn observe_member_connection(
    configuration: &MemberConfiguration,
    settings: &ResolvedSettings<'_>,
) -> Result<(std::sync::Arc<dyn WorkerHost>, MemberConnectionBinding), Failure> {
    use std::sync::Arc;

    let deadline = member_phase_deadline(settings)?;
    let pane = &configuration.pane;
    let caller = configuration
        .claude_session
        .as_deref()
        .and_then(std::ffi::OsStr::to_str);
    let observation_failed = |_| {
        Failure::MemberConnection(ClientError::MemberBinding(
            MemberBindingFailure::ObservationUnavailable(Some(
                azami_client::MemberObservationStage::LocalObservation,
            )),
        ))
    };
    let (host, session, owned_generation): (Arc<dyn WorkerHost>, Option<SessionId>, String) =
        tokio::time::timeout_at(deadline, async {
            match &configuration.caller {
                #[cfg(any(target_os = "linux", target_os = "macos"))]
                MemberCaller::Owned(generation) => {
                    let host = owned_mcp::OwnedMemberCaller(generation.clone());
                    let session = host
                        .member_binding_at(pane, None)
                        .await
                        .map_err(observation_failed)?;
                    Ok((
                        Arc::new(host) as Arc<dyn WorkerHost>,
                        session,
                        generation.clone(),
                    ))
                }
                #[cfg(any(target_os = "linux", target_os = "macos"))]
                MemberCaller::Native => {
                    let host: Arc<dyn WorkerHost> =
                        Arc::new(azami_worker::claude::ClaudeHost::new(None));
                    if let Some(caller) = caller
                        && let Some(session) =
                            azami_worker::claude::ClaudeHost::local_member_session(pane, caller)
                                .await
                                .map_err(observation_failed)?
                    {
                        return Ok((host, Some(session), String::new()));
                    }
                    let root = settings.server_url.as_ref().and_then(|origin| {
                        native_codex_root(
                            &azami_worker::hook_receipts::socket_path().ok()?,
                            origin.value.as_str(),
                        )
                    });
                    let session = match root {
                        Some(root) => {
                            azami_worker::claude::native_codex_caller_session(root, pane).await
                        }
                        None => None,
                    };
                    Ok((host, session, String::new()))
                }
                MemberCaller::Adapter => {
                    #[cfg(all(
                        feature = "bundled-herdr",
                        any(target_os = "linux", target_os = "macos")
                    ))]
                    {
                        let terminal = member_host()?;
                        let host: Arc<dyn WorkerHost> = Arc::new(
                            azami_worker::claude::ClaudeHost::with_terminal(Arc::new(terminal)),
                        );
                        let expected =
                            caller.map(azami_plugin_herdr::HerdrWorkerHost::claude_member_binding);
                        let session = host
                            .member_binding_at(pane, expected.as_ref())
                            .await
                            .map_err(observation_failed)?;
                        if let Some(session) = &session
                            && configuration.claude_session.is_some()
                            && expected.as_ref() != Some(session)
                        {
                            return Err(Failure::MemberConnection(ClientError::MemberBinding(
                                MemberBindingFailure::CallerSessionMismatch,
                            )));
                        }
                        Ok((host, session, String::new()))
                    }
                    #[cfg(not(all(
                        feature = "bundled-herdr",
                        any(target_os = "linux", target_os = "macos")
                    )))]
                    {
                        let _ = caller;
                        Err(Failure::MemberConnection(ClientError::MemberBinding(
                            MemberBindingFailure::ObservationMissing,
                        )))
                    }
                }
            }
        })
        .await
        .map_err(|_| Failure::MemberPreparationTimedOut {
            deadline: deadline.into_std(),
        })??;
    let session = session.ok_or(Failure::MemberConnection(ClientError::MemberBinding(
        MemberBindingFailure::ObservationMissing,
    )))?;
    let binding = MemberConnectionBinding {
        origin: settings
            .server_url
            .as_ref()
            .ok_or(Failure::MemberConnection(ClientError::InvalidConfiguration))?
            .value
            .to_string(),
        pane: pane.clone(),
        session,
        owned_generation,
    };
    Ok((host, binding))
}

#[cfg(all(
    feature = "bundled-herdr",
    any(target_os = "linux", target_os = "macos")
))]
fn member_host() -> Result<azami_plugin_herdr::HerdrWorkerHost, Failure> {
    let socket = composition::active_terminal_endpoint().ok_or(Failure::MemberConnection(
        ClientError::MemberBinding(MemberBindingFailure::ObservationMissing),
    ))?;
    azami_plugin_herdr::HerdrWorkerProvider::new(socket)
        .host(None)
        .map(configure_herdr_host)
        .map_err(formation_configuration_failure)
}

#[cfg(all(
    feature = "bundled-herdr",
    any(target_os = "linux", target_os = "macos")
))]
fn configure_herdr_host(
    host: azami_plugin_herdr::HerdrWorkerHost,
) -> azami_plugin_herdr::HerdrWorkerHost {
    host.with_codex_thread_probe(azami_worker::native_input::codex_loaded_conversation)
}

#[cfg(not(unix))]
async fn configured_member_seats_with_binding(
    _: &mut Option<MemberConnectionBinding>,
) -> Result<Vec<azami_client::DiscoveredMemberSeat>, Failure> {
    Err(Failure::MemberConnection(
        ClientError::MemberCredentialRejected,
    ))
}

#[cfg(unix)]
async fn configured_member_seats_with_binding(
    verified_binding: &mut Option<MemberConnectionBinding>,
) -> Result<Vec<azami_client::DiscoveredMemberSeat>, Failure> {
    let configuration = MemberConfiguration::capture().await?;
    let settings = configuration.resolve()?;
    let deadline = member_phase_deadline(&settings)?;
    tokio::time::timeout_at(deadline, async {
        let (host, binding) =
            configured_member_binding(&configuration, &settings, verified_binding).await?;
        let worker = enrolled_worker_client(
            &binding.origin,
            settings.non_replayable_unary_deadline_ms().get(),
        )?;
        azami_worker::discover_member_seats(
            &host,
            &worker,
            &binding.pane,
            &binding.session,
            deadline.saturating_duration_since(tokio::time::Instant::now()),
        )
        .await
        .map_err(|error| match error {
            azami_worker::MemberCredentialExchangeError::ObservationTimedOut => {
                Failure::MemberPreparationTimedOut {
                    deadline: deadline.into_std(),
                }
            }
            azami_worker::MemberCredentialExchangeError::Client(error) => {
                Failure::MemberConnection(error)
            }
        })
    })
    .await
    .map_err(|_| Failure::MemberPreparationTimedOut {
        deadline: deadline.into_std(),
    })?
}

#[cfg(unix)]
fn validated_receipt_socket_path(resolution_failure: Failure) -> Result<PathBuf, Failure> {
    let path = azami_worker::hook_receipts::socket_path().map_err(|_| resolution_failure)?;
    validate_receipt_socket_path(path, false).map_err(Failure::Service)
}

#[cfg(unix)]
fn validate_receipt_socket_path(
    path: PathBuf,
    saved: bool,
) -> Result<PathBuf, azami_cli::ServiceFailure> {
    std::os::unix::net::SocketAddr::from_pathname(&path).map_err(|_| {
        azami_cli::ServiceFailure::ReceiptSocketPathTooLong {
            path: path.to_string_lossy().into_owned(),
            saved,
        }
    })?;
    Ok(path)
}

async fn run_node(
    action: NodeCommand,
    json: bool,
    language: Language,
    mut output: impl Write,
    worker_output: &mut worker_output::WorkerOutput,
) -> Result<(), Failure> {
    match action {
        NodeCommand::Add {
            server,
            replace,
            executable,
            working_directory,
            config,
        } => {
            let _registration =
                code_enrollment::register_node(&server, replace, json, language).await?;
            run_worker(
                config.as_deref(),
                WorkerAction::Install {
                    executable,
                    working_directory,
                },
                json,
                language,
                worker_output,
                #[cfg(windows)]
                None,
            )
            .await
        }
        NodeCommand::Show => {
            run_worker(
                None,
                WorkerAction::Status,
                json,
                language,
                worker_output,
                #[cfg(windows)]
                None,
            )
            .await
        }
        NodeCommand::Delete => worker_registration::delete(json, language, &mut output).await,
    }
}

async fn run_worker(
    deployment: Option<&Path>,
    action: WorkerAction,
    json: bool,
    language: Language,
    worker_output: &mut worker_output::WorkerOutput,
    #[cfg(windows)] managed: Option<(&windows_worker_service::Managed, &str)>,
) -> Result<(), Failure> {
    #[cfg(not(windows))]
    if matches!(action, WorkerAction::Start) {
        Failure::require_local_protected_state("azami worker start --help")?;
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    if let action @ (WorkerAction::Install { .. }
    | WorkerAction::Status
    | WorkerAction::Stop
    | WorkerAction::Restart
    | WorkerAction::Uninstall) = &action
    {
        return worker_service::run(deployment, action, json, language).await;
    }
    #[cfg(windows)]
    if let action @ (WorkerAction::Status
    | WorkerAction::Stop
    | WorkerAction::Restart
    | WorkerAction::Uninstall) = &action
    {
        return windows_worker_service::run(deployment, action, json, language, None).await;
    }
    #[cfg(windows)]
    let _manual_instance = if managed.is_none() && matches!(action, WorkerAction::Start) {
        Some(windows_worker_service::manual_instance().map_err(Failure::Service)?)
    } else {
        None
    };
    let ((origin_path, xdg, home), environment) = capture_config_environment(|xdg, home| {
        let origin_path = worker_origin_path(xdg.as_deref(), home.as_deref());
        if origin_path.is_none() {
            return Err(worker_failure(ClientError::InvalidConfiguration));
        }
        Ok((origin_path, xdg, home))
    })?;
    let saved_origin_path = || {
        origin_path
            .as_deref()
            .ok_or_else(|| worker_failure(ClientError::InvalidConfiguration))
    };
    let local =
        LocalConfig::load(xdg.as_deref(), home.as_deref()).map_err(worker_config_failure)?;
    let socket_environment = std::env::var_os(WORKER_PROVIDER_SOCKET_ENV);
    #[cfg(windows)]
    let (managed, login_origin) = managed.unzip();
    let invocation = Invocation {
        server_url: match &action {
            #[cfg(windows)]
            WorkerAction::Start if login_origin.is_some() => login_origin.map(str::to_owned),
            #[cfg(windows)]
            WorkerAction::Install { .. } => {
                // Select the same enrolled origin when the scheduler starts
                // the Worker in a later login session.
                Some(load_worker_origin(saved_origin_path()?).map_err(|error| {
                    if error.kind() == io::ErrorKind::NotFound {
                        Failure::WorkerEnrollmentMissing
                    } else {
                        worker_config_failure(error)
                    }
                })?)
            }
            _ => None,
        },
        ..Invocation::default()
    };
    let reads_deployment = match &action {
        WorkerAction::Start => true,
        #[cfg(windows)]
        WorkerAction::Install { .. } => true,
        _ => false,
    };
    let loaded_deployment = match (reads_deployment, deployment) {
        (true, Some(path)) => Some(load_worker_deployment(path).map_err(worker_config_failure)?),
        _ => None,
    };
    let timing = || {
        loaded_deployment
            .as_ref()
            .unwrap_or(&WorkerDeployment::default())
            .resolve()
            .ok_or_else(|| worker_failure(ClientError::InvalidConfiguration))
    };
    // Only a running Worker selects a provider
    // from the deployment file.
    let provider_deployment = deployment
        .filter(|_| matches!(action, WorkerAction::Start))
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
    #[cfg(windows)]
    if let action @ WorkerAction::Install { .. } = &action {
        timing()?;
        let origin = settings
            .server_url
            .as_ref()
            .ok_or(Failure::WorkerEnrollmentMissing)?;
        enrolled_worker_client(origin.value.as_str(), unary_deadline_ms)?;
        return windows_worker_service::run(
            deployment,
            action,
            json,
            language,
            Some(origin.value.as_str()),
        )
        .await;
    }
    match action {
        WorkerAction::Install { .. }
        | WorkerAction::Status
        | WorkerAction::Stop
        | WorkerAction::Restart
        | WorkerAction::Uninstall => Err(Failure::InvalidArguments),
        #[cfg(windows)]
        WorkerAction::Start => {
            use std::io::IsTerminal as _;

            let timing = timing()?;
            #[cfg(feature = "bundled-herdr")]
            let registration = composition::registered_terminal().map_err(worker_config_failure)?;
            #[cfg(feature = "bundled-herdr")]
            let herdr_socket = registration.as_ref().and_then(|registration| {
                socket_environment
                    .as_ref()
                    .filter(|path| !path.is_empty())
                    .map(PathBuf::from)
                    .or_else(|| registration.socket.clone())
                    .or_else(|| {
                        settings
                            .worker_provider_socket
                            .as_ref()
                            .map(|value| value.value.clone())
                    })
                    .or_else(|| std::env::var_os("HERDR_SOCKET_PATH").map(PathBuf::from))
            });
            #[cfg(feature = "bundled-herdr")]
            let host = herdr_socket.as_ref().and_then(|socket| {
                let executable = std::env::var_os("HERDR_BIN_PATH")
                    .map(PathBuf::from)
                    .or_else(|| azami_cli::skills::executable_on_path("herdr.exe"))?;
                use azami_plugin_herdr::windows_foreground::{
                    FOREGROUND_CACHE_INTERVAL, WindowsTerminalHost,
                };
                let terminal =
                    std::sync::Arc::new(WindowsTerminalHost::new(socket, &executable).ok()?);
                let labels = terminal.clone();
                owned_worker::windows::WindowsOwnedHost::new(
                    move |pane| {
                        let terminal = terminal.open()?;
                        let instance = terminal.instance();
                        let (foreground, running) = terminal.observe(pane);
                        Ok(owned_worker::windows::WindowsTerminal {
                            instance,
                            foreground: Box::pin(foreground),
                            running: Box::new(running),
                        })
                    },
                    Box::new(move |pane, instance| {
                        let terminal = labels.clone();
                        Box::pin(async move { terminal.pane_label(pane, instance).await })
                    }),
                    FOREGROUND_CACHE_INTERVAL,
                )
                .ok()
                .map(std::sync::Arc::new)
            });
            #[cfg(not(feature = "bundled-herdr"))]
            let host: Option<std::sync::Arc<owned_worker::windows::WindowsOwnedHost>> = None;
            #[cfg(feature = "bundled-herdr")]
            if herdr_socket.is_some() && host.is_none() {
                return Err(worker_failure(ClientError::InvalidConfiguration));
            }
            if let Some(managed) = managed {
                #[cfg(not(feature = "bundled-herdr"))]
                let herdr_socket = None;
                managed.report_adapter(herdr_socket);
            }
            apply_saved_worker_origin(&mut settings, Some(saved_origin_path()?))?;
            let origin = settings
                .server_url
                .as_ref()
                .ok_or(Failure::WorkerEnrollmentMissing)?;
            let client = enrolled_worker_client(origin.value.as_str(), unary_deadline_ms)?;
            let (active, generation) = tokio::sync::watch::channel(None);
            let relay = host
                .as_ref()
                .map(|host| {
                    owned_worker::start_windows_dispatch(host.clone(), client.clone(), generation)
                })
                .transpose()
                .map_err(|_| worker_failure(ClientError::InvalidConfiguration))?;
            let _owned_relay = relay;
            let notices = worker_notices::WorkerNotices::new(json, language);
            let show_connection = managed.is_none()
                && azami_cli::worker_notices_enabled(
                    json,
                    io::stdout().is_terminal(),
                    io::stderr().is_terminal(),
                );
            build_identity::log("worker");
            worker_output
                .run(
                    &notices,
                    azami_worker::run_foreground_worker(
                        &client,
                        timing,
                        host.map(|host| Box::new(host) as Box<dyn azami_plugin::WorkerHost>),
                        async {
                            if let Some(managed) = managed {
                                managed.shutdown().await;
                            } else {
                                let _ = tokio::signal::ctrl_c().await;
                            }
                        },
                        (
                            |event| {
                                if let Some(managed) = managed {
                                    managed.observe(&event);
                                    if matches!(event, azami_worker::WorkerLifecycle::Connected) {
                                        azami_worker::diagnostics::emit(
                                            azami_worker::diagnostics::Priority::Important,
                                            format_args!(
                                                r#"{{"event":"worker_connected","pid":{}}}"#,
                                                std::process::id(),
                                            ),
                                        );
                                    }
                                }
                                if matches!(
                                    event,
                                    azami_worker::WorkerLifecycle::Interrupted
                                        | azami_worker::WorkerLifecycle::Stopping
                                        | azami_worker::WorkerLifecycle::Failed
                                ) {
                                    active.send_replace(None);
                                }
                                notices.observe(event);
                                // Use the bounded Worker output queue for the Windows
                                // console, where the Unix terminal sink is unavailable.
                                if show_connection
                                    && matches!(event, azami_worker::WorkerLifecycle::Connected)
                                    && let Some(notice) = azami_cli::WorkerDisplay::default()
                                        .observe(
                                            azami_cli::WorkerDisplayEvent::Connected,
                                            std::time::Duration::ZERO,
                                        )
                                {
                                    let mut text = Vec::new();
                                    azami_cli::write_worker_notice(&mut text, language, notice);
                                    let text = String::from_utf8_lossy(&text);
                                    if !text.is_empty() {
                                        azami_worker::diagnostics::emit(
                                            azami_worker::diagnostics::Priority::Important,
                                            format_args!("{}", text.trim_end_matches('\n')),
                                        );
                                    }
                                }
                            },
                            |worker: &azami_client::ConnectedWorker| {
                                active.send_replace(Some(worker.clone()));
                            },
                        ),
                    ),
                )
                .await
                .map_err(|error| {
                    enrolled_worker_failure(
                        error,
                        deployment.is_none().then_some("azami worker start"),
                    )
                })
        }
        #[cfg(not(windows))]
        WorkerAction::Start => {
            let timing = timing()?;
            #[cfg(unix)]
            let receipt_socket =
                validated_receipt_socket_path(worker_failure(ClientError::InvalidConfiguration))?;
            apply_saved_worker_origin(&mut settings, Some(saved_origin_path()?))?;
            let origin = settings
                .server_url
                .as_ref()
                .ok_or(Failure::WorkerEnrollmentMissing)?;
            let client = enrolled_worker_client(origin.value.as_str(), unary_deadline_ms)?;
            let shutdown = worker_shutdown()?;
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            let managed_plan = worker_service::managed_plan(language).map_err(Failure::Service)?;
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            let adapter_endpoint = if let Some(plan) = &managed_plan {
                plan.environment
                    .get(WORKER_PROVIDER_SOCKET_ENV)
                    .map(|path| azami_plugin::worker::WorkerEndpoint {
                        path: PathBuf::from(path),
                        source: WORKER_PROVIDER_SOCKET_ENV,
                    })
            } else {
                worker_service::resolve_adapter(
                    &local,
                    settings
                        .worker_provider_socket
                        .as_ref()
                        .map(|socket| socket.value.as_path()),
                    socket_environment
                        .as_ref()
                        .is_some_and(|value| !value.is_empty()),
                    home.as_deref(),
                    xdg.as_deref(),
                    std::env::var_os(managed_worker::CHILD_TOKEN).is_some(),
                )?
            };
            #[cfg(all(
                feature = "bundled-herdr",
                any(target_os = "linux", target_os = "macos")
            ))]
            let native_host = adapter_endpoint
                .as_ref()
                .map(|endpoint| {
                    // Implicit selection can change when the observation reconnects.
                    let provider = if endpoint.source == "default" {
                        azami_plugin_herdr::HerdrWorkerProvider::default()
                    } else {
                        azami_plugin_herdr::HerdrWorkerProvider::new(endpoint.path.clone())
                    };
                    provider
                        .host(None)
                        .map(configure_herdr_host)
                        .map(std::sync::Arc::new)
                        .map_err(|error| Failure::InvalidConfiguration {
                            diagnostic: error.to_string(),
                        })
                })
                .transpose()?;
            #[cfg(all(
                feature = "bundled-herdr",
                any(target_os = "linux", target_os = "macos")
            ))]
            let local_host = match native_host.clone() {
                Some(terminal) => azami_worker::claude::ClaudeHost::with_terminal(terminal),
                None => azami_worker::claude::ClaudeHost::new(None),
            };
            #[cfg(all(
                not(feature = "bundled-herdr"),
                any(target_os = "linux", target_os = "macos")
            ))]
            let local_host = azami_worker::claude::ClaudeHost::new(None);
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            let local_host = std::sync::Arc::new(
                local_host
                    .with_window_pins(
                        receipt_socket.with_file_name("claude-windows"),
                        managed_plan.is_none()
                            || std::env::var_os(managed_worker::CHILD_TOKEN).is_some(),
                    )
                    .with_native_codex_root(native_codex_root(
                        &receipt_socket,
                        origin.value.as_str(),
                    )),
            );
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            let host = Some(local_host.clone() as std::sync::Arc<dyn WorkerHost>);
            #[cfg(all(unix, not(any(target_os = "linux", target_os = "macos"))))]
            let host: Option<std::sync::Arc<dyn WorkerHost>> = None;
            #[cfg(not(unix))]
            let host = if settings.worker_provider_socket.is_some() {
                return Err(worker_failure(ClientError::InvalidConfiguration));
            } else {
                None
            };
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
            let with_display_name = |client: Client| {
                let name = azami_config::worker_display_name(
                    loaded_deployment.as_ref(),
                    xdg.as_deref(),
                    home.as_deref(),
                )
                .unwrap_or_else(|_| {
                    let message = azami_cli::product_catalog(language)
                        .ok()
                        .and_then(|catalog| catalog.render("cli-worker-display-name-invalid", &[]).ok())
                        .unwrap_or_else(|| "Worker display name ignored. Check [worker].display_name in the selected Worker configuration.".into());
                    azami_worker::diagnostics::emit(
                        azami_worker::diagnostics::Priority::Important,
                        format_args!("{message}"),
                    );
                    None
                });
                client.with_worker_display_name(name)
            };
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            let owned_routes =
                std::sync::Arc::new(owned_worker::OwnedTaskRelay::new(receipt_socket.clone()));
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            local_host
                .enable_owned_messages(std::sync::Arc::new({
                    let routes = owned_routes.clone();
                    move |message| {
                        let routes = routes.clone();
                        Box::pin(async move { routes.submit_message(message).await })
                    }
                }))
                .map_err(|_| worker_failure(ClientError::InvalidConfiguration))?;
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            let client = client.with_owned_message_delivery(true);
            let deliver = async |connected: &azami_client::ConnectedWorker,
                                 gate: &azami_worker::DeliveryInputGate,
                                 delivery: azami_client::Delivery| {
                #[cfg(any(target_os = "macos", target_os = "linux"))]
                if delivery.owned_binding_revision.is_some() {
                    return owned_routes.deliver(connected, gate, delivery).await;
                }
                #[cfg(unix)]
                if let Some(host) = host.as_deref() {
                    return azami_worker::native_input::handle_offer(
                        host,
                        &runtime_catalog,
                        connected,
                        gate,
                        delivery,
                        delivery_budget,
                    )
                    .await;
                }
                #[cfg(not(unix))]
                let _ = gate;
                azami_worker::defer_unroutable_offer(connected, delivery).await
            };
            #[cfg(unix)]
            let receipt_data_directory = {
                let data_home = std::env::var_os("XDG_DATA_HOME");
                let directory = azami_config::credential_directory(
                    data_home.as_deref().map(Path::new),
                    home.as_deref(),
                )
                .ok_or_else(|| worker_failure(ClientError::InvalidConfiguration))?;
                directory
                    .parent()
                    .ok_or_else(|| worker_failure(ClientError::InvalidConfiguration))?
                    .to_owned()
            };
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            if let Ok(token) = std::env::var(managed_worker::CHILD_TOKEN) {
                let notices = worker_notices::WorkerNotices::new(json, language);
                return worker_output
                    .run(&notices, async {
                        managed_worker::run_child(
                            token,
                            receipt_data_directory,
                            &with_display_name(client),
                            timing,
                            (
                                local_host.clone(),
                                managed_worker::AdapterSource {
                                    endpoint: adapter_endpoint
                                        .as_ref()
                                        .map(|endpoint| endpoint.path.clone()),
                                    #[cfg(feature = "bundled-herdr")]
                                    observations: native_host
                                        .as_ref()
                                        .map(|host| host.observation_status()),
                                    #[cfg(not(feature = "bundled-herdr"))]
                                    observations: None,
                                },
                                |receipt, executable, worker, generation| {
                                    start_unix_owned_dispatch(
                                        receipt,
                                        executable,
                                        local_host.clone(),
                                        #[cfg(feature = "bundled-herdr")]
                                        native_host.clone(),
                                        worker,
                                        generation,
                                        owned_routes.clone(),
                                    )
                                },
                            ),
                            (shutdown, |event| notices.observe(event)),
                            deliver,
                        )
                        .await
                        .map_err(|error| {
                            if matches!(
                                error,
                                managed_worker::Error::Transport(
                                    ClientError::RemoteAuthenticationRejected
                                )
                            ) {
                                return Failure::WorkerSavedCredentialRejected;
                            }
                            azami_worker::diagnostics::emit(
                                azami_worker::diagnostics::Priority::Cause,
                                format_args!("Managed delivery child failed: {error}"),
                            );
                            Failure::Service(azami_cli::ServiceFailure::OperationFailed)
                        })
                    })
                    .await;
            }
            #[cfg(unix)]
            let (hook_listener, hook_deadline) = {
                let listener = azami_worker::hook_receipts::Listener::bind(&receipt_socket)
                    .map_err(|_| worker_failure(ClientError::InvalidConfiguration))?;
                #[cfg(any(target_os = "linux", target_os = "macos"))]
                if let Some(endpoint) = &adapter_endpoint {
                    listener
                        .publish_provider_socket(&endpoint.path)
                        .map_err(|_| worker_failure(ClientError::InvalidConfiguration))?;
                }
                let deadline =
                    std::time::Duration::from_millis(settings.delivery_deadline_ms.value.get());
                (listener, deadline)
            };
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            let _managed_claude_relay = host
                .clone()
                .and_then(|host| managed_claude::worker_relay(&receipt_socket, &client, host));
            #[cfg(unix)]
            let receipt_store = {
                azami_worker::hook_receipts::ReceiptStore::open(
                    &receipt_data_directory,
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
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            if let Some(plan) = managed_plan {
                build_identity::log("worker");
                let notices = worker_notices::WorkerNotices::new(json, language);
                return worker_output
                    .run(&notices, async {
                        managed_worker::run_host(
                            plan,
                            &receipt_socket,
                            hook_listener,
                            receipt_store,
                            origin.value.as_str(),
                            Some(local_host.clone()),
                            shutdown,
                        )
                        .await
                        .map_err(|error| {
                            azami_worker::diagnostics::emit(
                                azami_worker::diagnostics::Priority::Cause,
                                format_args!("Managed Worker host failed: {error}"),
                            );
                            Failure::Service(azami_cli::ServiceFailure::OperationFailed)
                        })
                    })
                    .await;
            }
            #[cfg(unix)]
            let (active, generation) =
                tokio::sync::watch::channel::<Option<azami_client::ConnectedWorker>>(None);
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            let _owned_relay = std::env::current_exe()
                .and_then(std::fs::File::open)
                .ok()
                .and_then(|executable| {
                    start_unix_owned_dispatch(
                        &receipt_socket,
                        &executable,
                        local_host.clone(),
                        #[cfg(feature = "bundled-herdr")]
                        native_host.clone(),
                        client.clone(),
                        generation.clone(),
                        owned_routes.clone(),
                    )
                });
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            let continuation = azami_worker::continuation::ContinuationIngress::default();
            let receive_receipt = async || {
                #[cfg(unix)]
                loop {
                    use azami_worker::hook_receipts::{
                        LocalHookReport, ReceiptIntake, validate_intake,
                    };

                    let (report, peer) = hook_listener
                        .receive_hook(hook_deadline)
                        .await
                        .map_err(hook_accept_error)?;
                    match report {
                        LocalHookReport::Receipt(request) => {
                            if let Ok(request) = validate_intake(
                                host.as_deref().map(|host| host as &dyn WorkerHost),
                                *request,
                                hook_deadline,
                                &peer,
                            )
                            .await
                            {
                                return Ok(ReceiptIntake::from_peer(request, peer));
                            }
                        }
                        LocalHookReport::OwnedReceipt(request) => {
                            if hook_listener.receipt_peer_pid(&peer) == Some(std::process::id()) {
                                return Ok(ReceiptIntake::from_peer(*request, peer));
                            }
                        }
                        #[cfg(any(target_os = "linux", target_os = "macos"))]
                        LocalHookReport::Reconnect(request) => {
                            use azami_worker::reconnect::{Reply, VerifiedReconnect, reply};
                            let worker = generation.borrow().clone();
                            let provider = Some(local_host.clone());
                            tokio::spawn(async move {
                                let result = match (worker, provider) {
                                    (Some(worker), Some(provider)) => {
                                        match VerifiedReconnect::capture(
                                            request,
                                            &peer,
                                            provider.as_ref(),
                                            worker.generation().into(),
                                        )
                                        .await
                                        {
                                            Ok(proof) => {
                                                proof.submit(&worker, provider.as_ref()).await
                                            }
                                            Err(result) => result,
                                        }
                                    }
                                    (None, _) => Reply::WorkerUnavailable,
                                    (_, None) => Reply::Unsupported,
                                };
                                reply(peer, result).await;
                            });
                        }
                        #[cfg(all(unix, not(any(target_os = "linux", target_os = "macos"))))]
                        LocalHookReport::Reconnect(_) => {
                            use azami_worker::reconnect::{Reply, reply};
                            let result = if generation.borrow().is_some() {
                                Reply::Unsupported
                            } else {
                                Reply::WorkerUnavailable
                            };
                            reply(peer, result).await;
                        }
                        #[cfg(all(unix, not(any(target_os = "linux", target_os = "macos"))))]
                        LocalHookReport::Use(_) => {}
                        #[cfg(any(target_os = "linux", target_os = "macos"))]
                        LocalHookReport::Use(report) => {
                            let worker = generation.borrow().clone();
                            if let Some(worker) = worker.filter(|worker| {
                                report.observation_only() || worker.supports_continuations()
                            }) {
                                let provider = local_host.clone();
                                let active = generation.clone();
                                let epoch = worker.generation().to_owned();
                                continuation.receive(
                                    report,
                                    peer,
                                    provider.clone(),
                                    epoch,
                                    {
                                        let provider = provider.clone();
                                        move |observation| async move {
                                            provider.refresh_local_terminal(observation).await;
                                        }
                                    },
                                    move |evidence, _deadline| async move {
                                        if active.borrow().as_ref().is_some_and(|current| {
                                            current.generation() == evidence.generation
                                        }) {
                                            evidence.submit(&worker, provider.as_ref()).await;
                                        } else {
                                            azami_worker::continuation::report_discard(
                                                evidence.prompt_id(),
                                                "worker_generation_unavailable",
                                            );
                                        }
                                    },
                                );
                            }
                        }
                    }
                }
                #[cfg(not(unix))]
                std::future::pending().await
            };
            #[cfg(unix)]
            let run_connection =
                azami_worker::hook_receipts::run_connection_with_persistent_receipts_and_connect;
            #[cfg(not(unix))]
            let run_connection = azami_worker::run_connection_with_worker_and_receipts_observed;
            let notices = worker_notices::WorkerNotices::new(json, language);
            build_identity::log("worker");
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            let client = client.with_owned_task_delivery(_owned_relay.is_some());
            let result = worker_output
                .run(&notices, async {
                    let client = with_display_name(client);
                    let connection = run_connection(
                        &client,
                        #[cfg(unix)]
                        receipt_store,
                        timing,
                        observation_host,
                        #[cfg(unix)]
                        (
                            shutdown,
                            |event| {
                                #[cfg(any(target_os = "macos", target_os = "linux"))]
                                if matches!(event, azami_worker::WorkerLifecycle::Stopping)
                                    && let Some(relay) = &_owned_relay
                                {
                                    (relay.prepare_restart)(&active);
                                }
                                if matches!(
                                    event,
                                    azami_worker::WorkerLifecycle::Interrupted
                                        | azami_worker::WorkerLifecycle::Stopping
                                        | azami_worker::WorkerLifecycle::Failed
                                ) {
                                    active.send_replace(None);
                                }
                                notices.observe(event);
                            },
                            |worker: &azami_client::ConnectedWorker| {
                                active.send_replace(Some(worker.clone()));
                            },
                        ),
                        #[cfg(not(unix))]
                        (shutdown, |event| notices.observe(event)),
                        deliver,
                        receive_receipt,
                    );
                    #[cfg(all(
                        feature = "bundled-herdr",
                        any(target_os = "linux", target_os = "macos")
                    ))]
                    if let Some((host, endpoint)) = native_host.as_ref().zip(adapter_endpoint.as_ref())
                        && endpoint.source == "default"
                    {
                        return tokio::select! {
                            result = connection => result,
                            result = publish_terminal_changes(&hook_listener, host, &endpoint.path) => result,
                        };
                    }
                    connection.await
                })
                .await;
            result.map_err(|error| {
                enrolled_worker_failure(error, deployment.is_none().then_some("azami worker start"))
            })
        }
    }
}

#[cfg(all(
    feature = "bundled-herdr",
    any(target_os = "linux", target_os = "macos")
))]
async fn publish_terminal_changes(
    listener: &azami_worker::hook_receipts::Listener,
    host: &azami_plugin_herdr::HerdrWorkerHost,
    initial: &Path,
) -> Result<(), ClientError> {
    let mut observations = host.observation_status();
    let mut published = initial.to_owned();
    while let Ok(observation) = observations
        .wait_for(|observation| {
            observation.as_ref().is_some_and(|observation| {
                observation.available && observation.endpoint != published
            })
        })
        .await
    {
        let endpoint = &observation
            .as_ref()
            .expect("available terminal observation")
            .endpoint;
        listener
            .publish_provider_socket(endpoint)
            .map_err(hook_accept_error)?;
        published.clone_from(endpoint);
    }
    std::future::pending().await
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
#[cfg(any(unix, test))]
async fn formation_member_client(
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
    let deadline = member_phase_deadline(settings)?;
    // Neither preparation nor exchange dispatches the caller's command.
    let mut reprepare = true;
    let credential = azami_client::retry_unavailable(deadline, async |deadline| {
        tokio::time::timeout_at(
            deadline,
            azami_worker::exchange_member_credential(
                host,
                &worker,
                (run_id, member_id),
                pane,
                session,
                deadline.saturating_duration_since(tokio::time::Instant::now()),
                &mut reprepare,
            ),
        )
        .await
        .map_err(|_| ClientError::DeadlineExceeded)?
        .map_err(|error| match error {
            azami_worker::MemberCredentialExchangeError::ObservationTimedOut => {
                ClientError::DeadlineExceeded
            }
            azami_worker::MemberCredentialExchangeError::Client(error) => error,
        })
    })
    .await
    .map_err(|error| match error {
        ClientError::DeadlineExceeded => Failure::MemberPreparationTimedOut {
            deadline: deadline.into_std(),
        },
        error => Failure::MemberConnection(error),
    })?;
    member_client(settings, Ok(credential))
}

#[cfg(any(unix, test))]
fn member_phase_deadline(settings: &ResolvedSettings<'_>) -> Result<tokio::time::Instant, Failure> {
    let budget =
        std::time::Duration::from_millis(settings.non_replayable_unary_deadline_ms().get());
    let deadline = azami_client::formation_entry::deadline_within_invocation(budget)
        .map_err(Failure::MemberConnection)?;
    if deadline <= tokio::time::Instant::now() {
        return Err(Failure::MemberPreparationTimedOut {
            deadline: deadline.into_std(),
        });
    }
    Ok(deadline)
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn start_unix_owned_dispatch(
    receipt: &Path,
    executable: &std::fs::File,
    local: std::sync::Arc<azami_worker::claude::ClaudeHost>,
    #[cfg(feature = "bundled-herdr")] host: Option<
        std::sync::Arc<azami_plugin_herdr::HerdrWorkerHost>,
    >,
    worker: Client,
    generation: tokio::sync::watch::Receiver<Option<azami_client::ConnectedWorker>>,
    deliveries: std::sync::Arc<owned_worker::OwnedTaskRelay>,
) -> Option<managed_worker::OwnedDispatch> {
    #[cfg(feature = "bundled-herdr")]
    let terminal = host.clone();
    let window_host = local.clone();
    owned_worker::start_dispatch(
        receipt,
        executable,
        (
            move |observations| {
                local.enable_owned_observations(observations.clone())?;
                #[cfg(feature = "bundled-herdr")]
                if let Some(host) = host {
                    host.enable_owned_observations(observations)?;
                }
                Ok(())
            },
            std::sync::Arc::new(move |pane, owner| {
                #[cfg(feature = "bundled-herdr")]
                let terminal = terminal.clone();
                Box::pin(async move {
                    if let Some((target, foreground)) =
                        azami_worker::claude::native_foreground(owner)
                        && target == pane
                    {
                        return Ok(foreground);
                    }
                    #[cfg(feature = "bundled-herdr")]
                    return terminal
                        .ok_or(azami_plugin::HostUnavailable)?
                        .terminal_foreground(&pane)
                        .await;
                    #[cfg(not(feature = "bundled-herdr"))]
                    Err(azami_plugin::HostUnavailable)
                })
            }),
            window_host,
        ),
        worker,
        generation,
        deliveries,
    )
}

fn enrolled_worker_client(origin: &str, unary_deadline_ms: u64) -> Result<Client, Failure> {
    Client::validate_endpoint(origin).map_err(worker_failure)?;
    let target =
        CredentialTarget::new(origin, CredentialScope::Worker).map_err(worker_config_failure)?;
    let credential = CredentialStore::from_environment()
        .resolve(&target)
        .map_err(|_| Failure::WorkerCredentialStore)?
        .ok_or(Failure::WorkerEnrollmentMissing)?;
    Client::new(
        target.origin().as_str(),
        unary_deadline_ms,
        Credential::Worker(credential.secret),
    )
    .map_err(worker_failure)
}

fn apply_saved_worker_origin<'a>(
    settings: &mut ResolvedSettings<'a>,
    path: Option<&'a Path>,
) -> Result<(), Failure> {
    azami_config::apply_saved_worker_origin(settings, path).map_err(worker_config_failure)
}

#[cfg(not(windows))]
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

fn enrolled_worker_failure(error: ClientError, retry_command: Option<&'static str>) -> Failure {
    match error {
        ClientError::RemoteAuthenticationRejected => Failure::WorkerSavedCredentialRejected,
        error => Failure::Worker {
            error,
            retry_command,
        },
    }
}

fn worker_config_failure(_: impl std::error::Error) -> Failure {
    worker_failure(ClientError::InvalidConfiguration)
}

fn readiness_retry_command(config: Option<&Path>) -> String {
    server_retry_command("azami server show", config, None, None)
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

fn log_readiness_failure(error: &ReadinessError, retry_command: String) -> Failure {
    let cause = match error {
        ReadinessError::Reported(reason) => Some(reason.code()),
        ReadinessError::Transport(_) => Some("listener_unreachable"),
        ReadinessError::ClientSetup(_) | ReadinessError::UnexpectedStatus(_) => None,
    };
    let failure = Failure::ReadinessCheckFailed {
        cause,
        retry_command,
    };
    let report = failure.report();
    let code = report.code;
    tracing::error!(%code, %error, retryable = report.retry_safe, next = report.next_commands[0]);
    failure
}

fn log_server_failure(
    error: io::Error,
    retry_command: Option<String>,
    configuration_command: Option<String>,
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
    } else if let Some(error) =
        cause.and_then(|cause| cause.downcast_ref::<azami_server::ServerConfigurationError>())
    {
        Failure::ServerConfiguration {
            diagnostic: error.to_string(),
            check_command: configuration_command
                .unwrap_or_else(|| "azami server show config --help".to_owned()),
        }
    } else if let Some(error) = cause.and_then(|cause| cause.downcast_ref::<StorageError>()) {
        classify_storage_failure(error, retry_command)
    } else {
        match cause.and_then(|cause| cause.downcast_ref::<ListenerConfigError>()) {
            Some(listener) => Failure::ServerListener {
                log_code: listener.code(),
            },
            None if error.kind() == io::ErrorKind::AddrInUse => Failure::ServerListener {
                log_code: "listener_address_in_use",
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

fn classify_storage_failure(error: &StorageError, retry_command: Option<String>) -> Failure {
    use azami_server::ConnectionFailure;
    use azami_storage::MigrationFailure;

    let connection_failure = match error {
        StorageError::Connect(_, cause) => *cause,
        StorageError::InvalidUrl => ConnectionFailure::InvalidConfiguration,
        StorageError::Migrate(_, migration) => {
            let recovery_action = match migration.remediation() {
                MigrationRemediation::RunMigration => {
                    return Failure::ServerMigrationRequired {
                        migration_command: retry_command,
                    };
                }
                MigrationRemediation::RetryStartup
                    if *migration == MigrationFailure::StartupBudgetInsufficient =>
                {
                    return Failure::ServerMigrationBudgetInsufficient { retry_command };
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
                MigrationRemediation::SelectFreshLedger => "select_fresh_ledger",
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
        for (kind, action, retry_safe, next) in [
            (
                MigrationFailure::RequiresMigration,
                "run_migration",
                false,
                retry,
            ),
            (
                MigrationFailure::UnrecognizedLedger,
                "select_fresh_ledger",
                false,
                "azami server --help",
            ),
            (
                MigrationFailure::StartupTimeout,
                "retry_after_contention",
                true,
                retry,
            ),
            (
                MigrationFailure::StartupBudgetInsufficient,
                "retry_startup",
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
            );
            let english = failure.report();
            let japanese = failure.terminal_report(Language::Japanese);
            assert_ne!(english.message, japanese.message, "{}", kind.code());
            let cause = match kind {
                MigrationFailure::RequiresMigration => {
                    assert!(english.message.contains("requires a migration"));
                    assert!(japanese.message.contains("マイグレーションが必要"));
                    None
                }
                MigrationFailure::StartupTimeout => {
                    assert!(english.message.contains("startup time budget"));
                    assert!(english.message.contains("operations holding Ledger locks"));
                    assert!(japanese.message.contains("起動時の制限時間"));
                    assert!(japanese.message.contains("台帳をロックしている操作"));
                    Some("startup_deadline_exceeded")
                }
                MigrationFailure::StartupBudgetInsufficient => {
                    assert!(english.message.contains("upper time bound"));
                    assert!(english.message.contains("remaining startup time"));
                    assert!(japanese.message.contains("所要時間の上限"));
                    assert!(japanese.message.contains("起動の残り時間"));
                    Some("startup_budget_insufficient")
                }
                _ => None,
            };
            for report in [&english, &japanese] {
                assert_eq!(report.log_code(), kind.code());
                assert_eq!(report.code, kind.code());
                assert_eq!(report.recovery_action, Some(action));
                assert_eq!(report.retry_safe, retry_safe);
                assert_eq!(report.next_commands, [next]);
                assert_eq!(report.exit_code, 1);
                assert_eq!(report.cause, cause);
            }

            let mut json = Vec::new();
            write_json(&mut json, &english).unwrap();
            let json = String::from_utf8(json).unwrap();
            if let Some(cause) = cause {
                assert!(json.contains(&format!(r#""cause":"{cause}""#)), "{json}");
            }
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
                "azami server start --help",
            ),
            (MigrationFailure::StartupTimeout, "azami server --help"),
            (
                MigrationFailure::StartupBudgetInsufficient,
                "azami server --help",
            ),
        ] {
            let failure =
                classify_storage_failure(&StorageError::Migrate(Backend::Postgres, kind), None);
            let report = failure.report();
            assert!(!report.retry_safe);
            assert_eq!(report.next_commands, [next]);
        }
        let retry = "azami server start --config 'deployment.toml'";
        let failure = classify_storage_failure(
            &StorageError::Migrate(Backend::Postgres, MigrationFailure::StartupTimeout),
            Some(retry.into()),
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
        #[cfg(not(windows))]
        assert_eq!(keys, ["XDG_CONFIG_HOME", "HOME"]);
        #[cfg(windows)]
        assert_eq!(keys, ["XDG_CONFIG_HOME", "HOME", "USERPROFILE"]);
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

/// Wait using renewed Member credentials while retaining the initial binding.
struct TaskWaitPreparation {
    deadline: tokio::time::Instant,
    #[cfg(unix)]
    reader: TaskWaitReader,
    open: Option<bool>,
    checkpoint: Option<io::Result<open_wait_checkpoint::Checkpoint>>,
}

async fn run_task_wait(
    args: azami_cli::task_wait::TaskWaitArgs,
    json: bool,
    language: azami_cli::Language,
    output: &mut Vec<u8>,
    pending: &mut open_wait_checkpoint::CheckpointUpdate,
    mut binding: Option<MemberConnectionBinding>,
    preparation: TaskWaitPreparation,
) -> Result<(), Failure> {
    let TaskWaitPreparation {
        deadline,
        #[cfg(unix)]
            reader: initial_reader,
        open,
        checkpoint,
    } = preparation;
    #[cfg(unix)]
    let configuration = match MemberConfiguration::capture().await {
        Ok(configuration) => configuration,
        Err(error) if args.tasks.is_empty() => return Err(error),
        Err(error) => return Err(azami_cli::task_wait::TaskWaitState::new(args)?.failure(error)),
    };
    #[cfg(unix)]
    let placement = {
        let TaskWaitChannel::Prepared(reader) = &initial_reader.reader;
        reader.placement_event_id().to_owned()
    };
    #[cfg(unix)]
    let batch_size = azami_client::formation_entry::WAIT_BATCH_SIZE;
    #[cfg(not(unix))]
    let batch_size = 1;
    use azami_client::formation_entry::{
        execute_formation_entry_request::Command as ReadCommand,
        execute_formation_entry_response::Result as ReadResult,
    };
    #[cfg(unix)]
    let mut reader = Some(initial_reader);
    #[cfg(not(unix))]
    let mut reader = None;
    let mut read = async |request: ReadCommand,
                          args: &azami_cli::task_wait::TaskWaitArgs,
                          command: String| {
        task_wait_read(
            &mut reader,
            deadline,
            &command,
            async || {
                #[cfg(unix)]
                {
                    let (_, azami_client::formation_entry::ReportWaitStart::Reader(reader, _)) =
                        formation_entry::wait_reader(
                            args,
                            &mut binding,
                            Some(&placement),
                            deadline,
                            &mut None,
                        )
                        .await?
                    else {
                        return Err(Failure::MemberConnection(ClientError::ProtocolIncompatible));
                    };
                    Ok(TaskWaitReader {
                        reader: TaskWaitChannel::Prepared(reader),
                        binding: binding.clone().expect("verified binding"),
                    })
                }
                #[cfg(not(unix))]
                {
                    let client = configured_member_client(&args.actor, &mut binding).await?;
                    let reader = client
                        .into_report_reader()
                        .await
                        .map_err(Failure::MemberConnection)?;
                    Ok(TaskWaitReader {
                        reader: TaskWaitChannel::Independent(Box::new(reader)),
                    })
                }
            },
            async |reader: &TaskWaitReader| {
                #[cfg(unix)]
                {
                    let (_, observed) =
                        observe_member_connection(&configuration, &configuration.resolve()?)
                            .await?;
                    verify_selected_binding(Some(&reader.binding), &observed)?;
                }
                let response = reader.reader.execute(request.clone(), deadline).await;
                response.map_err(|error| {
                    #[cfg(unix)]
                    if error == ClientError::MemberCredentialRejected {
                        return Failure::MemberConnection(error);
                    }
                    Failure::TaskWaitReportsRead {
                        error,
                        command: command.clone(),
                    }
                })
            },
        )
        .await
    };
    if args.tasks.is_empty() {
        let mut has_open = open.ok_or(Failure::OpenTaskWaitUnsupported)?;
        let after = args.open_wait_after(&args.actor)?;
        let command = args.open_wait_command(args.after.as_deref(), json);
        let mut request = azami_client::formation_entry::ReadOpenTaskWait {
            after,
            progress: args.progress,
            hold_ms: azami_client::formation_entry::WAIT_HOLD_MS,
            ..Default::default()
        };
        if let Some(Ok(checkpoint)) = &checkpoint {
            checkpoint.apply(&mut request);
        }
        let request = ReadCommand::from(request);
        let reply = poll_task_reports(deadline, async || {
            let step = read(request.clone(), &args, command.clone());
            let ReadResult::OpenWait(reply) =
                wait_report_step(deadline, true, command.clone(), Box::pin(step)).await?
            else {
                return Err(Failure::MemberConnection(ClientError::ProtocolIncompatible));
            };
            has_open = reply.has_open_tasks;
            Ok(if reply.report.as_option().is_some() {
                WaitNext::Match(reply)
            } else {
                WaitNext::Idle {
                    server_waits: reply.held,
                    sweep_delay: None,
                    command: command.clone(),
                }
            })
        })
        .await
        .map_err(|error| match error {
            Failure::TaskWaitTimeout { .. } => args.open_wait_timeout(Some(has_open), json),
            Failure::TaskWaitReportsRead { error, .. } if error.code() == "run_actor_required" => {
                args.open_wait_failure(Failure::OpenTaskWaitCoordinator)
            }
            other => args.open_wait_failure(other),
        })?;
        *pending = open_wait_checkpoint::update(checkpoint, &reply);
        return args.write_open_match(*reply, output, json, language);
    }
    let mut state = azami_cli::task_wait::TaskWaitState::new(args)?;
    let matched = run_task_wait_batches(
        &mut state,
        batch_size,
        deadline,
        json,
        language,
        async |request, args, command| match read(ReadCommand::from(request), args, command).await?
        {
            ReadResult::WaitBatch(batch) => Ok(*batch),
            _ => Err(Failure::MemberConnection(ClientError::ProtocolIncompatible)),
        },
    )
    .await?;
    let request = azami_client::ListAssignmentReportsRequest {
        run_id: state.args.actor.run.clone(),
        assignment_id: matched.task_id.clone(),
        page_token: matched.previous_sequence.to_string(),
        page_size: 1,
        ..Default::default()
    };
    let command = state.repeat_command();
    let response = task_wait_step(
        deadline,
        read(ReadCommand::from(request), &state.args, command.clone()),
        tokio::signal::ctrl_c(),
        command,
    )
    .await
    .map_err(|error| state.failure(error))?;
    let ReadResult::TaskReports(page) = response else {
        return Err(state.failure(Failure::MemberConnection(ClientError::ProtocolIncompatible)));
    };
    let report = page
        .reports
        .into_iter()
        .next()
        .filter(|report| {
            report.assignment_id == matched.task_id
                && report.sequence == matched.sequence
                && report.report_id == matched.report_id
        })
        .ok_or_else(|| {
            state.failure(Failure::MemberConnection(ClientError::ProtocolIncompatible))
        })?;
    state.accept_match(&matched);
    state.write_match(&matched, report.body.as_deref(), output, json, language)
}

async fn run_task_wait_batches(
    state: &mut azami_cli::task_wait::TaskWaitState,
    batch_size: usize,
    deadline: tokio::time::Instant,
    json: bool,
    language: azami_cli::Language,
    mut read: impl AsyncFnMut(
        azami_client::formation_entry::ReadWaitReportBatch,
        &azami_cli::task_wait::TaskWaitArgs,
        String,
    ) -> Result<azami_client::formation_entry::WaitReportBatch, Failure>,
) -> Result<azami_cli::task_wait::TaskProgress, Failure> {
    use azami_client::formation_entry::{
        WAIT_HOLD_MS, WaitReportRejection, wait_report_visit_result::Outcome,
    };

    let can_hold = batch_size == azami_client::formation_entry::WAIT_BATCH_SIZE
        && state.args.tasks.len() <= batch_size;
    let idle_hold_ms = if can_hold { WAIT_HOLD_MS } else { 0 };
    let mut hold_ms = idle_hold_ms;
    let mut polling = TaskWaitPolling::new(state.args.tasks.len());
    let mut delay = std::time::Duration::ZERO;
    poll_task_reports(deadline, async || {
        let mut request = state.batch_request(batch_size);
        request.hold_ms = std::mem::take(&mut hold_ms);
        let command = state.repeat_command();
        let work = read(request.clone(), &state.args, command.clone());
        let batch = wait_report_step(deadline, request.hold_ms != 0, command, Box::pin(work))
            .await
            .map_err(|error| state.failure(error))?;
        if !valid_wait_batch(&request, &batch) {
            return Err(state.failure(Failure::MemberConnection(ClientError::ProtocolIncompatible)));
        }
        for visit in batch.visits {
            let page = match visit.outcome {
                Some(Outcome::Page(page)) => page,
                Some(Outcome::Rejection(reason)) => {
                    let error = match reason.as_known() {
                        Some(WaitReportRejection::Denied) => Failure::TaskWaitReportsRead {
                            error: azami_client::formation_entry::wait_report_denied(),
                            command: state.repeat_command(),
                        },
                        Some(WaitReportRejection::InvalidPosition) => Failure::InvalidArguments,
                        Some(WaitReportRejection::PageTooLarge) => Failure::ResourceExhausted {
                            retry_command: "azami task wait --help".into(),
                        },
                        _ => Failure::MemberConnection(ClientError::ProtocolIncompatible),
                    };
                    return Err(state.rejected(error));
                }
                None => unreachable!("validated batch visit"),
            };
            let previous = state.cursor();
            if let Some(matched) = state
                .consume(*page, io::stderr().lock(), json, language)
                .map_err(|error| state.failure(error))?
            {
                return Ok(WaitNext::Match(matched));
            }
            let active = state.has_unread_pages() || state.cursor() != previous;
            let visit_delay = polling.delay(active);
            if active {
                delay = std::time::Duration::ZERO;
            } else {
                delay = delay.saturating_add(visit_delay);
            }
        }
        if state.at_sweep_boundary() && !delay.is_zero() {
            let sweep_delay = std::mem::take(&mut delay);
            hold_ms = idle_hold_ms;
            return Ok(WaitNext::Idle {
                server_waits: can_hold && (request.hold_ms == 0 || batch.held),
                sweep_delay: Some(sweep_delay),
                command: state.repeat_command(),
            });
        }
        Ok(WaitNext::Poll)
    })
    .await
    .map_err(|error| match error {
        Failure::TaskWaitTimeout { .. } | Failure::TaskWaitInterrupted => state.failure(error),
        other => other,
    })
}

struct TaskWaitReader {
    reader: TaskWaitChannel,
    #[cfg(unix)]
    binding: MemberConnectionBinding,
}

enum TaskWaitChannel {
    #[cfg(not(unix))]
    Independent(Box<azami_client::ReportReader>),
    #[cfg(unix)]
    Prepared(Box<azami_client::formation_entry::PreparedReportReader>),
}

impl TaskWaitChannel {
    async fn execute(
        &self,
        command: azami_client::formation_entry::execute_formation_entry_request::Command,
        deadline: tokio::time::Instant,
    ) -> Result<azami_client::formation_entry::execute_formation_entry_response::Result, ClientError>
    {
        #[cfg(not(unix))]
        use azami_client::formation_entry::{
            execute_formation_entry_request::Command,
            execute_formation_entry_response::Result as Reply,
        };
        #[cfg(not(unix))]
        let _ = deadline;
        match self {
            #[cfg(unix)]
            Self::Prepared(reader) => reader.read_wait(command, deadline).await,
            #[cfg(not(unix))]
            Self::Independent(reader) => match command {
                Command::ReadTask(request) => reader
                    .read(*request)
                    .await
                    .map(|page| Reply::TaskReports(Box::new(page))),
                Command::ReadWaitBatch(request) => Self::independent_batch(reader, *request)
                    .await
                    .map(|batch| Reply::WaitBatch(Box::new(batch))),
                _ => Err(ClientError::ProtocolIncompatible),
            },
        }
    }

    #[cfg(not(unix))]
    async fn independent_batch(
        reader: &azami_client::ReportReader,
        request: azami_client::formation_entry::ReadWaitReportBatch,
    ) -> Result<azami_client::formation_entry::WaitReportBatch, ClientError> {
        use azami_client::formation_entry::{
            WaitReportBatch, WaitReportVisitResult, wait_report_visit_result::Outcome,
        };
        let visit = request
            .visits
            .into_iter()
            .next()
            .ok_or(ClientError::ProtocolIncompatible)?;
        let page = reader
            .read(azami_client::ListAssignmentReportsRequest {
                run_id: request.team_id,
                assignment_id: visit.task_id.clone(),
                page_token: visit.page_token,
                page_size: 100,
                ..Default::default()
            })
            .await?;
        Ok(WaitReportBatch {
            visits: vec![WaitReportVisitResult {
                task_id: visit.task_id,
                outcome: Some(Outcome::Page(Box::new(page))),
                ..Default::default()
            }],
            ..Default::default()
        })
    }
}

// Validate the entire response before advancing a cursor or printing an observation.
fn valid_wait_batch(
    request: &azami_client::formation_entry::ReadWaitReportBatch,
    batch: &azami_client::formation_entry::WaitReportBatch,
) -> bool {
    use azami_client::formation_entry::wait_report_visit_result::Outcome;
    !batch.visits.is_empty()
        && batch.visits.len() <= request.visits.len()
        && batch
            .visits
            .iter()
            .zip(&request.visits)
            .enumerate()
            .all(|(index, (visit, expected))| {
                if visit.task_id != expected.task_id {
                    return false;
                }
                match &visit.outcome {
                    Some(Outcome::Page(page)) => {
                        let mut previous = expected.page_token.parse().unwrap_or(0);
                        page.reports.iter().all(|report| {
                            let valid = report.assignment_id == expected.task_id
                                && report.sequence > previous;
                            previous = report.sequence;
                            valid
                        }) && (page.next_page_token.is_empty()
                            || (!page.reports.is_empty()
                                && page.next_page_token.parse() == Ok(previous)))
                    }
                    Some(Outcome::Rejection(reason)) => {
                        index + 1 == batch.visits.len() && reason.as_known().is_some()
                    }
                    None => false,
                }
            })
}

/// Distribute the idle delay over targets so one sweep takes at most five
/// seconds (excluding RPC time). Fresh observations resume fast polling.
struct TaskWaitPolling {
    delay: std::time::Duration,
    maximum: std::time::Duration,
}

impl TaskWaitPolling {
    fn new(targets: usize) -> Self {
        Self {
            delay: std::time::Duration::ZERO,
            maximum: std::time::Duration::from_nanos(5_000_000_000 / targets.max(1) as u64),
        }
    }

    fn delay(&mut self, active: bool) -> std::time::Duration {
        self.delay = if active {
            std::time::Duration::ZERO
        } else {
            (self.delay * 2)
                .max(std::time::Duration::from_millis(250))
                .min(self.maximum)
        };
        self.delay
    }
}

/// Retry only transient preparation/read failures. A stale cached token gets
/// one verified renewal; a newly issued token or binding rejection is final.
async fn task_wait_read<C, T>(
    cached: &mut Option<C>,
    deadline: tokio::time::Instant,
    command: &str,
    mut prepare: impl AsyncFnMut() -> Result<C, Failure>,
    read: impl AsyncFn(&C) -> Result<T, Failure>,
) -> Result<T, Failure> {
    let mut may_renew = cached.is_some();
    let mut retry = TaskWaitPolling::new(1);
    let mut reader_gated = false;
    while tokio::time::Instant::now() < deadline {
        let attempt = async {
            if let Some(client) = cached.as_ref() {
                read(client).await.map(Some)
            } else {
                *cached = Some(observe_server_response(prepare()).await?);
                Ok(None)
            }
        };
        let Ok(result) = tokio::time::timeout_at(deadline, attempt).await else {
            break;
        };
        match result {
            Ok(Some(value)) => return Ok(value),
            Ok(None) => {
                reader_gated = false;
                continue;
            }
            Err(Failure::TaskWaitTimeout { .. }) => break,
            Err(Failure::TaskWaitReportsRead {
                error:
                    ClientError::FormationIssuerChanged | ClientError::FormationReportReaderExpired,
                ..
            }) => {
                *cached = None;
            }
            Err(Failure::TaskWaitReportsRead {
                error: ClientError::MemberCredentialRejected,
                ..
            }) if may_renew => {
                may_renew = false;
                *cached = None;
            }
            Err(failure)
                if match failure {
                    Failure::MemberPreparationTimedOut { .. }
                    | Failure::MemberConnection(ClientError::MemberBinding(
                        MemberBindingFailure::ObservationMissing,
                    )) => true,
                    Failure::MemberConnection(error)
                    | Failure::TaskWaitReportsRead { error, .. } => error.retry_safe(),
                    _ => false,
                } =>
            {
                reader_gated |= matches!(
                    failure,
                    Failure::MemberConnection(
                        ClientError::LedgerReaderUnavailable
                            | ClientError::LedgerReaderDeadlineExceeded,
                    ) | Failure::TaskWaitReportsRead {
                        error: ClientError::LedgerReaderUnavailable
                            | ClientError::LedgerReaderDeadlineExceeded,
                        ..
                    }
                );
                *cached = None;
                may_renew = false;
                observe_server_response(tokio::time::sleep_until(
                    (tokio::time::Instant::now() + retry.delay(false)).min(deadline),
                ))
                .await;
            }
            Err(error) => return Err(error),
        }
    }
    if reader_gated {
        Err(Failure::TaskWaitReportsRead {
            error: ClientError::LedgerReaderDeadlineExceeded,
            command: command.to_owned(),
        })
    } else {
        Err(Failure::task_wait_timeout(command.to_owned()))
    }
}

enum WaitNext<T> {
    Match(T),
    Poll,
    Idle {
        server_waits: bool,
        sweep_delay: Option<std::time::Duration>,
        command: String,
    },
}

async fn poll_task_reports<T>(
    deadline: tokio::time::Instant,
    mut visit: impl AsyncFnMut() -> Result<WaitNext<T>, Failure>,
) -> Result<T, Failure> {
    let mut polling = TaskWaitPolling::new(1);
    loop {
        match visit().await? {
            WaitNext::Match(report) => return Ok(report),
            WaitNext::Poll
            | WaitNext::Idle {
                server_waits: true, ..
            } => {}
            WaitNext::Idle {
                sweep_delay,
                command,
                ..
            } => {
                let delay = sweep_delay.unwrap_or_else(|| polling.delay(false));
                task_wait_step(
                    deadline,
                    async {
                        tokio::time::sleep(delay).await;
                        Ok(())
                    },
                    tokio::signal::ctrl_c(),
                    command,
                )
                .await?;
            }
        }
    }
}

async fn wait_report_step<T>(
    deadline: tokio::time::Instant,
    held: bool,
    command: String,
    read: impl Future<Output = Result<T, Failure>>,
) -> Result<T, Failure> {
    task_wait_step(
        deadline,
        async {
            if held {
                read.await
            } else {
                observe_server_response(read).await
            }
        },
        tokio::signal::ctrl_c(),
        command,
    )
    .await
}

#[cfg(any(test, unix))]
fn task_wait_preparation_failure(error: Failure, wait_deadline: tokio::time::Instant) -> Failure {
    let limited_by_wait = match &error {
        Failure::MemberPreparationTimedOut { deadline }
        | Failure::MemberConnection(ClientError::WaitPreparationDeadlineExceeded(deadline)) => {
            *deadline == wait_deadline.into_std()
        }
        _ => false,
    };
    if limited_by_wait {
        Failure::task_wait_timeout("azami task wait --help".into())
    } else {
        error
    }
}

async fn task_wait_step<T>(
    deadline: tokio::time::Instant,
    work: impl std::future::Future<Output = Result<T, Failure>>,
    interrupt: impl std::future::Future<Output = std::io::Result<()>>,
    command: String,
) -> Result<T, Failure> {
    tokio::select! {
        biased;
        _ = interrupt => Err(Failure::TaskWaitInterrupted),
        result = work => result,
        () = tokio::time::sleep_until(deadline) => Err(Failure::task_wait_timeout(command)),
    }
}

#[cfg(test)]
mod task_wait_deadline_tests {
    use super::*;
    use std::cell::Cell;
    use std::time::Duration;

    #[tokio::test(start_paused = true)]
    async fn idle_held_wait_paces_from_the_initial_batch() {
        use azami_cli::task_wait::{TaskWaitArgs, TaskWaitState};
        use azami_client::formation_entry::{
            ReadWaitReportBatch, WAIT_BATCH_SIZE, WaitReportBatch, WaitReportVisitResult,
            wait_report_visit_result::Outcome,
        };

        let mut state = TaskWaitState::new(TaskWaitArgs {
            actor: azami_cli::MemberArgs {
                run: "run:test".into(),
                as_member: "lead".into(),
            },
            tasks: vec!["task:one".into()],
            timeout: 15,
            progress: false,
            after: None,
        })
        .unwrap();
        let start = tokio::time::Instant::now();
        let deadline = start + Duration::from_millis(14_500);
        let mut requests = Vec::new();
        let wait = run_task_wait_batches(
            &mut state,
            WAIT_BATCH_SIZE,
            deadline,
            false,
            Language::English,
            async |request: ReadWaitReportBatch, _, _| {
                requests.push((start.elapsed(), request.hold_ms));
                tokio::time::sleep(Duration::from_millis(request.hold_ms.into())).await;
                Ok(WaitReportBatch {
                    held: true,
                    visits: vec![WaitReportVisitResult {
                        task_id: request.visits[0].task_id.clone(),
                        outcome: Some(Outcome::Page(Box::default())),
                        ..Default::default()
                    }],
                    ..Default::default()
                })
            },
        );
        let result = SERVER_WAIT_NOTICE
            .scope(
                ServerWaitNotice {
                    language: Language::English,
                    shown: Cell::new(false),
                },
                async {
                    let result = wait.await;
                    assert!(
                        !SERVER_WAIT_NOTICE.with(|notice| notice.shown.get()),
                        "an intentional report hold must stay quiet"
                    );
                    result
                },
            )
            .await;
        assert_eq!(result.unwrap_err().report().code, "task_wait_timeout");
        assert_eq!(
            requests,
            [
                (Duration::ZERO, 5_000),
                (Duration::from_secs(5), 5_000),
                (Duration::from_secs(10), 5_000),
            ]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn idle_batch_wait_visits_all_targets_within_five_seconds() {
        use azami_cli::task_wait::{TaskWaitArgs, TaskWaitState};
        use azami_client::formation_entry::{
            ReadWaitReportBatch, WAIT_BATCH_SIZE, WaitReportBatch, WaitReportVisitResult,
            wait_report_visit_result::Outcome,
        };

        for count in [1, 8, 9, 17] {
            let mut state = TaskWaitState::new(TaskWaitArgs {
                actor: azami_cli::MemberArgs {
                    run: "run:test".into(),
                    as_member: "lead".into(),
                },
                tasks: Vec::from_fn(count, |i| format!("task:{i}")),
                timeout: 26,
                progress: false,
                after: None,
            })
            .unwrap();
            let started = tokio::time::Instant::now();
            let deadline = started + Duration::from_secs(26);
            let mut last_visits = vec![None; count];
            let mut next = 0;
            let mut sweeps = 0;
            let mut longest_interval = Duration::ZERO;
            let result = run_task_wait_batches(
                &mut state,
                WAIT_BATCH_SIZE,
                deadline,
                true,
                Language::English,
                async |request: ReadWaitReportBatch, _, _| {
                    let now = tokio::time::Instant::now();
                    assert_eq!(request.visits.len(), (count - next).min(WAIT_BATCH_SIZE));
                    let mut visits = Vec::new();
                    for visit in request.visits {
                        assert_eq!(visit.task_id, format!("task:{next}"));
                        if let Some(previous) = last_visits[next].replace(now) {
                            let elapsed = now - previous;
                            assert!(
                                elapsed <= Duration::from_secs(5),
                                "{count} Tasks, target {next}: {elapsed:?}"
                            );
                            longest_interval = longest_interval.max(elapsed);
                        }
                        next += 1;
                        visits.push(WaitReportVisitResult {
                            task_id: visit.task_id,
                            outcome: Some(Outcome::Page(Box::default())),
                            ..Default::default()
                        });
                    }
                    if next == count {
                        next = 0;
                        sweeps += 1;
                    }
                    Ok(WaitReportBatch {
                        visits,
                        ..Default::default()
                    })
                },
            )
            .await;
            assert_eq!(result.unwrap_err().report().code, "task_wait_timeout");
            assert_eq!(tokio::time::Instant::now(), deadline);
            assert_eq!(next, 0);
            assert!(sweeps >= 6, "{count} Tasks: {sweeps} sweeps");
            assert!(longest_interval >= Duration::from_millis(4900));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn idle_eight_target_wait_reuses_credentials_and_bounds_calls() {
        let started = tokio::time::Instant::now();
        let deadline = started + Duration::from_secs(300);
        let preparations = Cell::new(0);
        let reads = Cell::new(0);
        let mut cached = None;
        let mut polling = TaskWaitPolling::new(8);
        let mut visits = [started; 8];
        let mut target = 0;
        while tokio::time::Instant::now() < deadline {
            task_wait_read(
                &mut cached,
                deadline,
                "retry",
                async || {
                    preparations.set(preparations.get() + 1);
                    Ok(())
                },
                async |_: &()| {
                    reads.set(reads.get() + 1);
                    Ok(())
                },
            )
            .await
            .unwrap();
            let now = tokio::time::Instant::now();
            assert!(now.duration_since(visits[target]) <= Duration::from_secs(5));
            visits[target] = now;
            target = (target + 1) % 8;
            tokio::time::sleep(polling.delay(false)).await;
        }
        assert_eq!(preparations.get(), 1);
        assert_eq!(reads.get(), 481);
        // One Worker handshake, prepare, exchange, report handshake; one RPC
        // per page thereafter. There is no per-poll credential exchange.
        assert_eq!(reads.get() + 4 * preparations.get(), 485);
        assert_eq!(polling.delay(true), Duration::ZERO);
    }

    #[tokio::test(start_paused = true)]
    async fn long_history_with_empty_targets_observes_result_within_five_seconds() {
        use azami_cli::task_wait::{TaskWaitArgs, TaskWaitState};
        use azami_client::{AssignmentReport, ListAssignmentReportsResponse, ReportKind};

        let mut state = TaskWaitState::new(TaskWaitArgs {
            actor: azami_cli::MemberArgs {
                run: "run:test".into(),
                as_member: "lead".into(),
            },
            tasks: Vec::from_fn(8, |i| format!("task:{i}")),
            timeout: 30,
            progress: false,
            after: Some(
                r#"{"version":1,"run":"run:test","member":"lead","consumed":{"task:0":150}}"#
                    .into(),
            ),
        })
        .unwrap();
        let mut polling = TaskWaitPolling::new(8);
        let started = tokio::time::Instant::now();
        let arrival = started + Duration::from_secs(8);
        let mut history_positions = Vec::new();
        let mut idle_delays = Vec::new();
        loop {
            let batch = state.batch_request(1);
            let request = &batch.visits[0];
            // A bounded RPC cost advances virtual time even during fast draining.
            tokio::time::sleep(Duration::from_millis(1)).await;
            let now = tokio::time::Instant::now();
            assert!(now - started < Duration::from_secs(30));
            let mut page = ListAssignmentReportsResponse::default();
            if request.task_id == "task:0" {
                let offset = if request.page_token.is_empty() {
                    0
                } else {
                    request.page_token.parse::<u64>().unwrap()
                };
                history_positions.push(offset);
                let length = if now >= arrival { 151 } else { 150 };
                let end = (offset + 50).min(length);
                page.reports = (offset..end)
                    .map(|index| AssignmentReport {
                        assignment_id: "task:0".into(),
                        member_id: "member:one".into(),
                        report_id: format!("report:{index}"),
                        sequence: index + 1,
                        kind: if index == 150 {
                            ReportKind::Result
                        } else {
                            ReportKind::Progress
                        }
                        .into(),
                        ..Default::default()
                    })
                    .collect();
                if end < length {
                    page.next_page_token = end.to_string();
                }
            }
            let previous = state.cursor();
            if let Some(matched) = state
                .consume(page, io::sink(), true, Language::Japanese)
                .unwrap()
            {
                assert_eq!(matched.report_id, "report:150");
                eprintln!("virtual detection delay: {:?}", now - arrival);
                assert!(
                    now - arrival <= Duration::from_secs(5),
                    "detection delay: {:?}",
                    now - arrival
                );
                break;
            }
            let delay = polling.delay(state.has_unread_pages() || state.cursor() != previous);
            if !delay.is_zero() {
                idle_delays.push(delay);
            }
            tokio::time::sleep(delay).await;
        }
        assert!(history_positions.len() > 4);
        assert_eq!(&history_positions[..3], &[0, 50, 100]);
        assert!(history_positions[3..].iter().all(|&offset| offset == 150));
        assert!(idle_delays.starts_with(&[250, 500, 625].map(Duration::from_millis)));
        assert!(
            idle_delays[2..]
                .iter()
                .all(|&delay| delay == Duration::from_millis(625))
        );
    }

    #[test]
    fn late_progress_resets_idle_backoff_and_keeps_task_positions_independent() {
        use azami_cli::task_wait::{TaskWaitArgs, TaskWaitState};
        use azami_client::{AssignmentReport, ListAssignmentReportsResponse, ReportKind};

        let mut state = TaskWaitState::new(TaskWaitArgs {
            actor: azami_cli::MemberArgs {
                run: "run:test".into(),
                as_member: "lead".into(),
            },
            tasks: vec!["task:a".into(), "task:b".into()],
            timeout: 30,
            progress: false,
            after: None,
        })
        .unwrap();
        let mut polling = TaskWaitPolling::new(2);
        let mut poll = |task: &str, token: &str, progress: Option<u64>, next: &str| {
            let batch = state.batch_request(1);
            let request = &batch.visits[0];
            assert_eq!(request.task_id, task);
            assert_eq!(request.page_token, token);
            let reports = progress
                .map(|sequence| AssignmentReport {
                    assignment_id: task.into(),
                    report_id: format!("report:{sequence}"),
                    sequence,
                    kind: ReportKind::Progress.into(),
                    ..Default::default()
                })
                .into_iter()
                .collect();
            let previous = state.cursor();
            let matched = state
                .consume(
                    ListAssignmentReportsResponse {
                        reports,
                        next_page_token: next.into(),
                        ..Default::default()
                    },
                    io::sink(),
                    true,
                    Language::English,
                )
                .unwrap();
            assert!(matched.is_none(), "progress alone must not end the wait");
            polling.delay(state.has_unread_pages() || state.cursor() != previous)
        };

        // Interleave two different histories throughout their initial traversal.
        assert_eq!(poll("task:a", "", Some(3), "3"), Duration::ZERO);
        assert_eq!(poll("task:b", "", Some(7), "7"), Duration::ZERO);
        assert_eq!(poll("task:a", "3", Some(11), ""), Duration::ZERO);
        assert_eq!(poll("task:b", "7", Some(27), ""), Duration::ZERO);
        assert_eq!(poll("task:a", "11", None, ""), Duration::from_millis(250));
        assert_eq!(poll("task:b", "27", None, ""), Duration::from_millis(500));

        // New progress resets backoff without completing the wait. The other
        // target keeps its old position until it observes its own new page.
        assert_eq!(poll("task:a", "11", Some(31), ""), Duration::ZERO);
        assert_eq!(poll("task:b", "27", None, ""), Duration::from_millis(250));
        assert_eq!(poll("task:a", "31", None, ""), Duration::from_millis(500));
        assert_eq!(poll("task:b", "27", Some(42), ""), Duration::ZERO);
        assert_eq!(poll("task:a", "31", None, ""), Duration::from_millis(250));
        assert_eq!(poll("task:b", "42", None, ""), Duration::from_millis(500));
    }

    #[tokio::test(start_paused = true)]
    async fn transient_preparation_and_server_replacement_retry_within_deadline() {
        let attempts = Cell::new(0);
        let reads = Cell::new(0);
        let mut cached = None;
        let started = tokio::time::Instant::now();
        let deadline = started + Duration::from_secs(30);
        let value = task_wait_step(
            deadline,
            task_wait_read(
                &mut cached,
                deadline,
                "retry",
                async || {
                    attempts.set(attempts.get() + 1);
                    match attempts.get() {
                        1 | 3 => Err(Failure::MemberConnection(ClientError::Unavailable)),
                        2 => Err(Failure::MemberPreparationTimedOut {
                            deadline: deadline.into_std(),
                        }),
                        _ => Ok(()),
                    }
                },
                async |_: &()| {
                    reads.set(reads.get() + 1);
                    if reads.get() == 1 {
                        Err(Failure::TaskWaitReportsRead {
                            error: ClientError::Unavailable,
                            command: "retry".into(),
                        })
                    } else {
                        Ok(42)
                    }
                },
            ),
            std::future::pending(),
            "retry".into(),
        )
        .await
        .unwrap();
        assert_eq!(value, 42);
        assert_eq!(attempts.get(), 5);
        assert_eq!(reads.get(), 2);
        assert_eq!(started.elapsed(), Duration::from_millis(3750));
    }

    #[tokio::test(start_paused = true)]
    async fn server_replacement_renews_stale_cached_token_and_continues() {
        let mut cached = Some(0);
        let preparations = Cell::new(0);
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        let result = task_wait_read(
            &mut cached,
            deadline,
            "retry",
            async || {
                preparations.set(preparations.get() + 1);
                Ok(1)
            },
            async |generation: &u8| {
                if *generation == 0 {
                    Err(Failure::TaskWaitReportsRead {
                        error: ClientError::MemberCredentialRejected,
                        command: "retry".into(),
                    })
                } else {
                    Ok(42)
                }
            },
        )
        .await
        .unwrap();
        assert_eq!(result, 42);
        assert_eq!(preparations.get(), 1);
        assert_eq!(cached, Some(1));
    }

    #[tokio::test(start_paused = true)]
    async fn cached_token_renews_once_but_binding_or_new_token_rejection_stops() {
        for binding_rejected in [false, true] {
            let attempts = Cell::new(0);
            let reads = Cell::new(0);
            let mut cached = Some(());
            let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
            let result = task_wait_read(
                &mut cached,
                deadline,
                "retry",
                async || {
                    attempts.set(attempts.get() + 1);
                    if binding_rejected {
                        Err(Failure::MemberConnection(
                            ClientError::MemberCredentialRejected,
                        ))
                    } else {
                        Ok(())
                    }
                },
                async |_: &()| {
                    reads.set(reads.get() + 1);
                    Err::<(), _>(Failure::TaskWaitReportsRead {
                        error: ClientError::MemberCredentialRejected,
                        command: "retry".into(),
                    })
                },
            )
            .await;
            assert!(result.is_err());
            assert_eq!(attempts.get(), 1);
            assert_eq!(reads.get(), if binding_rejected { 1 } else { 2 });
        }
    }

    #[tokio::test(start_paused = true)]
    async fn slow_server_response_notices_once_and_idle_wait_has_no_notice() {
        SERVER_WAIT_NOTICE
            .scope(
                ServerWaitNotice {
                    language: Language::English,
                    shown: Cell::new(false),
                },
                async {
                    let shown = || SERVER_WAIT_NOTICE.with(|notice| notice.shown.get());
                    observe_server_response(tokio::time::sleep(Duration::from_millis(100))).await;
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    assert!(!shown(), "idle report wait stays quiet");
                    observe_server_response(async {
                        tokio::time::sleep(Duration::from_millis(999)).await;
                        assert!(!shown());
                        tokio::time::sleep(Duration::from_millis(2)).await;
                        assert!(
                            shown(),
                            "notice appears while the first slow request is pending"
                        );
                    })
                    .await;
                    assert!(shown());
                    observe_server_response(tokio::time::sleep(Duration::from_secs(2))).await;
                },
            )
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn task_wait_notices_slow_reader_recovery() {
        let reads = Cell::new(0);
        let mut cached = Some(());
        let start = tokio::time::Instant::now();
        SERVER_WAIT_NOTICE
            .scope(
                ServerWaitNotice {
                    language: Language::English,
                    shown: Cell::new(false),
                },
                async {
                    task_wait_read(
                        &mut cached,
                        start + Duration::from_secs(5),
                        "retry",
                        async || {
                            tokio::time::sleep(Duration::from_millis(1100)).await;
                            assert!(SERVER_WAIT_NOTICE.with(|notice| notice.shown.get()));
                            Ok(())
                        },
                        async |_: &()| {
                            reads.set(reads.get() + 1);
                            if reads.get() == 1 {
                                Err(Failure::TaskWaitReportsRead {
                                    error: ClientError::FormationIssuerChanged,
                                    command: "retry".into(),
                                })
                            } else {
                                Ok(())
                            }
                        },
                    )
                    .await
                    .unwrap();
                },
            )
            .await;
        assert_eq!(reads.get(), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn wait_preserves_reader_gate_at_the_overall_deadline() {
        for error in [
            ClientError::LedgerReaderUnavailable,
            ClientError::LedgerReaderDeadlineExceeded,
        ] {
            let started = tokio::time::Instant::now();
            let deadline = started + Duration::from_millis(350);
            let mut cached: Option<()> = None;
            let result = task_wait_step(
                deadline,
                task_wait_read(
                    &mut cached,
                    deadline,
                    "retry",
                    async || Err(Failure::MemberConnection(error)),
                    async |_: &()| Ok(()),
                ),
                std::future::pending(),
                "retry".into(),
            )
            .await
            .unwrap_err();
            assert!(matches!(result, Failure::TaskWaitReportsRead {
                error: ClientError::LedgerReaderDeadlineExceeded,
                command,
            } if command == "retry"));
            assert_eq!(started.elapsed(), Duration::from_millis(350));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn wait_clears_the_reader_gate_after_successful_renewal() {
        let started = tokio::time::Instant::now();
        let deadline = started + Duration::from_millis(350);
        let renewed = Cell::new(false);
        let mut cached = Some(());
        let result = task_wait_step(
            deadline,
            task_wait_read(
                &mut cached,
                deadline,
                "retry",
                async || {
                    assert!(!renewed.replace(true));
                    Ok(())
                },
                async |_: &()| {
                    if renewed.get() {
                        std::future::pending::<Result<(), Failure>>().await
                    } else {
                        Err(Failure::TaskWaitReportsRead {
                            error: ClientError::LedgerReaderUnavailable,
                            command: "retry".into(),
                        })
                    }
                },
            ),
            std::future::pending(),
            "retry".into(),
        )
        .await
        .unwrap_err();
        assert!(renewed.get());
        assert!(matches!(result, Failure::TaskWaitTimeout { .. }));
        assert_eq!(started.elapsed(), Duration::from_millis(350));
    }

    #[tokio::test(start_paused = true)]
    async fn unavailable_preparation_expires_at_original_deadline() {
        let started = tokio::time::Instant::now();
        let mut cached: Option<()> = None;
        let calls = Cell::new(0);
        let deadline = started + Duration::from_secs(10);
        let result = task_wait_step(
            deadline,
            task_wait_read(
                &mut cached,
                deadline,
                "retry",
                async || {
                    calls.set(calls.get() + 1);
                    Err(Failure::MemberConnection(ClientError::Unavailable))
                },
                async |_: &()| Ok(()),
            ),
            std::future::pending(),
            "retry".into(),
        )
        .await;
        assert!(matches!(result, Err(Failure::TaskWaitTimeout { .. })));
        assert_eq!(started.elapsed(), Duration::from_secs(10));
        assert_eq!(calls.get(), 6);
    }

    #[tokio::test(start_paused = true)]
    async fn overall_wait_deadline_classifies_a_simultaneous_preparation_timeout() {
        for local_observation in [true, false] {
            let started = tokio::time::Instant::now();
            let deadline = started + Duration::from_secs(2);
            let failure = if local_observation {
                Failure::MemberPreparationTimedOut {
                    deadline: deadline.into_std(),
                }
            } else {
                Failure::MemberConnection(ClientError::WaitPreparationDeadlineExceeded(
                    deadline.into_std(),
                ))
            };
            let failure = task_wait_step(
                deadline,
                async {
                    tokio::time::timeout_at(deadline, std::future::pending::<()>())
                        .await
                        .map_err(|_| task_wait_preparation_failure(failure, deadline))
                },
                std::future::pending(),
                "retry wait".into(),
            )
            .await
            .unwrap_err();
            assert_eq!(failure.report().code, "task_wait_timeout");
            assert!(failure.report().retry_safe);
            assert_eq!(started.elapsed(), Duration::from_secs(2));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn delayed_poll_preserves_the_earlier_preparation_deadline() {
        for local_observation in [true, false] {
            let started = tokio::time::Instant::now();
            let earlier = started + Duration::from_secs(1);
            let overall = started + Duration::from_secs(2);
            let failure = if local_observation {
                Failure::MemberPreparationTimedOut {
                    deadline: earlier.into_std(),
                }
            } else {
                Failure::MemberConnection(ClientError::WaitPreparationDeadlineExceeded(
                    earlier.into_std(),
                ))
            };
            let wait = task_wait_step(
                overall,
                async {
                    tokio::time::timeout_at(earlier, std::future::pending::<()>())
                        .await
                        .map_err(|_| task_wait_preparation_failure(failure, overall))
                },
                std::future::pending(),
                "retry wait".into(),
            );
            tokio::pin!(wait);
            std::future::poll_fn(|cx| {
                assert!(wait.as_mut().poll(cx).is_pending());
                std::task::Poll::Ready(())
            })
            .await;
            tokio::time::advance(Duration::from_secs(3)).await;
            let failure = wait.await.unwrap_err();
            let report = failure.report();
            assert_eq!(report.code, "client_deadline_exceeded");
            assert!(!report.retry_safe);
        }
    }

    #[tokio::test]
    async fn expiry_and_interruption_cancel_pending_reads() {
        let result = task_wait_step::<()>(
            tokio::time::Instant::now(),
            std::future::pending(),
            std::future::pending(),
            "retry".into(),
        )
        .await;
        assert!(matches!(result, Err(Failure::TaskWaitTimeout { .. })));
        let result = task_wait_step::<()>(
            tokio::time::Instant::now() + std::time::Duration::from_secs(30),
            std::future::pending(),
            std::future::ready(Ok(())),
            "retry".into(),
        )
        .await;
        assert!(matches!(result, Err(Failure::TaskWaitInterrupted)));
    }
    #[tokio::test]
    async fn read_failure_is_not_a_timeout() {
        let result = task_wait_step::<()>(
            tokio::time::Instant::now() + std::time::Duration::from_secs(30),
            std::future::ready(Err(Failure::MemberConnection(
                ClientError::MemberCredentialRejected,
            ))),
            std::future::pending(),
            "retry".into(),
        )
        .await;
        assert!(matches!(
            result,
            Err(Failure::MemberConnection(
                ClientError::MemberCredentialRejected
            ))
        ));
    }
}
