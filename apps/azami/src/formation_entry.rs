use std::io::Write as _;

use azami_client::formation_entry::Intent;
use azami_client::formation_entry::{
    FormationEntryActor, PrepareFormationEntryRequest, PrepareFormationEntryResponse,
    PreparedFormationEntry, execute_formation_entry_request::Command as WireCommand,
    execute_formation_entry_response::Result as WireResult,
};
use azami_client::team_messages::{
    LookupTeamMessage, MessageCallError, PrepareTeamMessage, SubmitTeamMessage, TeamMessageRequest,
    team_message_request::Action, team_message_response::Result as MessageResult,
};
use tokio::time::Instant;

use super::*;

async fn prepare(
    actor: &MemberArgs,
    intent: Intent<'_>,
    command_id: Option<&str>,
    reconcile_only: bool,
    binding: &mut Option<MemberConnectionBinding>,
    deadline: Instant,
) -> Result<Option<PreparedFormationEntry>, Failure> {
    prepare_entry(
        actor,
        intent,
        command_id,
        reconcile_only,
        binding,
        deadline,
        EntryPreparation::default(),
    )
    .await
}

#[cfg(all(
    any(feature = "bundled-herdr", test),
    any(target_os = "macos", target_os = "linux")
))]
async fn verify_picker_binding(
    host: &dyn azami_plugin::WorkerHost,
    origin: &MemberConnectionBinding,
    deadline: Instant,
) -> Result<(), Failure> {
    tokio::time::timeout_at(
        deadline,
        azami_worker::check_local_member_binding(host, &origin.pane, &origin.session),
    )
    .await
    .map_err(|_| Failure::MemberPreparationTimedOut {
        deadline: deadline.into_std(),
    })?
    .map_err(|reason| Failure::MemberConnection(ClientError::MemberBinding(reason)))
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[tokio::test]
async fn picker_distinguishes_missing_from_changed_member_observations() {
    use azami_plugin::{
        HostFuture, HostUnavailable, ObservationSubscription, Submission, SubmissionOutcome,
    };

    struct Host(Option<&'static str>);

    impl azami_plugin::WorkerHost for Host {
        fn observe(&self) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>> {
            unreachable!("only the point-in-time binding is checked")
        }

        fn member_binding_at<'a>(
            &'a self,
            _: &'a TargetId,
            _: Option<&'a SessionId>,
        ) -> HostFuture<'a, Result<Option<SessionId>, HostUnavailable>> {
            Box::pin(std::future::ready(Ok(self
                .0
                .map(|id| SessionId(id.into())))))
        }

        fn submit<'a>(&'a self, _: Submission<'a>) -> HostFuture<'a, SubmissionOutcome> {
            unreachable!("verification never delivers input")
        }
    }

    let binding = MemberConnectionBinding {
        origin: "http://127.0.0.1:7420".into(),
        pane: TargetId("pane".into()),
        session: SessionId("original".into()),
        owned_generation: String::new(),
    };
    let deadline = Instant::now() + std::time::Duration::from_secs(1);
    for (observed, expected) in [
        (None, MemberBindingFailure::ObservationMissing),
        (Some("replacement"), MemberBindingFailure::BindingChanged),
    ] {
        let failure = verify_picker_binding(&Host(observed), &binding, deadline).await;
        assert!(
            matches!(
                failure,
                Err(Failure::MemberConnection(ClientError::MemberBinding(reason))) if reason == expected
            ),
            "{failure:?}"
        );
    }
}

#[cfg(all(
    feature = "bundled-herdr",
    any(target_os = "macos", target_os = "linux")
))]
pub(super) async fn picker_statuses(
    client: Client,
    host: &dyn azami_plugin::WorkerHost,
    origin: &MemberConnectionBinding,
    deadline: Instant,
) -> Result<Option<Vec<(MemberArgs, azami_client::ReadRunStatusResponse)>>, Failure> {
    let intent = Intent::TeamShow;
    // The Picker already verified the opening binding in its local snapshot.
    let Some(prepared) = client
        .prepare_formation_entry_until_with_candidates(
            PrepareFormationEntryRequest {
                version: 1,
                route: i32::from(intent.route() as u8).into(),
                pane_id: origin.pane.0.clone(),
                session_id: origin.session.0.clone(),
                payload_digest: intent.payload_digest().to_vec(),
                ..Default::default()
            },
            deadline,
            |_| {},
        )
        .await
        .map_err(Failure::MemberConnection)?
    else {
        return Ok(None);
    };
    verify_picker_binding(host, origin, deadline).await?;

    let actors = prepared.scope.actors.clone();
    let result = prepared
        .execute(azami_client::ReadRunStatusRequest::default().into())
        .await
        .map_err(Failure::MemberConnection)?;
    let WireResult::Statuses(statuses) = result else {
        return Err(incompatible());
    };
    if statuses.contexts.len() != actors.len() {
        return Err(incompatible());
    }
    actors
        .into_iter()
        .zip(statuses.contexts)
        .map(|(actor, status)| {
            if actor.team_id != status.run_id {
                return Err(incompatible());
            }
            Ok((
                MemberArgs {
                    run: actor.team_id,
                    as_member: actor.member_id,
                },
                status,
            ))
        })
        .collect::<Result<Vec<_>, _>>()
        .map(Some)
}

#[derive(Default)]
struct EntryPreparation {
    #[cfg(unix)]
    pane: Option<TargetId>,
    message: Option<PrepareTeamMessage>,
    seating_lookup: Option<Vec<u8>>,
}

#[cfg(all(unix, feature = "bundled-herdr"))]
pub(super) async fn prepare_picker_addition(
    selector: &MemberArgs,
    origin: &MemberConnectionBinding,
    request: &azami_client::ApplySeatingPlanRequest,
    lookup: bool,
) -> Result<PreparedFormationEntry, Failure> {
    let intent = request.seating_intent.as_deref().ok_or_else(incompatible)?;
    let mut binding = Some(origin.clone());
    let proof = prepare_entry(
        selector,
        Intent::MemberSeating(intent),
        Some(&request.command_id),
        false,
        &mut binding,
        deadline().await?,
        EntryPreparation {
            pane: Some(origin.pane.clone()),
            seating_lookup: lookup.then(|| intent.to_vec()),
            ..Default::default()
        },
    )
    .await?
    .ok_or_else(incompatible)?;
    let selected = actor(&proof)?;
    if selected.run != selector.run || selected.as_member != selector.as_member {
        return Err(incompatible());
    }
    Ok(proof)
}

#[cfg(all(unix, feature = "bundled-herdr"))]
pub(super) async fn close_from_picker(
    selector: &MemberArgs,
    origin: &MemberConnectionBinding,
    command_id: &str,
    confirmed_seating_revision: Option<u64>,
    language: Language,
) -> Result<azami_client::EndRunResponse, Failure> {
    let mut binding = Some(origin.clone());
    let deadline = deadline().await?;
    let proof = prepare_entry(
        selector,
        Intent::TeamClose,
        Some(command_id),
        false,
        &mut binding,
        deadline,
        EntryPreparation {
            pane: Some(origin.pane.clone()),
            message: None,
            ..Default::default()
        },
    )
    .await?
    .ok_or_else(incompatible)?;
    let selected = actor(&proof)?;
    if selected.run != selector.run || selected.as_member != selector.as_member {
        return Err(incompatible());
    }
    let command = azami_client::EndRunRequest {
        run_id: selected.run.clone(),
        command_id: command_id.into(),
        closure_notice_language: Some(language.tag().into()),
        confirmed_seating_revision,
        ..Default::default()
    };
    let result = proof
        .execute(command.into())
        .await
        .map_err(|failure| azami_cli::team_close_failure(failure, &selected.run, command_id))?;
    match result {
        WireResult::ClosedTeam(result) if result.run_id == selected.run => Ok(*result),
        _ => Err(Failure::MemberConnection(ClientError::OutcomeUnknown)),
    }
}

async fn prepare_entry(
    actor: &MemberArgs,
    intent: Intent<'_>,
    command_id: Option<&str>,
    reconcile_only: bool,
    binding: &mut Option<MemberConnectionBinding>,
    deadline: Instant,
    entry: EntryPreparation,
) -> Result<Option<PreparedFormationEntry>, Failure> {
    use azami_client::formation_entry::{SelectionCandidates, Targets};

    let EntryPreparation {
        #[cfg(unix)]
        pane,
        message,
        seating_lookup,
    } = entry;
    let fresh_write = !reconcile_only
        && matches!(
            intent,
            Intent::TaskCreate { .. }
                | Intent::TaskWrite { .. }
                | Intent::TaskClose { .. }
                | Intent::TaskCancel { .. }
                | Intent::MessageWrite(_)
                | Intent::TeamRename { .. }
                | Intent::TeamClose
                | Intent::MemberRebind { .. }
                | Intent::MemberSeating(_)
                | Intent::MemberRestart { .. }
        );
    let verification_failure = |failure| match failure {
        Failure::MemberPreparationTimedOut { .. } if fresh_write => Failure::MemberConnection(
            ClientError::MemberBinding(MemberBindingFailure::VerificationTimedOut),
        ),
        failure => failure,
    };
    #[cfg(unix)]
    let configuration = match pane {
        Some(pane) => MemberConfiguration::for_pane(pane)?,
        None => MemberConfiguration::capture().await?,
    };
    #[cfg(windows)]
    let configuration = MemberConfiguration::capture().await?;
    let settings = configuration.resolve()?;
    let (_, selected) = tokio::time::timeout_at(
        deadline,
        configured_member_binding(&configuration, &settings, binding),
    )
    .await
    .unwrap_or(Err(Failure::MemberPreparationTimedOut {
        deadline: deadline.into_std(),
    }))
    .map_err(verification_failure)?;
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
    let mut recipient_selection = None;
    let mut close_candidates = Vec::new();
    let use_name = team_selector_is_name(&actor.run);
    let prepares_message = message.is_some();
    let prepared = client
        .prepare_formation_entry_until_with_candidates(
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
                owned_generation: selected.owned_generation.clone(),
                target_ids: targets,
                command_id: command_id.unwrap_or_default().to_owned(),
                payload_digest: intent.payload_digest().to_vec(),
                reconcile_only,
                seating_lookup,
                message_write: message.into(),
                ..Default::default()
            },
            deadline,
            |selection| match selection {
                SelectionCandidates::Ids(ids) => candidates = ids,
                SelectionCandidates::Recipients(selection) => recipient_selection = Some(selection),
                SelectionCandidates::Tasks(tasks) => close_candidates = tasks,
            },
        )
        .await
        .map_err(|error| {
            use azami_cli::{member_selection, task_selection};
            match error.code() {
                "message_destination_unavailable"
                    if matches!(intent, Intent::TaskCreate { .. }) =>
                {
                    if let Some(selection) = recipient_selection {
                        super::team_messages::task_recipient_failure(
                            &selection.team_id,
                            selection.recipients,
                        )
                    } else {
                        super::team_messages::task_recipient_failure(&actor.run, Vec::new())
                    }
                }
                "message_audience_empty" => super::team_messages::empty_announcement(candidates),
                "team_name_not_found" => Failure::TeamNameNotFound { operator: false },
                "team_name_ambiguous" => ambiguous_team_ids(candidates),
                "ledger_command_conflict"
                    if matches!(intent, Intent::MemberSeating(_)) && !actor.run.is_empty() =>
                {
                    Failure::RunWrite {
                        error,
                        subcommand: "seat",
                        command_id: command_id.map(str::to_owned),
                        inspect_command: Some(azami_cli::team_inspection_command(&actor.run)),
                    }
                }
                "member_selection_no_match" => {
                    Failure::MemberSelection(member_selection::SelectionError::NoMatch)
                }
                "member_selection_ambiguous" if !candidates.is_empty() => {
                    Failure::ReadSeatAmbiguous {
                        candidates: format_candidates(&candidates),
                    }
                }
                "member_selection_ambiguous" => {
                    Failure::MemberSelection(member_selection::SelectionError::Ambiguous)
                }
                "task_full_id_required" => Failure::task_full_id_required(&actor.run),
                "task_selection_no_match" if matches!(intent, Intent::TaskClose { task: "" }) => {
                    Failure::NoTaskReadyToClose
                }
                "task_selection_no_match" => {
                    Failure::TaskSelection(task_selection::SelectionError::NoMatch)
                }
                "task_selection_ambiguous" if !close_candidates.is_empty() => {
                    Failure::TaskCloseAmbiguous {
                        candidates: close_candidates
                            .iter()
                            .map(|task| {
                                format!(
                                    "{} | {} | {}",
                                    task.task_id.escape_debug(),
                                    task.summary.escape_debug(),
                                    task.member_id.escape_debug(),
                                )
                            })
                            .collect::<Vec<_>>()
                            .join("\n"),
                    }
                }
                "task_selection_ambiguous" if !candidates.is_empty() => {
                    Failure::ReadTaskAmbiguous {
                        candidates: format_candidates(&candidates),
                    }
                }
                "task_selection_ambiguous" => {
                    Failure::TaskSelection(task_selection::SelectionError::Ambiguous)
                }
                _ => Failure::MemberConnection(error),
            }
        })?;
    if let Some(proof) = &prepared {
        let id = &proof.scope.message_command_id;
        if prepares_message
            && (id.is_empty()
                || id.chars().any(char::is_control)
                || command_id.is_some_and(|expected| expected != id))
        {
            return Err(incompatible());
        }
        let recheck = async {
            let (_, current) = tokio::time::timeout_at(
                deadline,
                observe_member_connection(&configuration, &configuration.resolve()?),
            )
            .await
            .map_err(|_| Failure::MemberPreparationTimedOut {
                deadline: deadline.into_std(),
            })??;
            verify_selected_binding(Some(&selected), &current)
        };
        if let Err(error) = recheck.await {
            let error = verification_failure(error);
            return Err(match intent {
                Intent::TeamRename { .. } | Intent::TeamClose => {
                    error.for_member(&self::actor(proof)?)
                }
                _ => error,
            });
        }
    }
    Ok(prepared)
}

pub(super) async fn send_message(
    team: Option<&str>,
    draft: PrepareTeamMessage,
    body: Vec<u8>,
) -> Result<(MemberArgs, String, Result<MessageResult, MessageCallError>), Failure> {
    let selector = MemberArgs {
        run: team.unwrap_or_default().into(),
        as_member: String::new(),
    };
    let digest = draft
        .body_sha256
        .as_slice()
        .try_into()
        .map_err(|_| Failure::InvalidArguments)?;
    let intent = Intent::MessageWrite(digest);
    let mut binding = None;
    let deadline = deadline().await?;
    let proof = prepare_entry(
        &selector,
        intent,
        None,
        false,
        &mut binding,
        deadline,
        EntryPreparation {
            message: Some(draft),
            ..Default::default()
        },
    )
    .await?
    .ok_or_else(incompatible)?;
    let actor = actor(&proof)?;
    let id = proof.scope.message_command_id.clone();
    let result = MessageSender(&actor, &mut binding)
        .send(proof, &id, digest, body, deadline)
        .await;
    Ok((actor, id, result))
}

fn message_needs_lookup(error: MessageCallError) -> bool {
    use MessageCallError as Error;
    matches!(
        error,
        Error::Unknown | Error::Source | Error::OutcomeUnavailable | Error::Connection(_)
    )
}

async fn submit_message(
    proof: PreparedFormationEntry,
    command: WireCommand,
) -> Result<MessageResult, MessageCallError> {
    match proof
        .execute(command)
        .await
        .map_err(MessageCallError::from_shared)?
    {
        WireResult::Message(message) => match message.result {
            Some(result @ (MessageResult::Recorded(_) | MessageResult::Announcement(_))) => {
                Ok(result)
            }
            _ => Err(MessageCallError::Unknown),
        },
        _ => Err(MessageCallError::Unknown),
    }
}

struct MessageSender<'a>(&'a MemberArgs, &'a mut Option<MemberConnectionBinding>);

impl MessageSender<'_> {
    pub(super) async fn lookup(
        &mut self,
        id: &str,
        deadline: Instant,
    ) -> Result<MessageResult, MessageCallError> {
        let request = TeamMessageRequest {
            action: Some(Action::Lookup(Box::new(LookupTeamMessage {
                command_id: id.to_owned(),
                ..Default::default()
            }))),
            ..Default::default()
        };
        let result = read_message_from(self.0, &request, self.1, deadline)
            .await
            .and_then(|(_, outcome)| outcome)
            .map_err(|error| match error {
                Failure::MemberConnection(error) => MessageCallError::from_shared(error),
                _ => MessageCallError::Unknown,
            })?;
        match result {
            WireResult::Message(message) => message.result.ok_or(MessageCallError::Unknown),
            _ => Err(MessageCallError::Unknown),
        }
    }

    pub(super) async fn send(
        &mut self,
        proof: PreparedFormationEntry,
        id: &str,
        digest: [u8; 32],
        body: Vec<u8>,
        deadline: Instant,
    ) -> Result<MessageResult, MessageCallError> {
        use MessageCallError as Error;
        let submit = WireCommand::SubmitMessage(Box::new(SubmitTeamMessage {
            command_id: id.into(),
            body,
            ..Default::default()
        }));
        match submit_message(proof, submit.clone()).await {
            Err(
                error @ Error::Connection(ClientError::MemberBinding(
                    MemberBindingFailure::ObservationUnavailable(_),
                )),
            ) => return Err(error),
            Err(error) if message_needs_lookup(error) => {}
            result => return result,
        }
        match self.lookup(id, deadline).await {
            Ok(result @ (MessageResult::Recorded(_) | MessageResult::Announcement(_))) => {
                return Ok(result);
            }
            Ok(MessageResult::Pending(_)) => {}
            Err(Error::NotRecorded) => return Err(Error::NotRecorded),
            _ => return Err(Error::Unknown),
        }
        let intent = Intent::MessageWrite(digest);
        let request = PrepareTeamMessage {
            body_sha256: digest.to_vec(),
            ..Default::default()
        };
        let proof = prepare_entry(
            self.0,
            intent,
            Some(id),
            false,
            self.1,
            deadline,
            EntryPreparation {
                message: Some(request),
                ..Default::default()
            },
        )
        .await
        .map_err(|_| Error::Unknown)?
        .ok_or(Error::Unknown)?;
        submit_message(proof, submit).await.map_err(|error| {
            if message_needs_lookup(error) {
                Error::Unknown
            } else {
                error
            }
        })
    }
}

pub(super) fn actor(prepared: &PreparedFormationEntry) -> Result<MemberArgs, Failure> {
    scope_actor(&prepared.scope)
}

fn scope_actor(scope: &PrepareFormationEntryResponse) -> Result<MemberArgs, Failure> {
    let [seat] = scope.actors.as_slice() else {
        return Err(incompatible());
    };
    Ok(MemberArgs {
        run: seat.team_id.clone(),
        as_member: seat.member_id.clone(),
    })
}

fn same_seats(current: &[FormationEntryActor], previous: &[FormationEntryActor]) -> bool {
    current.len() == previous.len()
        && current.iter().zip(previous).all(|(current, previous)| {
            current.team_id == previous.team_id
                && current.member_id == previous.member_id
                && current.placement_event_id == previous.placement_event_id
        })
}

fn same_write_scope(
    current: &PrepareFormationEntryResponse,
    original: &PrepareFormationEntryResponse,
) -> bool {
    same_seats(&current.actors, &original.actors) && current.target_ids == original.target_ids
}

pub(super) fn incompatible() -> Failure {
    Failure::MemberConnection(ClientError::ProtocolIncompatible)
}

async fn deadline() -> Result<Instant, Failure> {
    let budget_ms = LocalWorkerConfiguration::load().and_then(|configuration| {
        Ok(configuration
            .resolve()?
            .non_replayable_unary_deadline_ms()
            .get())
    });
    if budget_ms.is_err() {
        // Keep the unseated diagnostic ahead of configuration errors.
        MemberConfiguration::capture().await?;
    }
    let budget_ms = budget_ms?;
    azami_client::formation_entry::deadline_within_invocation(std::time::Duration::from_millis(
        budget_ms,
    ))
    .map_err(Failure::MemberConnection)
}

async fn execute_write(
    mut prepared: PreparedFormationEntry,
    command: WireCommand,
    intent: Intent<'_>,
    command_id: &str,
    reconcile_only: bool,
    binding: &mut Option<MemberConnectionBinding>,
    deadline: Instant,
) -> Result<WireResult, ClientError> {
    let selector = actor(&prepared).map_err(|_| ClientError::ProtocolIncompatible)?;
    let original = prepared.scope.clone();
    loop {
        match prepared.execute(command.clone()).await {
            Err(ClientError::FormationIssuerChanged) if !reconcile_only => {
                let fresh = tokio::time::timeout_at(
                    deadline,
                    prepare(
                        &selector,
                        intent,
                        Some(command_id),
                        false,
                        binding,
                        deadline,
                    ),
                )
                .await
                .map_err(|_| ClientError::DeadlineExceeded)?
                .map_err(|failure| match failure {
                    Failure::MemberConnection(error) => error,
                    _ => ClientError::MemberCredentialRejected,
                })?;
                prepared = fresh
                    .filter(|proof| same_write_scope(&proof.scope, &original))
                    .ok_or(ClientError::MemberCredentialRejected)?;
            }
            Err(ClientError::OutcomeUnknown) if !reconcile_only => break,
            Err(error) if reconcile_only && error.retry_safe() => {
                return Err(ClientError::OutcomeUnknown);
            }
            result => return result,
        }
    }

    // This endpoint can only look up an already recorded command. A miss
    // leaves the outcome unknown even if the original write later commits.
    match tokio::time::timeout_at(
        deadline,
        prepare(&selector, intent, Some(command_id), true, binding, deadline),
    )
    .await
    {
        Ok(Ok(Some(proof))) if same_write_scope(&proof.scope, &original) => {
            match proof.execute(command.clone()).await {
                Ok(response) => return Ok(response),
                Err(error) if error.code() == "ledger_command_conflict" => return Err(error),
                Err(_) => {}
            }
        }
        Ok(Err(Failure::MemberConnection(error))) if error.code() == "ledger_command_conflict" => {
            return Err(error);
        }
        _ => {}
    }

    repeat_prepared_write(&original, command, intent, command_id, binding, deadline).await
}

/// Prepare a new one-shot proof for the same placement and input. A refusal
/// of this attempt cannot settle the outcome of the first write.
async fn repeat_prepared_write(
    original: &PrepareFormationEntryResponse,
    command: WireCommand,
    intent: Intent<'_>,
    command_id: &str,
    binding: &mut Option<MemberConnectionBinding>,
    deadline: Instant,
) -> Result<WireResult, ClientError> {
    let selector = scope_actor(original).map_err(|_| ClientError::OutcomeUnknown)?;
    let fresh = tokio::time::timeout_at(
        deadline,
        prepare(
            &selector,
            intent,
            Some(command_id),
            false,
            binding,
            deadline,
        ),
    )
    .await;
    let Ok(Ok(Some(proof))) = fresh else {
        return Err(ClientError::OutcomeUnknown);
    };
    if !same_write_scope(&proof.scope, original) {
        return Err(ClientError::OutcomeUnknown);
    }
    proof
        .execute(command)
        .await
        .map_err(|_| ClientError::OutcomeUnknown)
}

pub(super) fn report_observation_interrupted(error: &Failure) -> bool {
    matches!(
        error,
        Failure::MemberConnection(ClientError::MemberBinding(
            MemberBindingFailure::ObservationMissing
                | MemberBindingFailure::ObservationUnavailable(_)
        ))
    )
}

async fn execute_read(
    mut prepared: PreparedFormationEntry,
    selector: &MemberArgs,
    command: WireCommand,
    intent: Intent<'_>,
    binding: &mut Option<MemberConnectionBinding>,
    deadline: Instant,
) -> Result<WireResult, Failure> {
    let actors = prepared.scope.actors.clone();
    let targets = prepared.scope.target_ids.clone();
    let mut delay = std::time::Duration::from_millis(100);
    loop {
        let mut expiry = ClientError::DeadlineExceeded;
        match prepared.execute(command.clone()).await {
            Err(
                error @ ClientError::MemberBinding(MemberBindingFailure::ObservationUnavailable(_)),
            ) => expiry = error,
            Err(ClientError::Unavailable | ClientError::FormationIssuerChanged) => {}
            result => return result.map_err(Failure::MemberConnection),
        }
        prepared = loop {
            tokio::time::sleep_until((Instant::now() + delay).min(deadline)).await;
            delay = (delay * 2).min(std::time::Duration::from_secs(1));
            if Instant::now() >= deadline {
                return Err(Failure::MemberConnection(expiry));
            }
            match tokio::time::timeout_at(
                deadline,
                prepare(selector, intent, None, false, binding, deadline),
            )
            .await
            {
                Ok(Err(Failure::MemberConnection(
                    error @ ClientError::MemberBinding(
                        MemberBindingFailure::ObservationUnavailable(_),
                    ),
                ))) => expiry = error,
                Ok(Err(error)) if report_observation_interrupted(&error) => {
                    expiry = ClientError::MemberBinding(
                        MemberBindingFailure::ObservationUnavailable(None),
                    );
                }
                Ok(result) => break result?.ok_or_else(incompatible)?,
                Err(_) => return Err(Failure::MemberConnection(expiry)),
            }
        };
        if !same_seats(&prepared.scope.actors, &actors) || prepared.scope.target_ids != targets {
            return Err(Failure::MemberConnection(ClientError::MemberBinding(
                MemberBindingFailure::BindingChanged,
            )));
        }
    }
}

fn report_seat_rejection(error: ClientError) -> bool {
    matches!(
        error,
        ClientError::MemberCredentialRejected
            | ClientError::MemberBinding(
                MemberBindingFailure::BindingChanged | MemberBindingFailure::CallerSessionMismatch
            )
    ) || error.code() == "seat_binding_changed"
}

fn rejected_report_selection(failure: &Failure) -> Option<ClientError> {
    match failure {
        Failure::MemberConnection(error) if report_seat_rejection(*error) => Some(*error),
        failure if failure.report().code == "member_selection_no_match" => Some(
            ClientError::MemberBinding(MemberBindingFailure::BindingChanged),
        ),
        _ => None,
    }
}

fn preserve_report_retry(
    error: ClientError,
    origin: Option<&str>,
    team: &str,
    request: &azami_client::SubmitReportRequest,
    retry: String,
) -> Failure {
    #[cfg(not(windows))]
    let _ = team;
    #[cfg(unix)]
    let directory =
        crate::private_state::state_home().map(|root| root.join("azami/report-retries"));
    #[cfg(windows)]
    let directory =
        azami_config::windows_worker_state_directory().map(|root| root.join("report-retries"));
    #[cfg(any(unix, windows))]
    let retry = directory
        .zip(origin)
        .and_then(|(directory, origin)| {
            azami_config::preserve_report_retry(
                &directory,
                origin,
                &request.command_id,
                request.body.as_bytes(),
            )
            .ok()
        })
        .map_or(retry.clone(), |path| {
            #[cfg(windows)]
            return windows_saved_report_retry(team, request, &path);
            #[cfg(unix)]
            {
                let quoted = azami_cli::quote_shell_word(&path.to_string_lossy());
                format!("{retry} < {quoted} && rm -- {quoted}")
            }
        });
    #[cfg(not(any(unix, windows)))]
    let _ = (origin, request);
    Failure::ReportRetry {
        error,
        retry_command: retry,
    }
}

#[cfg(windows)]
fn windows_saved_report_retry(
    team: &str,
    request: &azami_client::SubmitReportRequest,
    path: &std::path::Path,
) -> String {
    use azami_cli::quote_powershell_word;

    let mut args = vec![
        "task",
        "write",
        &request.assignment_id,
        "-k",
        "result",
        "-c",
        &request.command_id,
    ];
    if !team.is_empty() {
        args.extend(["--team", team]);
    }
    let args = args
        .into_iter()
        .map(windows_argument)
        .collect::<Vec<_>>()
        .join(" ");
    let args = quote_powershell_word(&args);
    let path = quote_powershell_word(&path.to_string_lossy());
    format!(
        "if ((Start-Process -FilePath azami.exe -ArgumentList {args} -RedirectStandardInput {path} -NoNewWindow -Wait -PassThru -ErrorAction Stop).ExitCode -eq 0) {{ Remove-Item -LiteralPath {path} }}"
    )
}

#[cfg(windows)]
fn windows_argument(value: &str) -> String {
    // Start-Process passes one command line to the Windows native parser.
    let mut quoted = String::from("\"");
    let mut slashes = 0;
    for ch in value.chars() {
        if ch == '\\' {
            slashes += 1;
        } else {
            quoted.extend(std::iter::repeat_n(
                '\\',
                if ch == '"' { 2 * slashes + 1 } else { slashes },
            ));
            quoted.push(ch);
            slashes = 0;
        }
    }
    quoted.extend(std::iter::repeat_n('\\', 2 * slashes));
    quoted.push('"');
    quoted
}

#[cfg(all(test, windows))]
#[test]
fn windows_saved_report_retry_keeps_input_until_success() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("report with 'quote'.txt");
    let request = azami_client::SubmitReportRequest {
        assignment_id: "task:assigned".into(),
        command_id: "report-id".into(),
        ..Default::default()
    };
    let body = "Report \u{65e5}\n";
    std::fs::write(&path, body).unwrap();
    let retry = windows_saved_report_retry("run:fixture", &request, &path);
    for exit in [17, 0] {
        let script = format!(
            r#"$ErrorActionPreference = 'Stop'
function Start-Process {{
    param($FilePath, $ArgumentList, $RedirectStandardInput,
        [switch]$NoNewWindow, [switch]$Wait, [switch]$PassThru, $ErrorAction)
    if ($FilePath -ne 'azami.exe' -or
        $ArgumentList -cne '"task" "write" "task:assigned" "-k" "result" "-c" "report-id" "--team" "run:fixture"' -or
        -not $NoNewWindow -or -not $Wait -or -not $PassThru) {{ throw 'Incorrect retry invocation' }}
    if (([IO.File]::ReadAllBytes($RedirectStandardInput) -join ',') -ne '{}') {{ throw 'Changed report bytes' }}
    [pscustomobject]@{{ ExitCode = {exit} }}
}}
{retry}"#,
            body.bytes()
                .map(|byte| byte.to_string())
                .collect::<Vec<_>>()
                .join(","),
        );
        let output = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        assert_eq!(path.is_file(), exit != 0);
    }
}

fn create_outcome_unknown(command_id: &str, team: Option<&str>) -> Failure {
    let mut lookup = format!(
        "azami task create --command-id={}",
        azami_cli::quote_shell_word(command_id)
    );
    if let Some(team) = team {
        lookup.push_str(&format!(" --team={}", azami_cli::quote_shell_word(team)));
    }
    Failure::RunWrite {
        error: ClientError::OutcomeUnknown,
        subcommand: "assign",
        command_id: Some(command_id.to_owned()),
        inspect_command: Some(lookup),
    }
}

fn report_outcome_unknown(command_id: &str, team: &str) -> Failure {
    let inspect = if team.is_empty() {
        "azami task list".to_owned()
    } else {
        format!(
            "azami task list --team={}",
            azami_cli::quote_shell_word(team)
        )
    };
    Failure::RunWrite {
        error: ClientError::OutcomeUnknown,
        subcommand: "report",
        command_id: Some(command_id.to_owned()),
        inspect_command: Some(inspect),
    }
}

async fn complete_task(
    selector: &MemberArgs,
    intent: Intent<'_>,
    id: &str,
    subcommand: &'static str,
    reconcile_only: bool,
    request: impl FnOnce(&MemberArgs) -> WireCommand,
    binding: &mut Option<MemberConnectionBinding>,
) -> Result<(MemberArgs, String, WireResult), Failure> {
    let deadline = deadline().await?;
    let prepared = prepare(
        selector,
        intent,
        Some(id),
        reconcile_only,
        binding,
        deadline,
    )
    .await
    .map_err(|error| {
        let error = if reconcile_only
            && matches!(
                error,
                Failure::MemberConnection(ClientError::OutcomeUnknown)
            ) {
            let inspect = if selector.run.starts_with("run:") {
                format!(
                    "azami task list --team={} --all",
                    azami_cli::quote_shell_word(&selector.run)
                )
            } else {
                "azami member show".into()
            };
            Failure::TaskCloseTargetIdRequired { inspect }
        } else {
            error
        };
        Failure::SelectedActor {
            mode: "member",
            error: Box::new(error),
        }
    })?
    .ok_or_else(incompatible)?;
    let selected = actor(&prepared)?;
    let mut command = request(&selected);
    let target = match &mut command {
        WireCommand::CloseTask(request) => &mut request.assignment_id,
        WireCommand::CancelTask(request) => &mut request.assignment_id,
        _ => return Err(incompatible().for_member(&selected)),
    };
    let [task] = prepared.scope.target_ids.as_slice() else {
        return Err(incompatible().for_member(&selected));
    };
    target.clone_from(task);
    let intent = match &command {
        WireCommand::CloseTask(request) => Intent::TaskClose {
            task: &request.assignment_id,
        },
        WireCommand::CancelTask(request) => Intent::TaskCancel {
            task: &request.assignment_id,
            reason: &request.reason,
        },
        _ => intent,
    };
    let original = prepared.scope.clone();
    let result = match prepared.execute_task_completion(command.clone()).await {
        Err(azami_client::TaskCompletionError::Client(ClientError::OutcomeUnknown))
            if !reconcile_only =>
        {
            repeat_prepared_write(&original, command.clone(), intent, id, binding, deadline)
                .await
                .map_err(azami_client::TaskCompletionError::Client)
        }
        result => result,
    }
    .map_err(|error| {
        if let azami_client::TaskCompletionError::Client(
            error @ ClientError::MemberBinding(MemberBindingFailure::ObservationUnavailable(_)),
        ) = error
        {
            return Failure::MemberConnection(error).for_member(&selected);
        }
        let word = azami_cli::quote_shell_word;
        let guidance = if let WireCommand::CloseTask(request) = &command
            && matches!(&error, azami_client::TaskCompletionError::Client(error)
                if error.code() == "assignment_result_required")
        {
            format!(
                "azami task cancel {} --team={}",
                word(&request.assignment_id),
                word(&selected.run),
            )
        } else {
            azami_cli::team_inspection_command(&selected.run)
        };
        let failure = azami_cli::task_completion_failure(error, subcommand, id, guidance)
            .for_member(&selected);
        let (task, reason) = match &command {
            WireCommand::CloseTask(request) => (&request.assignment_id, None),
            WireCommand::CancelTask(request) => (
                &request.assignment_id,
                (!request.reason.is_empty()).then_some(&request.reason),
            ),
            _ => return failure,
        };
        let mut retry = format!(
            "azami task {subcommand} {} --team={} --command-id={}",
            word(task),
            word(&selected.run),
            word(id),
        );
        if let Some(reason) = reason {
            retry.push_str(&format!(" --reason={}", word(reason)));
        }
        if subcommand == "close"
            && matches!(
                failure.report().code,
                "delivery_input_lease_active" | "delivery_input_unresolved"
            )
        {
            return Failure::SameCommandRetry {
                error: Box::new(failure),
                command: retry,
                original_stdin: false,
            };
        }
        failure.with_same_command_retry(retry, false)
    })?;
    Ok((selected, id.to_owned(), result))
}

pub(super) async fn dispatch_team_mutation(
    command: &Command,
    binding: &mut Option<MemberConnectionBinding>,
    json: bool,
    language: Language,
) -> Result<bool, Failure> {
    use azami_cli::RunSubcommand;

    let Command::Run { action } = command else {
        return Ok(false);
    };
    let Some(selector) = action.member_actor() else {
        return Ok(false);
    };
    if action.unconfirmed_target().is_some() {
        return Ok(false);
    }
    if let Some(mut seating) = action.member_seating(&selector)? {
        let deadline = deadline().await?;
        let mut prepared = prepare_entry(
            &selector,
            Intent::MemberSeating(&seating.intent),
            Some(&seating.command_id),
            false,
            binding,
            deadline,
            EntryPreparation {
                seating_lookup: seating.lookup.then(|| seating.intent.clone()),
                ..Default::default()
            },
        )
        .await?
        .ok_or_else(incompatible)?;
        let selected = actor(&prepared)?;
        if !selector.as_member.is_empty() && selector.as_member != selected.as_member {
            return Err(Failure::MemberSelection(
                azami_cli::member_selection::SelectionError::NoMatch,
            ));
        }
        if seating.infer_addition(
            &selected,
            prepared
                .scope
                .seating_view
                .as_option()
                .ok_or_else(incompatible)?,
        )? {
            let refreshed = prepare(
                &selected,
                Intent::MemberSeating(&seating.intent),
                Some(&seating.command_id),
                false,
                binding,
                deadline,
            )
            .await?
            .ok_or_else(incompatible)?;
            if !same_seats(&prepared.scope.actors, &refreshed.scope.actors)
                || prepared
                    .scope
                    .seating_view
                    .as_option()
                    .and_then(|view| view.seating.as_option())
                    .map(|seating| &seating.seating_plan_revision)
                    != refreshed
                        .scope
                        .seating_view
                        .as_option()
                        .and_then(|view| view.seating.as_option())
                        .map(|seating| &seating.seating_plan_revision)
            {
                return Err(incompatible());
            }
            prepared = refreshed;
        }
        let mut output = Vec::new();
        let original = prepared.scope.actors.clone();
        let result = seating
            .clone()
            .execute(selected.clone(), prepared, &mut output, json, language)
            .await;
        if let Err(error) = result {
            if !seating.can_reconcile() || error.report().code != "client_outcome_unknown" {
                return Err(error.for_member(&selected));
            }
            let recovered = prepare_entry(
                &selected,
                Intent::MemberSeating(&seating.intent),
                Some(&seating.command_id),
                false,
                binding,
                deadline,
                EntryPreparation {
                    seating_lookup: Some(seating.intent.clone()),
                    ..Default::default()
                },
            )
            .await;
            let Ok(Some(recovered)) = recovered else {
                return Err(error.for_member(&selected));
            };
            if !same_seats(&original, &recovered.scope.actors)
                || recovered
                    .scope
                    .seating_view
                    .as_option()
                    .and_then(|view| view.committed_seating_run_id.as_deref())
                    != Some(selected.run.as_str())
            {
                return Err(error.for_member(&selected));
            }
            output.clear();
            seating
                .execute(selected.clone(), recovered, &mut output, json, language)
                .await
                .map_err(|_| error.for_member(&selected))?;
        }
        publish_single_member_result(io::stdout().lock(), &output, &selected, None, json)?;
        return Ok(true);
    }
    let (intent, id, mut request) = match action {
        RunSubcommand::Rename {
            name, command_id, ..
        } => {
            action.validate_proposed_name()?;
            let command_id = azami_cli::team_rename_command_id(command_id.as_deref());
            (
                Intent::TeamRename { name },
                command_id.clone(),
                WireCommand::from(azami_client::RenameTeamRequest {
                    team_id: selector.run.clone(),
                    command_id: command_id.clone(),
                    name: name.clone(),
                    ..Default::default()
                }),
            )
        }
        RunSubcommand::End { command_id, .. } => {
            let id = azami_cli::team_close_command_id(command_id.as_deref());
            let request = azami_client::EndRunRequest {
                run_id: selector.run.clone(),
                command_id: id.clone(),
                closure_notice_language: Some(language.tag().into()),
                ..Default::default()
            };
            (Intent::TeamClose, id, request.into())
        }
        _ => return Ok(false),
    };
    let rename = matches!(intent, Intent::TeamRename { .. });
    let reconcile_only = matches!(
        action,
        RunSubcommand::End {
            command_id: Some(_),
            ..
        }
    ) && team_selector_is_name(&selector.run);
    let preparation_deadline = if rename {
        deadline().await?
    } else {
        azami_client::formation_entry::invocation_deadline().ok_or_else(incompatible)?
    };
    let prepared = prepare(
        &selector,
        intent,
        Some(&id),
        reconcile_only,
        binding,
        preparation_deadline,
    )
    .await;
    let prepared = prepared
        .and_then(|prepared| prepared.ok_or_else(incompatible))
        .map_err(|error| {
            if matches!(error, Failure::SelectedMember { .. }) {
                return error;
            }
            let error = match error.report().code {
                "client_outcome_unknown" if reconcile_only => Failure::TeamTargetIdRequired {
                    inspect: "azami member show".into(),
                },
                "member_selection_no_match" if rename => Failure::TeamRenameAuthorityLost {
                    inspect: azami_cli::team_inspection_command(&selector.run),
                },
                "member_selection_no_match" => Failure::ExplicitTeamSeatUnavailable {
                    inspect: format!(
                        "azami team show {}",
                        azami_cli::quote_shell_word(&selector.run)
                    ),
                },
                _ => error,
            };
            Failure::SelectedActor {
                mode: "member",
                error: Box::new(error),
            }
        })?;
    let selected = actor(&prepared)?;
    match &mut request {
        WireCommand::CloseTeam(request) => request.run_id.clone_from(&selected.run),
        WireCommand::RenameTeam(request) => request.team_id.clone_from(&selected.run),
        _ => {}
    }
    let result = if rename {
        prepared.execute(request).await.map_err(|error| {
            azami_cli::team_rename_failure(error, &selected.run, &id).for_member(&selected)
        })?
    } else {
        prepared.execute(request).await.map_err(|error| {
            azami_cli::team_close_failure(error, &selected.run, &id).for_member(&selected)
        })?
    };
    let mut output = Vec::new();
    let recorded = match result {
        WireResult::RenamedTeam(result) if rename => Some(azami_cli::write_team_rename_result(
            &mut output,
            *result,
            id,
            json,
            language,
        )?),
        WireResult::ClosedTeam(result) if !rename => {
            azami_cli::write_run_end_notice_result(&mut output, &result, &id, json, language)?;
            None
        }
        _ => return Err(incompatible().for_member(&selected)),
    };
    publish_single_member_result(
        io::stdout().lock(),
        &output,
        &selected,
        recorded.as_ref(),
        json,
    )?;
    Ok(true)
}

async fn infer_task_recipient(
    selector: &MemberArgs,
    binding: &mut Option<MemberConnectionBinding>,
) -> Result<(MemberArgs, String), Failure> {
    let team = (!selector.run.is_empty()).then_some(selector.run.as_str());
    let prepared = contexts(team, Intent::TeamShow, binding)
        .await?
        .ok_or_else(incompatible)?;
    let ([actor], ContextViews::Status(rows)) = (prepared.actors.as_slice(), prepared.views) else {
        return Err(incompatible());
    };
    let rows = rows
        .first()
        .and_then(|row| row.member_overview.as_option())
        .filter(|overview| overview.scope == "run")
        .ok_or_else(|| super::team_messages::task_recipient_failure(&actor.run, Vec::new()))?;
    let candidates: Vec<_> = rows
        .members
        .iter()
        .filter(|member| member.seat.is_set())
        .map(|member| azami_client::formation_entry::MessageRecipient {
            member_id: member.member_id.clone(),
            role_id: member.role_id.clone(),
            ..Default::default()
        })
        .collect();
    let [recipient] = candidates.as_slice() else {
        return Err(super::team_messages::task_recipient_failure(
            &actor.run, candidates,
        ));
    };
    Ok((actor.clone(), recipient.member_id.clone()))
}

pub(super) async fn dispatch_single_task(
    command: &mut Command,
    binding: &mut Option<MemberConnectionBinding>,
    json: bool,
    language: Language,
) -> Result<bool, Failure> {
    let mut output = Vec::new();
    let (selected, recorded) = match command {
        Command::Task(TaskCommand::Close(args)) => {
            let request = args.prepare_request();
            let (selected, id, result) = complete_task(
                &args.actor,
                Intent::TaskClose {
                    task: &request.assignment_id,
                },
                &request.command_id,
                "close",
                args.reconcile_only(),
                |selected| {
                    let mut request = request.clone();
                    request.run_id.clone_from(&selected.run);
                    WireCommand::from(request)
                },
                binding,
            )
            .await?;
            let WireResult::ClosedTask(result) = result else {
                return Err(incompatible());
            };
            let recorded = azami_cli::CloseArgs::write_result(
                &mut output,
                *result,
                id,
                azami_cli::team_inspection_command(&selected.run),
                json,
                language,
            )
            .map_err(|error| error.for_member(&selected))?;
            (selected, Some(recorded))
        }
        Command::Task(TaskCommand::Cancel(args)) => {
            let selector = args.member_actor();
            let request = args.prepare_request();
            let (selected, id, result) = complete_task(
                &selector,
                Intent::TaskCancel {
                    task: &request.assignment_id,
                    reason: &request.reason,
                },
                &request.command_id,
                "cancel",
                false,
                |selected| {
                    let mut request = request.clone();
                    request.run_id.clone_from(&selected.run);
                    WireCommand::from(request)
                },
                binding,
            )
            .await?;
            let WireResult::CanceledTask(result) = result else {
                return Err(incompatible());
            };
            let recorded = azami_cli::CancelArgs::write_result(
                &mut output,
                *result,
                id,
                azami_cli::team_inspection_command(&selected.run),
                json,
                language,
            )
            .map_err(|error| error.for_member(&selected))?;
            (selected, Some(recorded))
        }
        Command::Task(TaskCommand::Create(args)) => {
            let deadline = deadline().await?;
            let reconcile_only = args.reconcile_only();
            let mut request = args.prepare_request();
            let mut selector = args.actor.clone();
            if !reconcile_only && request.member_id.is_empty() {
                let inferred = infer_task_recipient(&selector, binding).await?;
                selector = inferred.0;
                request.member_id = format!("id={}", inferred.1);
            }
            let selected_team = (!selector.run.is_empty()).then_some(selector.run.as_str());
            fn intent(
                request: &azami_client::CreateAssignmentRequest,
                reconcile_only: bool,
            ) -> Intent<'_> {
                if reconcile_only {
                    Intent::TaskCreateLookup
                } else {
                    Intent::TaskCreate {
                        recipient: &request.member_id,
                        summary: &request.summary,
                        editable_paths: &request.editable_paths,
                        acceptance: &request.acceptance_criteria,
                    }
                }
            }
            let Some(prepared) = prepare(
                &selector,
                intent(&request, reconcile_only),
                Some(&request.command_id),
                reconcile_only,
                binding,
                deadline,
            )
            .await
            .map_err(|failure| match failure {
                Failure::MemberConnection(ClientError::OutcomeUnknown) => {
                    create_outcome_unknown(&request.command_id, selected_team)
                }
                Failure::MemberConnection(error) if reconcile_only && error.retry_safe() => {
                    create_outcome_unknown(&request.command_id, selected_team)
                }
                Failure::MemberPreparationTimedOut { .. } if reconcile_only => {
                    create_outcome_unknown(&request.command_id, selected_team)
                }
                _ => failure,
            })?
            else {
                if reconcile_only {
                    return Err(create_outcome_unknown(&request.command_id, selected_team));
                }
                return Err(incompatible());
            };
            let selected = actor(&prepared)?;
            if !selector.as_member.is_empty() && selected.as_member != selector.as_member {
                return Err(Failure::MemberSelection(
                    azami_cli::member_selection::SelectionError::NoMatch,
                ));
            }
            request.run_id.clone_from(&selected.run);
            let id = request.command_id.clone();
            let recipient_selection = prepared.scope.task_recipient_selection.as_option().cloned();
            let outcome = execute_write(
                prepared,
                WireCommand::from(request.clone()),
                intent(&request, reconcile_only),
                &id,
                reconcile_only,
                binding,
                deadline,
            )
            .await
            .map_err(|error| {
                if error.code() == "message_destination_unavailable" {
                    return super::team_messages::task_recipient_failure(
                        &selected.run,
                        recipient_selection
                            .filter(|selection| selection.team_id == selected.run)
                            .map_or_else(Vec::new, |selection| selection.recipients),
                    );
                }
                if error == ClientError::OutcomeUnknown {
                    let failure =
                        create_outcome_unknown(&id, Some(&selected.run)).for_member(&selected);
                    return if reconcile_only {
                        failure
                    } else {
                        failure.with_same_command_retry(
                            azami_cli::CreateTaskArgs::retry_command(&request),
                            false,
                        )
                    };
                }
                if matches!(
                    error,
                    ClientError::MemberBinding(MemberBindingFailure::ObservationUnavailable(_))
                ) {
                    return Failure::MemberConnection(error).for_member(&selected);
                }
                Failure::RunWrite {
                    error,
                    subcommand: "assign",
                    command_id: Some(id.clone()),
                    inspect_command: Some(format!(
                        "azami team show {}",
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
                    "azami team show {}",
                    azami_cli::quote_shell_word(&selected.run)
                ),
                json,
                language,
            )
            .map_err(|failure| failure.for_member(&selected))?;
            (selected, Some(recorded))
        }
        Command::Task(TaskCommand::Write(args)) => {
            let configuration = MemberConfiguration::capture().await?;
            let settings = configuration.resolve()?;
            let budget_ms = settings.unary_deadline_ms.value.get();
            let configured_origin = settings
                .server_url
                .as_ref()
                .map(|server| server.value.as_str());
            let preserve_result =
                |error, binding: &Option<MemberConnectionBinding>, team, request: &_, retry| {
                    let origin = binding
                        .as_ref()
                        .map(|binding| binding.origin.as_str())
                        .or(configured_origin);
                    preserve_report_retry(error, origin, team, request, retry)
                };
            let body = azami_cli::read_report_input(io::stdin().lock())?;
            let bytes = body.len();
            let (mut request, supplied) = args.prepare_request(body);
            let kind = request.kind.as_known().ok_or(Failure::InvalidArguments)?;
            let reconcile_only = supplied && request.assignment_id.is_empty();
            let deadline = azami_client::formation_entry::deadline_within_invocation(
                std::time::Duration::from_millis(budget_ms),
            )
            .map_err(Failure::MemberConnection)?;
            let Some(prepared) = prepare(
                &args.actor,
                Intent::TaskWrite {
                    task: Some(&request.assignment_id),
                    kind,
                    body: request.body.as_bytes(),
                },
                Some(&request.command_id),
                reconcile_only,
                binding,
                deadline,
            )
            .await
            .map_err(|failure| {
                let unresolved = match &failure {
                    Failure::MemberPreparationTimedOut { .. } => true,
                    Failure::MemberConnection(error) => {
                        matches!(
                            error,
                            ClientError::OutcomeUnknown | ClientError::ProtocolIncompatible
                        ) || error.retry_safe()
                    }
                    _ => false,
                };
                if reconcile_only && unresolved {
                    report_outcome_unknown(&request.command_id, &args.actor.run)
                } else if !reconcile_only
                    && kind == azami_client::ReportKind::Result
                    && let Some(error) = rejected_report_selection(&failure)
                {
                    let retry = azami_cli::report_retry_command(
                        &args.actor.run,
                        &request.assignment_id,
                        "result",
                        &request.command_id,
                    );
                    preserve_result(error, binding, &args.actor.run, &request, retry)
                } else {
                    args.selection_failure(failure)
                }
            })?
            else {
                if reconcile_only {
                    return Err(report_outcome_unknown(&request.command_id, &args.actor.run));
                }
                return Err(incompatible());
            };
            let selected = actor(&prepared)?;
            let [target] = prepared.scope.target_ids.as_slice() else {
                return Err(incompatible());
            };
            let target = target.clone();
            request.assignment_id.clone_from(&target);
            let id = request.command_id.clone();
            let retry = azami_cli::report_retry_command(
                &selected.run,
                &target,
                if kind == azami_client::ReportKind::Result {
                    "result"
                } else {
                    "progress"
                },
                &id,
            );
            let outcome = execute_write(
                prepared,
                WireCommand::from(request.clone()),
                Intent::TaskWrite {
                    task: Some(&target),
                    kind,
                    body: request.body.as_bytes(),
                },
                &id,
                reconcile_only,
                binding,
                deadline,
            )
            .await
            .map_err(|error| {
                let failure = match error {
                    error
                        if !reconcile_only
                            && kind == azami_client::ReportKind::Result
                            && report_seat_rejection(error) =>
                    {
                        preserve_result(error, binding, &selected.run, &request, retry)
                    }
                    error if error.code() == "report_body_too_large" => Failure::ReportTooLarge {
                        bytes,
                        retry_command: retry,
                    },
                    ClientError::DeadlineExceeded
                    | ClientError::Unavailable
                    | ClientError::LedgerReaderDeadlineExceeded
                    | ClientError::LedgerReaderUnavailable => Failure::ReportRetry {
                        error,
                        retry_command: retry,
                    },
                    _ => {
                        let failure = Failure::RunWrite {
                            error,
                            subcommand: "report",
                            command_id: Some(id.clone()),
                            inspect_command: Some(format!(
                                "azami task read {} --team={} --history",
                                azami_cli::quote_shell_word(&target),
                                azami_cli::quote_shell_word(&selected.run)
                            )),
                        }
                        .for_member(&selected);
                        return if reconcile_only {
                            failure
                        } else {
                            failure.with_same_command_retry(retry, true)
                        };
                    }
                };
                failure.for_member(&selected)
            })?;
            let WireResult::WrittenTask(result) = outcome else {
                return Err(incompatible());
            };
            let recorded = azami_cli::write_task_report_result(
                &mut output,
                *result,
                kind,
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
            let after = azami_cli::TaskReportsArgs::page_position(&request)?;
            let deadline = deadline().await?;
            let Some(prepared) = prepare(
                &args.actor,
                Intent::TaskRead {
                    task: Some(&request.assignment_id),
                    after,
                    page_size: request.page_size,
                    latest: request.latest,
                },
                None,
                false,
                binding,
                deadline,
            )
            .await
            .map_err(|failure| match failure {
                Failure::MemberConnection(error) if error.code() == "assignment_not_found" => {
                    azami_cli::TaskReportsArgs::read_failure(&request, error)
                }
                Failure::MemberConnection(error)
                    if error.explicitly_requires_team_actor()
                        && !request.assignment_id.is_empty() =>
                {
                    azami_cli::TaskReportsArgs::read_failure(&request, error)
                }
                Failure::MemberConnection(
                    error @ ClientError::MemberBinding(
                        MemberBindingFailure::ObservationUnavailable(_),
                    ),
                ) => azami_cli::TaskReportsArgs::read_failure(&request, error),
                failure => failure,
            })?
            else {
                if azami_formation::ShortReference::parse(&request.assignment_id).is_some() {
                    return Err(Failure::task_full_id_required(&args.actor.run));
                }
                return Ok(false);
            };
            if request.latest
                && !prepared.scope.capabilities.iter().any(|capability| {
                    capability == azami_client::formation_entry::LATEST_TASK_REPORT_CAPABILITY
                })
            {
                return Err(azami_cli::TaskReportsArgs::read_failure(
                    &request,
                    ClientError::ProtocolIncompatible,
                ));
            }
            let selected = actor(&prepared)?;
            request.run_id.clone_from(&selected.run);
            let [task] = prepared.scope.target_ids.as_slice() else {
                return Err(incompatible());
            };
            request.assignment_id.clone_from(task);
            let outcome = execute_read(
                prepared,
                &selected,
                WireCommand::from(request.clone()),
                Intent::TaskRead {
                    task: Some(&request.assignment_id),
                    after,
                    page_size: request.page_size,
                    latest: request.latest,
                },
                binding,
                deadline,
            )
            .await
            .map_err(|failure| {
                match failure {
                    Failure::MemberConnection(error) => {
                        azami_cli::TaskReportsArgs::read_failure(&request, error)
                    }
                    failure => failure,
                }
                .for_member(&selected)
            })?;
            let WireResult::TaskReports(result) = outcome else {
                return Err(incompatible());
            };
            azami_cli::TaskReportsArgs::check_reply(&request, &result)?;
            azami_cli::write_task_reports(&mut output, *result, json, language)?;
            (selected, None)
        }
        _ => return Ok(false),
    };
    publish_single_member_result(
        io::stdout().lock(),
        &output,
        &selected,
        recorded.as_ref(),
        json,
    )?;
    Ok(true)
}

fn publish_single_member_result(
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
fn write_recovery_keeps_the_original_placement_and_targets() {
    let original = PrepareFormationEntryResponse {
        actors: vec![FormationEntryActor {
            team_id: "run:fixture".into(),
            member_id: "member-1".into(),
            placement_event_id: "original-placement".into(),
            ..Default::default()
        }],
        target_ids: vec!["task:first".into(), "task:second".into()],
        ..Default::default()
    };
    let mut fresh = original.clone();
    fresh.actors[0].team_name = Some("Renamed Team".into());
    assert!(same_write_scope(&fresh, &original));

    fresh.target_ids.swap(0, 1);
    assert!(!same_write_scope(&fresh, &original));

    fresh = original.clone();
    fresh.actors[0].placement_event_id = "new-placement".into();
    assert!(!same_write_scope(&fresh, &original));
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
            azami_client::SubmitReportResponse {
                report_id: "report:fixture".into(),
                notification_waiting: Some(true),
                ..Default::default()
            },
            azami_client::ReportKind::Result,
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
            "azami team show 'run:fixture'",
            json,
            Language::English,
        )
        .unwrap();
        for (output, recorded, id, next) in [
            (
                report,
                written,
                "report-command",
                "azami task read 'task:fixture' --team='run:fixture' --history",
            ),
            (
                created_output,
                created,
                "create-command",
                "azami team show 'run:fixture'",
            ),
        ] {
            let failure =
                publish_single_member_result(ClosedOutput, &output, &actor, Some(&recorded), json)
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

pub(super) async fn read_message(
    team: Option<&str>,
    request: &azami_client::team_messages::TeamMessageRequest,
) -> Result<(MemberArgs, Result<WireResult, Failure>), Failure> {
    let selector = MemberArgs {
        run: team.unwrap_or_default().into(),
        as_member: String::new(),
    };
    let deadline = deadline().await?;
    read_message_from(&selector, request, &mut None, deadline).await
}

async fn read_message_from(
    selector: &MemberArgs,
    request: &TeamMessageRequest,
    binding: &mut Option<MemberConnectionBinding>,
    deadline: Instant,
) -> Result<(MemberArgs, Result<WireResult, Failure>), Failure> {
    let intent = Intent::MessageRead(request);
    let Some(proof) = prepare(selector, intent, None, false, binding, deadline).await? else {
        return Err(incompatible());
    };
    let actor = actor(&proof)?;
    let command = WireCommand::ReadMessage(Box::new(request.clone()));
    let result = execute_read(proof, &actor, command, intent, binding, deadline).await;
    Ok((actor, result))
}

pub(super) enum ContextViews {
    Status(Vec<azami_client::ReadRunStatusResponse>),
    Inbox(Vec<azami_client::ReadInboxResponse>),
    Teams(azami_client::ListActiveTeamsResponse),
    Panes(azami_client::ListMemberPanesResponse),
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
    let deadline = deadline().await?;
    let Some(prepared) = prepare(&selector, intent, None, false, binding, deadline).await? else {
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
    let positional_team_help = match intent {
        Intent::MemberList => Some("azami member list --help"),
        Intent::TeamShow => Some("azami team show --help"),
        _ => None,
    };
    if let Some(help) = positional_team_help
        && team.is_none()
        && actors.len() > 1
    {
        let mut candidates: Vec<_> = actors.iter().map(|actor| actor.run.clone()).collect();
        candidates.sort();
        candidates.dedup();
        return Err(Failure::PositionalTeamAmbiguous {
            candidates: format_candidates(&candidates),
            help,
        });
    }
    let scoped_team = if team.is_some_and(team_selector_is_name) {
        actors.first().ok_or_else(incompatible)?.run.clone()
    } else {
        selector.run.clone()
    };
    let retry_selector = MemberArgs {
        run: scoped_team.clone(),
        as_member: selector.as_member,
    };
    let recipients_only = matches!(intent, Intent::MemberList) && team.is_some();
    let request = match intent {
        Intent::TaskList { cursor, open_only } => {
            WireCommand::from(azami_client::ReadInboxRequest {
                run_id: scoped_team,
                cursor: cursor.map(str::to_owned),
                open_only,
                ..Default::default()
            })
        }
        Intent::TeamList(request) => WireCommand::from(request.clone()),
        Intent::PaneList => WireCommand::from(azami_client::ListMemberPanesRequest::default()),
        Intent::MemberShow | Intent::MemberList | Intent::TeamShow => {
            WireCommand::from(azami_client::ReadRunStatusRequest {
                run_id: scoped_team,
                message_recipients_only: recipients_only,
                ..Default::default()
            })
        }
        _ => return Err(Failure::InvalidArguments),
    };
    let result = execute_read(
        prepared,
        &retry_selector,
        request,
        intent,
        binding,
        deadline,
    )
    .await?;
    let views = match (intent, result) {
        (Intent::TaskList { cursor, .. }, WireResult::TaskList(pages))
            if pages.contexts.len() == actors.len()
                && pages.contexts.iter().all(|page| {
                    page.scoped_cursors || cursor.is_none() && page.next_after.is_none()
                }) =>
        {
            ContextViews::Inbox(pages.contexts)
        }
        (
            Intent::MemberShow | Intent::MemberList | Intent::TeamShow,
            WireResult::Statuses(statuses),
        ) if statuses.contexts.len() == actors.len()
            && statuses
                .contexts
                .iter()
                .zip(&actors)
                .all(|(status, actor)| status_matches_context(status, actor, recipients_only)) =>
        {
            ContextViews::Status(statuses.contexts)
        }
        (Intent::TeamList(_), WireResult::Teams(teams)) => ContextViews::Teams(*teams),
        (Intent::PaneList, WireResult::Panes(panes)) => ContextViews::Panes(*panes),
        _ => return Err(incompatible()),
    };
    let origin = binding.as_ref().ok_or_else(incompatible)?.origin.clone();
    Ok(Some(PreparedContexts {
        actors,
        views,
        origin,
    }))
}

fn status_matches_context(
    status: &azami_client::ReadRunStatusResponse,
    actor: &MemberArgs,
    recipients_only: bool,
) -> bool {
    status.run_id == actor.run
        && if recipients_only {
            status.message_recipients.is_set()
        } else {
            status.member_overview.is_set()
        }
}

#[cfg(test)]
#[test]
fn shared_status_requires_the_projection_for_the_prepared_context() {
    let actor = MemberArgs {
        run: "run:fixture".into(),
        as_member: "member-fixture".into(),
    };
    let mut status = azami_client::ReadRunStatusResponse {
        run_id: actor.run.clone(),
        ..Default::default()
    };
    assert!(!status_matches_context(&status, &actor, false));
    assert!(!status_matches_context(&status, &actor, true));

    status.member_overview = Some(azami_client::RunMemberOverview {
        scope: "none".into(),
        ..Default::default()
    })
    .into();
    assert!(status_matches_context(&status, &actor, false));
    assert!(!status_matches_context(&status, &actor, true));

    status.member_overview = None.into();
    status.message_recipients = Some(Default::default()).into();
    assert!(status_matches_context(&status, &actor, true));
    assert!(!status_matches_context(&status, &actor, false));
    status.run_id = "run:other".into();
    assert!(!status_matches_context(&status, &actor, true));
}

pub(super) async fn wait_reader(
    args: &azami_cli::task_wait::TaskWaitArgs,
    binding: &mut Option<MemberConnectionBinding>,
    expected_placement: Option<&str>,
    wait_deadline: Instant,
    checkpoint: &mut Option<std::io::Result<super::open_wait_checkpoint::Checkpoint>>,
) -> Result<(MemberArgs, azami_client::formation_entry::ReportWaitStart), Failure> {
    let open = args.tasks.is_empty();
    let first = open && expected_placement.is_none();
    let mut selected = args.actor.clone();
    let mut targets = args.tasks.clone();
    let mut pinned = None::<Vec<_>>;
    let mut retry = super::TaskWaitPolling::new(1);
    let mut preparation_observation = None;
    while Instant::now() < wait_deadline {
        let deadline = super::wait_preparation_deadline(wait_deadline)?;
        let attempt = async {
            let intent = if open {
                Intent::TaskWaitOpen
            } else {
                Intent::TaskWait { tasks: &targets }
            };
            let prepared = prepare(&selected, intent, None, false, binding, deadline)
                .await?
                .ok_or_else(incompatible)?;
            let current = actor(&prepared)?;
            // The first Prepare resolves short selectors. Every reprepare
            // sends and checks the already pinned canonical targets.
            let resolving_targets = pinned.is_none()
                && expected_placement.is_none()
                && targets
                    .iter()
                    .any(|target| azami_formation::ShortReference::parse(target).is_some());
            if !resolving_targets && prepared.scope.target_ids != targets {
                return Err(incompatible());
            }
            if let Some(actors) = &pinned {
                if !same_seats(&prepared.scope.actors, actors) {
                    return Err(Failure::MemberConnection(ClientError::MemberBinding(
                        MemberBindingFailure::BindingChanged,
                    )));
                }
            } else {
                if (!selected.run.is_empty()
                    && !team_selector_is_name(&selected.run)
                    && selected.run != current.run)
                    || (!selected.as_member.is_empty() && selected.as_member != current.as_member)
                {
                    return Err(Failure::MemberConnection(
                        ClientError::MemberCredentialRejected,
                    ));
                }
                if !prepared.scope.capabilities.iter().any(|capability| {
                    capability == azami_client::formation_entry::WAIT_BATCH_CAPABILITY
                }) {
                    return Err(incompatible());
                }
                selected = current;
                targets.clone_from(&prepared.scope.target_ids);
                pinned = Some(prepared.scope.actors.clone());
            }
            let request = if first {
                let mut request = azami_client::formation_entry::ReadOpenTaskWait {
                    after: args.open_wait_after(&selected)?,
                    progress: args.progress,
                    ..Default::default()
                };
                #[cfg(unix)]
                if args.after.is_none()
                    && checkpoint.is_none()
                    && let [actor] = prepared.scope.actors.as_slice()
                    && let Some(binding) = binding.as_ref()
                {
                    *checkpoint = super::open_wait_checkpoint::Checkpoint::load(
                        &binding.origin,
                        &selected,
                        &actor.placement_event_id,
                        args.progress,
                    );
                }
                if let Some(Ok(checkpoint)) = checkpoint {
                    checkpoint.apply(&mut request);
                }
                Some(request)
            } else {
                None
            };
            prepared
                .start_report_reader(expected_placement, request)
                .await
                .map_err(Failure::MemberConnection)
        }
        .await
        .map_err(|error| task_wait_preparation_failure(error, wait_deadline));
        match attempt {
            Ok(start) => return Ok((selected, start)),
            Err(Failure::MemberConnection(ClientError::ProtocolIncompatible)) if open => {
                return Err(Failure::OpenTaskWaitUnsupported);
            }
            Err(Failure::MemberConnection(error))
                if open && error.code() == "run_actor_required" =>
            {
                return Err(Failure::OpenTaskWaitCoordinator);
            }
            Err(Failure::MemberConnection(
                error @ ClientError::MemberBinding(MemberBindingFailure::ObservationUnavailable(
                    Some(azami_client::MemberObservationStage::ServerPrepare),
                )),
            )) => preparation_observation = Some(error),
            Err(error) if report_observation_interrupted(&error) => {}
            Err(Failure::MemberConnection(
                ClientError::FormationIssuerChanged | ClientError::Unavailable,
            )) if pinned.is_some() || expected_placement.is_some() || first => {}
            Err(
                Failure::MemberPreparationTimedOut { .. }
                | Failure::MemberConnection(ClientError::WaitPreparationDeadlineExceeded(_)),
            ) if first => {}
            Err(error @ Failure::TaskWaitTimeout { .. }) => {
                return Err(preparation_observation.map_or(error, Failure::MemberConnection));
            }
            Err(error) => return Err(error),
        }
        let now = Instant::now();
        if now >= wait_deadline {
            break;
        }
        tokio::time::sleep_until((now + retry.delay(false)).min(wait_deadline)).await;
    }
    if let Some(error) = preparation_observation {
        return Err(Failure::MemberConnection(error));
    }
    Err(Failure::task_wait_timeout(
        args.open_wait_command(args.after.as_deref(), false),
    ))
}

pub(super) fn write_prepared_scoped_read(
    prepared: PreparedContexts,
    inbox: Option<&azami_cli::InboxArgs>,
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
        _ => return Err(incompatible()),
    }
    let mut values = Vec::new();
    let mut terminal = Vec::new();
    for actor in prepared.actors {
        let mut body = Vec::new();
        if let Some(page) = pages.next() {
            let args = inbox.ok_or_else(incompatible)?;
            let restart = args.team_command(&actor.run);
            azami_cli::InboxArgs::render_page(
                page,
                &restart,
                args.all,
                args.cursor().is_some(),
                &mut body,
                json,
                language,
            )?;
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
        append_scoped_context(&actor, body, json, &mut values, &mut terminal)?;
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

fn rebind_coordinator_failure(error: Failure) -> Failure {
    use azami_client::MemberBindingFailure;
    match error {
        Failure::MemberSelection(azami_cli::member_selection::SelectionError::NoMatch)
        | Failure::MemberConnection(ClientError::MemberBinding(
            MemberBindingFailure::NoPaneContext
            | MemberBindingFailure::CallerSessionMismatch
            | MemberBindingFailure::BindingChanged,
        )) => Failure::CoordinatorRecoveryNeedsMove(Box::new(error)),
        other => other,
    }
}

fn rebind_member_id(
    overview: &azami_client::RunMemberOverview,
    target: &str,
    actor: &MemberArgs,
) -> Result<String, Failure> {
    azami_cli::member_current::select_overview_member(
        overview.members.iter().filter(|row| row.seat.is_set()),
        target,
    )
    .map(str::to_owned)
    .ok_or_else(|| {
        let failure = Failure::RebindMemberNotFound {
            inspect: format!(
                "azami member list {}",
                azami_cli::quote_shell_word(&actor.run)
            ),
        };
        failure.for_member(actor)
    })
}

pub(super) async fn move_member(
    args: azami_cli::MoveSeat,
    binding: &mut Option<MemberConnectionBinding>,
    json: bool,
    language: Language,
) -> Result<(), Failure> {
    use azami_cli::member_current::rebind_message;
    use azami_client::formation_entry::RebindMember;

    let mut selector = MemberArgs {
        run: args.team.clone(),
        as_member: String::new(),
    };
    let command_id = &args.command_id;
    if command_id.trim().is_empty() || command_id.chars().any(char::is_control) {
        return Err(Failure::InvalidArguments);
    }
    let mut member_id = args.member.clone();
    if !args.reconcile {
        let contexts = contexts(
            (!args.team.is_empty()).then_some(args.team.as_str()),
            Intent::MemberShow,
            binding,
        )
        .await
        .map_err(rebind_coordinator_failure)?
        .ok_or_else(incompatible)?;
        let ContextViews::Status(statuses) = contexts.views else {
            return Err(incompatible());
        };
        let mut coordinators =
            contexts
                .actors
                .into_iter()
                .zip(&statuses)
                .filter_map(|(actor, status)| {
                    status
                        .member_overview
                        .as_option()
                        .filter(|overview| overview.scope == "run")
                        .map(|overview| (actor, overview))
                });
        if let Some((actor, overview)) = coordinators.next() {
            if coordinators.next().is_some() {
                return Err(Failure::MemberSelection(
                    azami_cli::member_selection::SelectionError::Ambiguous,
                ));
            }
            member_id = rebind_member_id(overview, &member_id, &actor)?;
            selector = actor;
        }
    }
    let intent = Intent::MemberRebind {
        member: &member_id,
        target: &args.pane,
    };
    let proof = prepare(
        &selector,
        intent,
        Some(command_id),
        args.reconcile,
        binding,
        deadline().await?,
    )
    .await
    .map_err(rebind_coordinator_failure)?
    .ok_or_else(incompatible)?;
    let selected = actor(&proof)?;
    if !selector.as_member.is_empty()
        && (selector.run != selected.run || selector.as_member != selected.as_member)
    {
        return Err(Failure::MemberConnection(
            ClientError::MemberCredentialRejected,
        ));
    }
    let prepared = proof;
    let request = WireCommand::from(RebindMember {
        team_id: selected.run.clone(),
        member_id: member_id.clone(),
        target: args.pane.clone(),
        command_id: command_id.clone(),
        ..Default::default()
    });
    let team = azami_cli::quote_shell_word(&selected.run);
    let member = azami_cli::quote_shell_word(&member_id);
    let inspect = format!(
        "azami member move {member} {} --team {team} --command-id {}",
        azami_cli::quote_shell_word(&args.pane),
        azami_cli::quote_shell_word(command_id)
    );
    let response = prepared.execute(request).await.map_err(|error| {
        Failure::RunWrite {
            error,
            subcommand: "member-rebind",
            command_id: Some(command_id.clone()),
            inspect_command: Some(inspect),
        }
        .for_member(&selected)
    })?;
    let mut output = Vec::new();
    let mut line = |text: String| writeln!(&mut output, "{text}").map_err(Failure::OutputFailed);
    let seat_value = |seat: &azami_client::PickerSeat| {
        serde_json::json!({
            "member_id": seat.member_id, "role_id": seat.role_id,
            "node_id": seat.node_id, "target_id": seat.pane_id, "short_session_id": seat.session_id,
        })
    };
    let seat_text = |seat: &azami_client::PickerSeat| {
        format!(
            "{} ({}) {} / {} [{}]",
            seat.member_id.escape_debug(),
            seat.role_id.escape_debug(),
            seat.node_id.escape_debug(),
            seat.pane_id.escape_debug(),
            seat.session_id.escape_debug(),
        )
    };
    match response {
        WireResult::MemberRebound(result) => {
            let seat = result.restored.as_option().ok_or_else(incompatible)?;
            let next = format!("azami task list --team {team}");
            let guidance = rebind_message(language, "continue");
            let inspect = azami_cli::team_inspection_command(&selected.run);
            let registrations = &result.registered_deliveries;
            let mut next_commands = vec![&next];
            if !registrations.is_empty() {
                next_commands.push(&inspect);
            };
            if json {
                azami_cli::write_json(&mut output, &serde_json::json!({"result":{
                    "team_id": selected.run, "command_id": command_id, "restored": seat_value(seat),
                    "unsent_task_ids": result.unsent_task_ids,
                    "registered_deliveries": registrations.iter().map(|row| serde_json::json!({
                        "task_id": row.task_id, "delivery_id": row.delivery_id, "state": "input_unconfirmed_at_registration",
                    })).collect::<Vec<_>>(), "next_commands": next_commands, "guidance": guidance,
                }})).map_err(Failure::OutputFailed)?;
            } else {
                line(format!(
                    "{} {}",
                    rebind_message(language, "restored"),
                    seat_text(seat)
                ))?;
                if !result.unsent_task_ids.is_empty() {
                    line(rebind_message(language, "unsent"))?;
                    for task in result.unsent_task_ids {
                        line(format!("  {}", task.escape_debug()))?;
                    }
                }
                if !registrations.is_empty() {
                    line(rebind_message(language, "registered"))?;
                    for row in registrations {
                        line(format!(
                            "  {} / {}",
                            row.task_id.escape_debug(),
                            row.delivery_id.escape_debug()
                        ))?;
                    }
                    line(format!("  {inspect}"))?;
                }
                line(guidance)?;
                line(format!("  {next}"))?;
            }
        }
        _ => return Err(incompatible().for_member(&selected)),
    }
    publish_single_member_result(io::stdout().lock(), &output, &selected, None, json)
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(super) async fn prepare_managed_restart(
    selector: &MemberArgs,
    member: &str,
    command: &str,
    fresh: bool,
    binding: &mut Option<MemberConnectionBinding>,
) -> Result<(MemberArgs, PreparedFormationEntry), Failure> {
    let proof = prepare(
        selector,
        Intent::MemberRestart { member, fresh },
        Some(command),
        false,
        binding,
        deadline().await?,
    )
    .await
    .and_then(|proof| proof.ok_or_else(incompatible))
    .map_err(|error| Failure::SelectedActor {
        mode: "member",
        error: Box::new(error),
    })?;
    Ok((actor(&proof)?, proof))
}
