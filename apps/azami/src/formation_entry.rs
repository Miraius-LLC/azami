use std::io::Write as _;

use azami_client::formation_entry::Intent;
use azami_client::formation_entry::{
    PrepareFormationEntryRequest, PreparedFormationEntry,
    execute_formation_entry_request::Command as WireCommand,
    execute_formation_entry_response::Result as WireResult,
};

use super::*;

pub(super) async fn prepare(
    actor: &MemberArgs,
    intent: Intent<'_>,
    command_id: Option<&str>,
    reconcile_only: bool,
    binding: &mut Option<MemberConnectionBinding>,
) -> Result<Option<PreparedFormationEntry>, Failure> {
    use azami_client::formation_entry::Targets;

    let configuration = MemberConfiguration::capture()?;
    let settings = configuration.resolve()?;
    let (_, selected) = configured_member_binding(&configuration.pane, &settings, binding).await?;
    let client = enrolled_worker_client(
        &selected.origin,
        settings.non_replayable_unary_deadline_ms().get(),
    )?;
    let targets = match intent.targets() {
        Targets::None | Targets::Task(None) => vec![],
        Targets::Recipient(id) | Targets::Task(Some(id)) => vec![id.to_owned()],
        Targets::Wait(tasks) => tasks.to_vec(),
    };
    let mut candidates = Vec::new();
    let use_name = team_selector_is_name(&actor.run);
    let prepared = client
        .prepare_formation_entry_with_candidates(
            PrepareFormationEntryRequest {
                version: 1,
                route: i32::from(intent.route() as u8).into(),
                team_id: if use_name {
                    String::new()
                } else {
                    actor.run.clone()
                },
                team_name: use_name.then(|| actor.run.clone()),
                pane_id: selected.pane.0.clone(),
                session_id: selected.session.0.clone(),
                target_ids: targets,
                command_id: command_id.unwrap_or_default().to_owned(),
                payload_digest: intent.payload_digest().to_vec(),
                reconcile_only,
                ..Default::default()
            },
            |ids| candidates = ids,
        )
        .await
        .map_err(|error| {
            use azami_cli::{member_selection, task_selection};
            match error.code() {
                "team_name_not_found" => Failure::TeamNameNotFound { operator: false },
                "team_name_ambiguous" => ambiguous_team_ids(candidates),
                "member_selection_no_match" => {
                    Failure::MemberSelection(member_selection::SelectionError::NoMatch)
                }
                "member_selection_ambiguous" => {
                    Failure::MemberSelection(member_selection::SelectionError::Ambiguous)
                }
                "task_selection_no_match" => {
                    Failure::TaskSelection(task_selection::SelectionError::NoMatch)
                }
                "task_selection_ambiguous" => {
                    Failure::TaskSelection(task_selection::SelectionError::Ambiguous)
                }
                _ => Failure::MemberConnection(error),
            }
        })?;
    if prepared.is_some() {
        let (_, current) =
            observe_member_connection(&configuration.pane, &configuration.resolve()?).await?;
        verify_selected_binding(Some(&selected), &current)?;
    }
    Ok(prepared)
}

pub(super) fn actor(prepared: &PreparedFormationEntry) -> Result<MemberArgs, Failure> {
    let [seat] = prepared.scope.actors.as_slice() else {
        return Err(incompatible());
    };
    Ok(MemberArgs {
        run: seat.team_id.clone(),
        as_member: seat.member_id.clone(),
    })
}

pub(super) fn incompatible() -> Failure {
    Failure::MemberConnection(ClientError::ProtocolIncompatible)
}

async fn prepare_report(
    actor: &MemberArgs,
    request: &azami_client::SubmitReportRequest,
    reconcile_only: bool,
    binding: &mut Option<MemberConnectionBinding>,
    deadline: tokio::time::Instant,
) -> Result<Option<PreparedFormationEntry>, Failure> {
    let kind = request.kind.as_known().ok_or(Failure::InvalidArguments)?;
    let mut delay = std::time::Duration::from_millis(100);
    while tokio::time::Instant::now() < deadline {
        let next = tokio::time::timeout_at(
            deadline,
            prepare(
                actor,
                Intent::TaskWrite {
                    task: Some(&request.assignment_id),
                    kind,
                    body: request.body.as_bytes(),
                },
                Some(&request.command_id),
                reconcile_only,
                binding,
            ),
        )
        .await
        .map_err(|_| Failure::MemberPreparationTimedOut)?;
        match next {
            Err(Failure::MemberConnection(
                ClientError::Unavailable | ClientError::DeadlineExceeded,
            ))
            | Err(Failure::MemberPreparationTimedOut) => {
                tokio::time::sleep_until((tokio::time::Instant::now() + delay).min(deadline)).await;
                delay = (delay * 2).min(std::time::Duration::from_secs(1));
            }
            result => return result,
        }
    }
    Err(Failure::MemberPreparationTimedOut)
}

async fn execute_report(
    mut prepared: PreparedFormationEntry,
    selected: &MemberArgs,
    request: azami_client::SubmitReportRequest,
    reconcile_only: bool,
    binding: &mut Option<MemberConnectionBinding>,
    deadline: tokio::time::Instant,
) -> Result<WireResult, ClientError> {
    let mut delay = std::time::Duration::from_millis(100);
    loop {
        let response = tokio::time::timeout_at(
            deadline,
            prepared.execute(WireCommand::from(request.clone())),
        )
        .await
        .map_err(|_| ClientError::DeadlineExceeded)?;
        match response {
            Err(ClientError::Unavailable) => {}
            result => return result,
        }
        tokio::time::sleep_until((tokio::time::Instant::now() + delay).min(deadline)).await;
        delay = (delay * 2).min(std::time::Duration::from_secs(1));
        let mut retry = request.clone();
        if reconcile_only {
            retry.assignment_id.clear();
        }
        prepared = match prepare_report(selected, &retry, reconcile_only, binding, deadline).await {
            Ok(Some(proof))
                if matches!(proof.scope.actors.as_slice(), [seat]
                    if seat.team_id == selected.run && seat.member_id == selected.as_member
                ) && proof.scope.target_ids.as_slice() == [request.assignment_id.as_str()] =>
            {
                proof
            }
            Err(
                Failure::MemberPreparationTimedOut
                | Failure::MemberConnection(ClientError::DeadlineExceeded),
            ) => {
                return Err(ClientError::DeadlineExceeded);
            }
            Err(Failure::MemberConnection(error)) if error.code() == "ledger_command_conflict" => {
                return Err(error);
            }
            _ => return Err(ClientError::OutcomeUnknown),
        };
    }
}

fn create_outcome_unknown(command_id: &str, team: Option<&str>) -> Failure {
    Failure::RunWrite {
        error: ClientError::OutcomeUnknown,
        subcommand: "assign",
        command_id: Some(command_id.to_owned()),
        inspect_command: team.map(|team| {
            format!(
                "azami team show --team={}",
                azami_cli::quote_shell_word(team)
            )
        }),
    }
}

pub(super) async fn dispatch_single_task(
    command: &mut Command,
    binding: &mut Option<MemberConnectionBinding>,
    saved_input: &mut Option<String>,
    json: bool,
    language: Language,
) -> Result<bool, Failure> {
    let mut output = Vec::new();
    let (selected, recorded) = match command {
        Command::Task(TaskCommand::Create(args)) => {
            let reconcile_only = args.has_explicit_command_id() && args.actor.run.is_empty();
            let mut request = args.prepare_request();
            let Some(prepared) = prepare(
                &args.actor,
                Intent::TaskCreate {
                    recipient: &request.member_id,
                    summary: &request.summary,
                    editable_paths: &request.editable_paths,
                    acceptance: &request.acceptance_criteria,
                },
                Some(&request.command_id),
                reconcile_only,
                binding,
            )
            .await
            .map_err(|failure| match failure {
                Failure::MemberConnection(ClientError::OutcomeUnknown) => {
                    create_outcome_unknown(&request.command_id, None)
                }
                _ => failure,
            })?
            else {
                if reconcile_only {
                    return Err(create_outcome_unknown(&request.command_id, None));
                }
                return Ok(false);
            };
            let selected = actor(&prepared)?;
            request.run_id.clone_from(&selected.run);
            let id = request.command_id.clone();
            let outcome = prepared
                .execute(WireCommand::from(request))
                .await
                .map_err(|error| {
                    if error == ClientError::OutcomeUnknown {
                        return create_outcome_unknown(&id, Some(&selected.run))
                            .for_member(&selected);
                    }
                    Failure::RunWrite {
                        error,
                        subcommand: "assign",
                        command_id: Some(id.clone()),
                        inspect_command: Some(format!(
                            "azami team show --team={}",
                            azami_cli::quote_shell_word(&selected.run)
                        )),
                    }
                    .for_member(&selected)
                })?;
            let WireResult::CreatedTask(result) = outcome else {
                return Err(incompatible());
            };
            let recorded = azami_cli::write_task_create_result(
                &mut output,
                *result,
                id,
                &format!(
                    "azami team show --team={}",
                    azami_cli::quote_shell_word(&selected.run)
                ),
                json,
                language,
            )
            .map_err(|failure| failure.for_member(&selected))?;
            (selected, Some(recorded))
        }
        Command::Task(TaskCommand::Write(args)) => {
            let configuration = MemberConfiguration::capture()?;
            let settings = configuration.resolve()?;
            // Read stdin once, keeping the original bytes for confirmed legacy fallback.
            let body = azami_cli::read_report_input(io::stdin().lock())?;
            let bytes = body.len();
            let (mut request, supplied) = args.prepare_request(body);
            let kind = request.kind.as_known().ok_or(Failure::InvalidArguments)?;
            let reconcile_only = supplied && request.assignment_id.is_empty();
            let deadline = tokio::time::Instant::now()
                + std::time::Duration::from_millis(settings.unary_deadline_ms.value.get());
            let Some(prepared) =
                prepare_report(&args.actor, &request, reconcile_only, binding, deadline)
                    .await
                    .map_err(|failure| args.selection_failure(failure))?
            else {
                if reconcile_only {
                    return Err(Failure::MemberConnection(ClientError::OutcomeUnknown));
                }
                *saved_input = Some(request.body);
                return Ok(false);
            };
            let selected = actor(&prepared)?;
            let [target] = prepared.scope.target_ids.as_slice() else {
                return Err(incompatible());
            };
            let target = target.clone();
            request.assignment_id.clone_from(&target);
            let id = request.command_id.clone();
            let retry = format!(
                "azami task write --team={} --task={} --kind={} --command-id={}",
                azami_cli::quote_shell_word(&selected.run),
                azami_cli::quote_shell_word(&target),
                if kind == azami_client::ReportKind::Result {
                    "result"
                } else {
                    "progress"
                },
                azami_cli::quote_shell_word(&id),
            );
            let outcome = execute_report(
                prepared,
                &selected,
                request,
                reconcile_only,
                binding,
                deadline,
            )
            .await
            .map_err(|error| {
                let failure = match error {
                    error if error.code() == "report_body_too_large" => Failure::ReportTooLarge {
                        bytes,
                        retry_command: retry,
                    },
                    ClientError::OutcomeUnknown
                    | ClientError::DeadlineExceeded
                    | ClientError::Unavailable => Failure::ReportRetry {
                        error,
                        retry_command: retry,
                    },
                    _ => Failure::RunWrite {
                        error,
                        subcommand: "report",
                        command_id: Some(id.clone()),
                        inspect_command: Some(format!(
                            "azami task list --team={}",
                            azami_cli::quote_shell_word(&selected.run)
                        )),
                    },
                };
                failure.for_member(&selected)
            })?;
            let WireResult::WrittenTask(result) = outcome else {
                return Err(incompatible());
            };
            let recorded = azami_cli::write_task_report_result(
                &mut output,
                result.report_id,
                id,
                &selected.run,
                &target,
                (json, language),
            )
            .map_err(|failure| failure.for_member(&selected))?;
            (selected, Some(recorded))
        }
        Command::Task(TaskCommand::Reports(args)) => {
            let mut request = args.prepare_request();
            let after = if request.page_token.is_empty() {
                0
            } else {
                request
                    .page_token
                    .parse()
                    .map_err(|_| Failure::InvalidArguments)?
            };
            let Some(prepared) = prepare(
                &args.actor,
                Intent::TaskRead {
                    task: Some(&request.assignment_id),
                    after,
                    page_size: request.page_size,
                },
                None,
                false,
                binding,
            )
            .await?
            else {
                return Ok(false);
            };
            let selected = actor(&prepared)?;
            request.run_id.clone_from(&selected.run);
            let [task] = prepared.scope.target_ids.as_slice() else {
                return Err(incompatible());
            };
            request.assignment_id.clone_from(task);
            let command = format!(
                "azami task read {} --team={} --page-size={} --page-token={}",
                azami_cli::quote_shell_word(&request.assignment_id),
                azami_cli::quote_shell_word(&request.run_id),
                request.page_size,
                azami_cli::quote_shell_word(&request.page_token),
            );
            let outcome = prepared
                .execute(WireCommand::from(request))
                .await
                .map_err(|error| {
                    Failure::TaskReportsRead { error, command }.for_member(&selected)
                })?;
            let WireResult::TaskReports(result) = outcome else {
                return Err(incompatible());
            };
            azami_cli::write_task_reports(&mut output, *result, json, language)?;
            (selected, None)
        }
        _ => return Ok(false),
    };
    publish_single_task_result(
        io::stdout().lock(),
        &output,
        &selected,
        recorded.as_ref(),
        json,
    )?;
    Ok(true)
}

fn publish_single_task_result(
    mut stdout: impl Write,
    output: &[u8],
    selected: &MemberArgs,
    recorded: Option<&azami_cli::RecordedWrite>,
    json: bool,
) -> Result<(), Failure> {
    let output_failure = |error| {
        let failure = Failure::OutputFailed(error);
        match recorded {
            Some(recorded) => recorded.output_failure(failure).for_member(selected),
            None => failure,
        }
    };
    if json {
        let mut result: serde_json::Value = serde_json::from_slice(output)
            .map_err(|error| output_failure(io::Error::other(error)))?;
        result["actor"] = serde_json::json!({
            "mode": "member",
            "team_id": selected.run,
            "member_id": selected.as_member,
        });
        write_json(&mut stdout, &result).map_err(output_failure)
    } else {
        writeln!(
            stdout,
            "Member: {} | Team: {}",
            selected.as_member.escape_debug(),
            selected.run.escape_debug()
        )
        .map_err(&output_failure)?;
        stdout.write_all(output).map_err(output_failure)
    }
}

#[cfg(test)]
#[test]
fn shared_task_writes_keep_inspection_context_when_stdout_fails() {
    struct ClosedOutput;
    impl Write for ClosedOutput {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::ErrorKind::BrokenPipe.into())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    let actor = MemberArgs {
        run: "run:fixture".into(),
        as_member: "member-1".into(),
    };
    for json in [false, true] {
        let mut report = Vec::new();
        let written = azami_cli::write_task_report_result(
            &mut report,
            "report:fixture".into(),
            "report-command".into(),
            &actor.run,
            "task:fixture",
            (json, Language::English),
        )
        .unwrap();
        let mut created_output = Vec::new();
        let created = azami_cli::write_task_create_result(
            &mut created_output,
            azami_client::CreateAssignmentResponse {
                assignment_id: "task:fixture".into(),
                ..Default::default()
            },
            "create-command".into(),
            "azami team show --team='run:fixture'",
            json,
            Language::English,
        )
        .unwrap();
        for (output, recorded, id, next) in [
            (
                report,
                written,
                "report-command",
                "azami task read 'task:fixture' --team='run:fixture'",
            ),
            (
                created_output,
                created,
                "create-command",
                "azami team show --team='run:fixture'",
            ),
        ] {
            let failure =
                publish_single_task_result(ClosedOutput, &output, &actor, Some(&recorded), json)
                    .unwrap_err();
            let report = failure.report();
            assert_eq!(
                (report.code, report.exit_code, report.retry_safe),
                ("output_failed", 74, false)
            );
            assert_eq!(report.next_commands, [next]);
            assert_eq!(report.actor.unwrap()["member_id"], "member-1");
            assert!(report.message.contains(id));
        }
    }
}

pub(super) enum ContextViews {
    Status(Vec<azami_client::ReadRunStatusResponse>),
    Inbox(Vec<azami_client::ReadInboxResponse>),
}

pub(super) struct PreparedContexts {
    pub(super) actors: Vec<MemberArgs>,
    pub(super) views: ContextViews,
    pub(super) origin: String,
}

pub(super) async fn contexts(
    team: Option<&str>,
    intent: Intent<'_>,
    binding: &mut Option<MemberConnectionBinding>,
) -> Result<Option<PreparedContexts>, Failure> {
    let selector = MemberArgs {
        run: team.unwrap_or_default().into(),
        as_member: String::new(),
    };
    let Some(prepared) = prepare(&selector, intent, None, false, binding).await? else {
        return Ok(None);
    };
    let actors = prepared
        .scope
        .actors
        .iter()
        .map(|actor| MemberArgs {
            run: actor.team_id.clone(),
            as_member: actor.member_id.clone(),
        })
        .collect::<Vec<_>>();
    let scoped_team = if team.is_some_and(team_selector_is_name) {
        actors.first().ok_or_else(incompatible)?.run.clone()
    } else {
        selector.run
    };
    let request = match intent {
        Intent::TaskList { cursor } => WireCommand::from(azami_client::ReadInboxRequest {
            run_id: scoped_team,
            cursor: cursor.map(str::to_owned),
            ..Default::default()
        }),
        Intent::MemberShow | Intent::TeamShow => {
            WireCommand::from(azami_client::ReadRunStatusRequest {
                run_id: scoped_team,
                ..Default::default()
            })
        }
        _ => return Err(Failure::InvalidArguments),
    };
    let result = prepared
        .execute(request)
        .await
        .map_err(Failure::MemberConnection)?;
    let views = match (intent, result) {
        (Intent::TaskList { .. }, WireResult::TaskList(pages))
            if pages.contexts.len() == actors.len()
                && pages.contexts.iter().all(|page| {
                    page.scoped_cursors
                        || !matches!(intent, Intent::TaskList { cursor: Some(_) })
                            && page.next_after.is_none()
                }) =>
        {
            ContextViews::Inbox(pages.contexts)
        }
        (Intent::MemberShow | Intent::TeamShow, WireResult::Statuses(statuses))
            if statuses.contexts.len() == actors.len()
                && statuses
                    .contexts
                    .iter()
                    .zip(&actors)
                    .all(|(status, actor)| status.run_id == actor.run) =>
        {
            ContextViews::Status(statuses.contexts)
        }
        _ => return Err(incompatible()),
    };
    let origin = binding.as_ref().ok_or_else(incompatible)?.origin.clone();
    Ok(Some(PreparedContexts {
        actors,
        views,
        origin,
    }))
}

pub(super) async fn wait_reader(
    args: &azami_cli::task_wait::TaskWaitArgs,
    binding: &mut Option<MemberConnectionBinding>,
    expected_placement: Option<&str>,
) -> Result<
    Option<(
        MemberArgs,
        azami_client::formation_entry::PreparedReportReader,
    )>,
    Failure,
> {
    let Some(prepared) = prepare(
        &args.actor,
        Intent::TaskWait { tasks: &args.tasks },
        None,
        false,
        binding,
    )
    .await?
    else {
        return Ok(None);
    };
    let selected = actor(&prepared)?;
    if (!args.actor.run.is_empty()
        && !team_selector_is_name(&args.actor.run)
        && args.actor.run != selected.run)
        || (!args.actor.as_member.is_empty() && args.actor.as_member != selected.as_member)
    {
        return Err(Failure::MemberConnection(
            ClientError::MemberCredentialRejected,
        ));
    }
    if !prepared
        .scope
        .capabilities
        .iter()
        .any(|capability| capability == azami_client::formation_entry::WAIT_BATCH_CAPABILITY)
    {
        return Err(incompatible());
    }
    let reader = prepared
        .open_report_reader(expected_placement)
        .await
        .map_err(Failure::MemberConnection)?;
    Ok(Some((selected, reader)))
}

pub(super) fn write_prepared_scoped_read(
    prepared: PreparedContexts,
    json: bool,
    language: Language,
) -> Result<(), Failure> {
    let mut statuses;
    let mut pages;
    match prepared.views {
        ContextViews::Status(values) => {
            statuses = values.into_iter();
            pages = Vec::new().into_iter();
        }
        ContextViews::Inbox(values) => {
            statuses = Vec::new().into_iter();
            pages = values.into_iter();
        }
    }
    let mut values = Vec::new();
    let mut terminal = Vec::new();
    for actor in prepared.actors {
        let mut body = Vec::new();
        if let Some(page) = pages.next() {
            let restart = format!(
                "azami task list --team={}",
                azami_cli::quote_shell_word(&actor.run)
            );
            azami_cli::InboxArgs::render_page(page, &restart, &mut body, json, language)?;
        } else {
            let status = statuses.next().ok_or_else(incompatible)?;
            azami_cli::write_prepared_member_status(
                &prepared.origin,
                &actor,
                status,
                &mut body,
                json,
                language,
            )?;
        }
        if json {
            let mut value: serde_json::Value = serde_json::from_slice(&body)
                .map_err(|error| Failure::OutputFailed(io::Error::other(error)))?;
            value["actor"] = serde_json::json!({"mode":"member","team_id":actor.run,"member_id":actor.as_member});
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
    }
    let mut stdout = io::stdout().lock();
    if json {
        write_json(
            &mut stdout,
            &serde_json::json!({"result":{"contexts":values}}),
        )
        .map_err(Failure::OutputFailed)
    } else {
        stdout.write_all(&terminal).map_err(Failure::OutputFailed)
    }
}
