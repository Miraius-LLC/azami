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

struct MessagePreparation<'a> {
    request: PrepareTeamMessage,
    accepted: &'a mut Option<(MemberArgs, String)>,
}

#[derive(Default)]
struct EntryPreparation<'a> {
    pane: Option<TargetId>,
    message: Option<MessagePreparation<'a>>,
    seating_lookup: Option<Vec<u8>>,
}

#[cfg(feature = "bundled-herdr")]
pub(super) async fn close_from_picker(
    selector: &MemberArgs,
    origin: &MemberConnectionBinding,
    command_id: &str,
    confirmed_seating_revision: Option<u64>,
    language: Language,
) -> Result<azami_client::EndRunResponse, Failure> {
    let mut binding = Some(origin.clone());
    let deadline = deadline().await? + azami_client::TEAM_CLOSE_NOTICE_WAIT;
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
        .execute_team_close(command.into())
        .await
        .map_err(|failure| {
            azami_cli::team_close_notice_failure(failure, &selected.run, command_id)
        })?;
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
    entry: EntryPreparation<'_>,
) -> Result<Option<PreparedFormationEntry>, Failure> {
    use azami_client::formation_entry::Targets;

    let EntryPreparation {
        pane,
        message,
        seating_lookup,
    } = entry;
    let configuration = match pane {
        Some(pane) => MemberConfiguration::for_pane(pane)?,
        None => MemberConfiguration::capture().await?,
    };
    let settings = configuration.resolve()?;
    let (_, selected) = tokio::time::timeout_at(
        deadline,
        configured_member_binding(&configuration, &settings, binding),
    )
    .await
    .map_err(|_| Failure::MemberPreparationTimedOut {
        deadline: deadline.into_std(),
    })??;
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
                message_write: message
                    .as_ref()
                    .map(|message| message.request.clone())
                    .into(),
                ..Default::default()
            },
            deadline,
            |ids| candidates = ids,
        )
        .await
        .map_err(|error| {
            use azami_cli::{member_selection, task_selection};
            match error.code() {
                "message_audience_empty" => {
                    super::team_messages::empty_announcement(candidates, false)
                }
                "team_name_not_found" => Failure::TeamNameNotFound { operator: false },
                "team_name_ambiguous" => ambiguous_team_ids(candidates),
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
                "task_selection_no_match" => {
                    Failure::TaskSelection(task_selection::SelectionError::NoMatch)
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
        if let Some(message) = message {
            let id = &proof.scope.message_command_id;
            if id.is_empty()
                || id.chars().any(char::is_control)
                || command_id.is_some_and(|expected| expected != id)
            {
                return Err(incompatible());
            }
            *message.accepted = Some((self::actor(proof)?, id.clone()));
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
    use MessageCallError as Error;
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
    let mut accepted = None;
    let proof = prepare_entry(
        &selector,
        intent,
        None,
        false,
        &mut binding,
        deadline,
        EntryPreparation {
            message: Some(MessagePreparation {
                request: draft,
                accepted: &mut accepted,
            }),
            ..Default::default()
        },
    )
    .await;
    let Some((actor, id)) = accepted else {
        return Err(proof.err().unwrap_or_else(incompatible));
    };
    let Ok(Some(proof)) = proof else {
        return Ok((actor, id, Err(Error::Unknown)));
    };
    let result = MessageSender::Member(&actor, &mut binding)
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

pub(super) enum MessageSender<'a> {
    Member(&'a MemberArgs, &'a mut Option<MemberConnectionBinding>),
    Operator(&'a Client),
}

impl MessageSender<'_> {
    pub(super) async fn prepare_operator(
        client: &Client,
        intent: Intent<'_>,
        command_id: Option<&str>,
        message: Option<PrepareTeamMessage>,
        deadline: Instant,
        skipped_teams: impl FnMut(Vec<String>) + Send,
    ) -> Result<PreparedFormationEntry, MessageCallError> {
        let is_write = message.is_some();
        let proof = client
            .clone()
            .prepare_formation_entry_until_with_candidates(
                PrepareFormationEntryRequest {
                    version: 1,
                    route: i32::from(intent.route() as u8).into(),
                    command_id: command_id.unwrap_or_default().to_owned(),
                    payload_digest: intent.payload_digest().to_vec(),
                    operator_message: true,
                    message_write: message.into(),
                    ..Default::default()
                },
                deadline,
                skipped_teams,
            )
            .await
            .map_err(MessageCallError::from_shared)?
            .ok_or(ClientError::ProtocolIncompatible)?;
        let id = &proof.scope.message_command_id;
        if is_write
            && (id.is_empty()
                || id.chars().any(char::is_control)
                || command_id.is_some_and(|expected| expected != id))
        {
            return Err(ClientError::ProtocolIncompatible.into());
        }
        Ok(proof)
    }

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
        let result = match self {
            Self::Member(actor, binding) => read_message_from(actor, &request, binding, deadline)
                .await
                .and_then(|(_, outcome)| outcome)
                .map_err(|_| MessageCallError::Unknown)?,
            Self::Operator(client) => {
                let proof = Self::prepare_operator(
                    client,
                    Intent::MessageRead(&request),
                    None,
                    None,
                    deadline,
                    |_| {},
                )
                .await?;
                proof
                    .execute(WireCommand::ReadMessage(Box::new(request)))
                    .await
                    .map_err(MessageCallError::from_shared)?
            }
        };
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
        let proof = match self {
            Self::Member(actor, binding) => prepare_entry(
                actor,
                intent,
                Some(id),
                false,
                binding,
                deadline,
                EntryPreparation {
                    message: Some(MessagePreparation {
                        request,
                        accepted: &mut None,
                    }),
                    ..Default::default()
                },
            )
            .await
            .map_err(|_| Error::Unknown)?
            .ok_or(Error::Unknown)?,
            Self::Operator(client) => {
                Self::prepare_operator(client, intent, Some(id), Some(request), deadline, |_| {})
                    .await
                    .map_err(|_| Error::Unknown)?
            }
        };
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
    request: &azami_client::SubmitReportRequest,
    retry: String,
) -> Failure {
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
            let quoted = azami_cli::quote_shell_word(&path.to_string_lossy());
            format!("{retry} < {quoted} && rm -- {quoted}")
        });
    #[cfg(not(any(unix, windows)))]
    let _ = (origin, request);
    Failure::ReportRetry {
        error,
        retry_command: retry,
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
    request: impl FnOnce(&MemberArgs) -> WireCommand,
    binding: &mut Option<MemberConnectionBinding>,
) -> Result<(MemberArgs, String, WireResult), Failure> {
    let deadline = deadline().await?;
    let prepared = prepare(selector, intent, Some(id), false, binding, deadline)
        .await
        .map_err(|error| Failure::SelectedActor {
            mode: "member",
            error: Box::new(error),
        })?
        .ok_or_else(incompatible)?;
    let selected = actor(&prepared)?;
    let command = request(&selected);
    let original = prepared.scope.clone();
    let result = match prepared.execute_task_completion(command.clone()).await {
        Err(azami_client::TaskCompletionError::Client(ClientError::OutcomeUnknown)) => {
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
        let failure = azami_cli::task_completion_failure(
            error,
            subcommand,
            id,
            azami_cli::team_inspection_command(&selected.run, false),
            &selected.run,
        )
        .for_member(&selected);
        let (task, reason) = match &command {
            WireCommand::CloseTask(request) => (&request.assignment_id, None),
            WireCommand::CancelTask(request) => (&request.assignment_id, Some(&request.reason)),
            _ => return failure,
        };
        let word = azami_cli::quote_shell_word;
        let mut retry = format!(
            "azami task {subcommand} --task={} --team={} --command-id={}",
            word(task),
            word(&selected.run),
            word(id),
        );
        if let Some(reason) = reason {
            retry.push_str(&format!(" --reason={}", word(reason)));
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
    if let Some(seating) = action.member_seating(&selector)? {
        let deadline = deadline().await?;
        let prepared = prepare_entry(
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
    let (intent, id, request) = match action {
        RunSubcommand::Rename {
            name, command_id, ..
        } => {
            action.validate_proposed_name()?;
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
    let preparation_deadline = if rename {
        deadline().await?
    } else {
        azami_client::formation_entry::invocation_deadline().ok_or_else(incompatible)?
    };
    let prepared = prepare(
        &selector,
        intent,
        Some(&id),
        false,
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
                "member_selection_no_match" if rename => Failure::TeamRenameAuthorityLost {
                    inspect: azami_cli::team_inspection_command(&selector.run, true),
                },
                "member_selection_no_match" => Failure::ExplicitTeamSeatUnavailable {
                    inspect: format!(
                        "azami team show --operator --team {}",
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
    let result = if rename {
        prepared.execute(request).await.map_err(|error| {
            azami_cli::team_rename_failure(error, &selected.run, &id, false).for_member(&selected)
        })?
    } else {
        prepared
            .execute_team_close(request)
            .await
            .map_err(|error| {
                azami_cli::team_close_notice_failure(error, &selected.run, &id)
                    .for_member(&selected)
            })?
    };
    let mut output = Vec::new();
    let recorded = match result {
        WireResult::RenamedTeam(result) if rename => Some(azami_cli::write_team_rename_result(
            &mut output,
            *result,
            id,
            false,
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

pub(super) async fn dispatch_single_task(
    command: &mut Command,
    binding: &mut Option<MemberConnectionBinding>,
    saved_input: &mut Option<String>,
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
                azami_cli::team_inspection_command(&selected.run, false),
                json,
                language,
            )
            .map_err(|error| error.for_member(&selected))?;
            (selected, Some(recorded))
        }
        Command::Task(TaskCommand::Cancel(args)) if args.member_actor().is_some() => {
            let selector = args.member_actor().ok_or(Failure::InvalidArguments)?;
            let request = args.prepare_request();
            let (selected, id, result) = complete_task(
                &selector,
                Intent::TaskCancel {
                    task: &request.assignment_id,
                    reason: &request.reason,
                },
                &request.command_id,
                "cancel",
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
                azami_cli::team_inspection_command(&selected.run, false),
                json,
                language,
            )
            .map_err(|error| error.for_member(&selected))?;
            (selected, Some(recorded))
        }
        Command::Task(TaskCommand::Create(args)) => {
            let deadline = deadline().await?;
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
                deadline,
            )
            .await
            .map_err(|failure| match failure {
                Failure::MemberConnection(ClientError::OutcomeUnknown) => {
                    create_outcome_unknown(&request.command_id, None)
                }
                Failure::MemberConnection(error) if reconcile_only && error.retry_safe() => {
                    create_outcome_unknown(&request.command_id, None)
                }
                Failure::MemberPreparationTimedOut { .. } if reconcile_only => {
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
            let outcome = execute_write(
                prepared,
                WireCommand::from(request.clone()),
                Intent::TaskCreate {
                    recipient: &request.member_id,
                    summary: &request.summary,
                    editable_paths: &request.editable_paths,
                    acceptance: &request.acceptance_criteria,
                },
                &id,
                reconcile_only,
                binding,
                deadline,
            )
            .await
            .map_err(|error| {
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
            let configuration = MemberConfiguration::capture().await?;
            let settings = configuration.resolve()?;
            let budget_ms = settings.unary_deadline_ms.value.get();
            let configured_origin = settings
                .server_url
                .as_ref()
                .map(|server| server.value.as_str());
            let preserve_result =
                |error, binding: &Option<MemberConnectionBinding>, request: &_, retry| {
                    let origin = binding
                        .as_ref()
                        .map(|binding| binding.origin.as_str())
                        .or(configured_origin);
                    preserve_report_retry(error, origin, request, retry)
                };
            // Read stdin once, keeping the original bytes for confirmed legacy fallback.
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
                    preserve_result(error, binding, &request, retry)
                } else {
                    args.selection_failure(failure)
                }
            })?
            else {
                if reconcile_only {
                    return Err(report_outcome_unknown(&request.command_id, &args.actor.run));
                }
                if azami_formation::ShortReference::parse(&request.assignment_id).is_some() {
                    return Err(Failure::task_full_id_required(&args.actor.run));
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
                        preserve_result(error, binding, &request, retry)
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
                "azami task read 'task:fixture' --team='run:fixture' --history",
            ),
            (
                created_output,
                created,
                "create-command",
                "azami team show --team='run:fixture'",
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
) -> Result<Option<(MemberArgs, azami_client::formation_entry::ReportWaitStart)>, Failure> {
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
            let Some(prepared) = prepare(&selected, intent, None, false, binding, deadline).await?
            else {
                return if pinned.is_some() || expected_placement.is_some() {
                    Err(incompatible())
                } else {
                    Ok(None)
                };
            };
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
                .map(Some)
                .map_err(Failure::MemberConnection)
        }
        .await
        .map_err(|error| task_wait_preparation_failure(error, wait_deadline));
        match attempt {
            Ok(start) => return Ok(start.map(|start| (selected, start))),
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
        )) => Failure::CoordinatorRecoveryNeedsOwner(Box::new(error)),
        other => other,
    }
}

fn rebind_member_id(
    overview: &azami_client::RunMemberOverview,
    target: &str,
    actor: &MemberArgs,
    operator: bool,
) -> Result<String, Failure> {
    azami_cli::member_current::select_overview_member(
        overview.members.iter().filter(|row| row.seat.is_set()),
        target,
    )
    .map(str::to_owned)
    .ok_or_else(|| {
        let mode = if operator { " --operator" } else { "" };
        let failure = Failure::RebindMemberNotFound {
            inspect: format!(
                "azami member list --team {}{mode}",
                azami_cli::quote_shell_word(&actor.run)
            ),
        };
        if operator {
            failure.for_operator()
        } else {
            failure.for_member(actor)
        }
    })
}

pub(super) async fn rebind_member(
    args: &azami_cli::member_current::RebindArgs,
    binding: &mut Option<MemberConnectionBinding>,
    json: bool,
    language: Language,
) -> Result<(), Failure> {
    use azami_cli::member_current::rebind_message;
    use azami_client::formation_entry::{PreviewMemberRebind, RebindMember};

    let mut selector = MemberArgs {
        run: args.team.clone().unwrap_or_default(),
        as_member: String::new(),
    };
    let command_id = args.command_id();
    let target = args.target.as_ref().map(|target| {
        azami_formation::ShortReference::parse(target)
            .map_or_else(|| target.clone(), |reference| reference.to_string())
    });
    let lookup = args.operator && args.target.is_none() && command_id.is_some();
    if ((args.operator || args.reconcile)
        && !selector
            .run
            .strip_prefix("run:")
            .is_some_and(|id| !id.is_empty()))
        || (!args.operator && args.target.is_none() && command_id.is_some())
        || args.member.trim().is_empty()
        || args
            .team
            .as_ref()
            .is_some_and(|team| team.trim().is_empty())
        || args
            .target
            .as_ref()
            .is_some_and(|target| target.trim().is_empty())
        || command_id
            .as_ref()
            .is_some_and(|id| id.trim().is_empty() || id.chars().any(char::is_control))
    {
        return Err(Failure::InvalidArguments);
    }
    let operator_client = args
        .operator
        .then(super::configured_operator_client)
        .transpose()
        .map_err(Failure::for_operator)?;
    let mut member_id = args.member.clone();
    if !args.reconcile && !lookup {
        if let Some(client) = &operator_client {
            let status = client
                .read_run_status(azami_client::ReadRunStatusRequest {
                    run_id: selector.run.clone(),
                    ..Default::default()
                })
                .await
                .map_err(|error| Failure::OperatorConnection(error).for_operator())?;
            let overview = status
                .member_overview
                .as_option()
                .filter(|overview| status.run_id == selector.run && overview.scope == "run")
                .ok_or_else(|| incompatible().for_operator())?;
            member_id = rebind_member_id(overview, &member_id, &selector, true)?;
        } else {
            let contexts = contexts(args.team.as_deref(), Intent::MemberShow, binding)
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
                member_id = rebind_member_id(overview, &member_id, &actor, false)?;
                selector = actor;
            }
        }
    }
    let intent = match (target.as_deref(), lookup) {
        (Some(target), _) => Intent::MemberRebind {
            member: &member_id,
            target,
        },
        (None, true) => Intent::MemberRebind {
            member: &member_id,
            target: "",
        },
        (None, false) => Intent::MemberRebindPreview { member: &member_id },
    };
    let (prepared, selected) = if let Some(client) = operator_client {
        let deadline = client
            .formation_entry_deadline()
            .map_err(|error| Failure::OperatorConnection(error).for_operator())?;
        let proof = client
            .prepare_formation_entry_until_with_candidates(
                azami_client::formation_entry::PrepareFormationEntryRequest {
                    version: 1,
                    route: i32::from(intent.route() as u8).into(),
                    team_id: selector.run.clone(),
                    target_ids: vec![member_id.clone()],
                    command_id: command_id.clone().unwrap_or_default(),
                    payload_digest: intent.payload_digest().to_vec(),
                    reconcile_only: lookup,
                    ..Default::default()
                },
                deadline,
                |_| {},
            )
            .await
            .map_err(|error| Failure::OperatorConnection(error).for_operator())?
            .ok_or_else(|| incompatible().for_operator())?;
        (proof, selector)
    } else {
        let proof = prepare(
            &selector,
            intent,
            command_id.as_deref(),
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
        (proof, selected)
    };
    let request = match (target.as_ref(), command_id.as_ref()) {
        (target, Some(id)) => WireCommand::from(RebindMember {
            team_id: selected.run.clone(),
            member_id: member_id.clone(),
            target: target.cloned().unwrap_or_default(),
            command_id: id.clone(),
            ..Default::default()
        }),
        _ => WireCommand::from(PreviewMemberRebind {
            team_id: selected.run.clone(),
            member_id: member_id.clone(),
            ..Default::default()
        }),
    };
    let team = azami_cli::quote_shell_word(&selected.run);
    let operator = if args.operator { " --operator" } else { "" };
    let member = azami_cli::quote_shell_word(&member_id);
    let candidate_command = |target: &str| {
        format!(
            "azami member rebind {member} {} --team {team}",
            azami_cli::quote_shell_word(target),
        )
    };
    let preview = format!("azami member rebind {member} --team {team}");
    let response = prepared.execute(request).await.map_err(|error| {
        let target_changed = matches!(
            error.code(),
            "target_session_ineligible" | "seat_binding_changed"
        );
        // A stale target can also be the result of an earlier successful
        // request. Check an explicitly supplied Command ID before picking again.
        let inspect = if target_changed && (args.command_id.is_none() || lookup || args.reconcile) {
            preview
        } else if args.operator
            && !lookup
            && let Some(id) = &command_id
        {
            format!(
                "{} --command-id {}",
                preview,
                azami_cli::quote_shell_word(id)
            )
        } else if !args.operator
            && let (Some(target), Some(id)) = (&target, &command_id)
        {
            format!(
                "{} --command-id {} --reconcile",
                candidate_command(target),
                azami_cli::quote_shell_word(id)
            )
        } else {
            azami_cli::team_inspection_command(&selected.run, false)
        };
        let failure = Failure::RunWrite {
            error,
            subcommand: "member-rebind",
            command_id: command_id.clone(),
            inspect_command: Some(inspect),
        };
        if args.operator {
            failure.for_operator()
        } else {
            failure.for_member(&selected)
        }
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
        WireResult::MemberRebindPreview(result) => {
            let seat = result.previous.as_option().ok_or_else(incompatible)?;
            let guidance = rebind_message(
                language,
                if args.operator {
                    "owner-preview"
                } else {
                    "preview"
                },
            );
            let no_candidates = rebind_message(
                language,
                if args.operator {
                    "owner-no-candidates"
                } else {
                    "no-candidates"
                },
            );
            if json {
                let candidates: Vec<_> = result.candidates.iter().map(|candidate| serde_json::json!({
                    "node_id": candidate.node_id, "target_id": candidate.target_id, "label": candidate.label,
                    "short_session_id": candidate.short_session_id, "target": candidate.target,
                    "next_command": format!("{}{operator}", candidate_command(&candidate.target)),
                    "other_team_seats": candidate.other_team_seats.iter().map(|seat| serde_json::json!({
                        "team_id": seat.team_id, "team_name": seat.team_name, "member_id": seat.member_id,
                    })).collect::<Vec<_>>(),
                })).collect();
                azami_cli::write_json(&mut output, &serde_json::json!({"result":{
                    "team_id": selected.run, "previous": seat_value(seat), "candidates": candidates,
                    "guidance": if candidates.is_empty() { &no_candidates } else { &guidance },
                }})).map_err(Failure::OutputFailed)?;
            } else {
                line(seat_text(seat))?;
                line(if result.candidates.is_empty() {
                    no_candidates
                } else {
                    guidance
                })?;
                for candidate in result.candidates {
                    line(format!(
                        "{} / {} {} [{}]",
                        candidate.node_id.escape_debug(),
                        candidate.target_id.escape_debug(),
                        candidate.label.as_deref().unwrap_or("").escape_debug(),
                        candidate.short_session_id.escape_debug()
                    ))?;
                    if !candidate.other_team_seats.is_empty() {
                        let seats = candidate
                            .other_team_seats
                            .iter()
                            .map(|seat| {
                                let team = seat.team_name.as_deref().unwrap_or(&seat.team_id);
                                format!(
                                    "{} / {}",
                                    team.escape_debug(),
                                    seat.member_id.escape_debug()
                                )
                            })
                            .collect::<Vec<_>>()
                            .join(", ");
                        line(format!(
                            "  {} {seats}",
                            rebind_message(language, "other-team-seats")
                        ))?;
                    }
                    line(format!(
                        "  {}{operator}",
                        candidate_command(&candidate.target)
                    ))?;
                }
            }
        }
        WireResult::MemberRebound(result) => {
            let seat = result.restored.as_option().ok_or_else(incompatible)?;
            let next = format!("azami task list --team {team}");
            let guidance = rebind_message(language, "continue");
            let messages = format!("azami message read --team {team} --history");
            let inspect = azami_cli::team_inspection_command(&selected.run, args.operator);
            let registrations = &result.registered_deliveries;
            let mut next_commands = vec![&next];
            if args.operator {
                next_commands.push(&messages);
            }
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
                if args.operator {
                    line(rebind_message(language, "messages"))?;
                    line(format!("  {messages}"))?;
                }
            }
        }
        _ if args.operator => return Err(incompatible().for_operator()),
        _ => return Err(incompatible().for_member(&selected)),
    }
    if !args.operator {
        return publish_single_member_result(io::stdout().lock(), &output, &selected, None, json);
    }
    let mut stdout = io::stdout().lock();
    if json {
        let mut payload: serde_json::Value = serde_json::from_slice(&output)
            .map_err(|error| Failure::OutputFailed(io::Error::other(error)).for_operator())?;
        payload["actor"] = serde_json::json!({"mode": "operator", "team_id": selected.run});
        write_json(&mut stdout, &payload)
            .map_err(|error| Failure::OutputFailed(error).for_operator())
    } else {
        writeln!(stdout, "Operator | Team: {}", selected.run.escape_debug())
            .and_then(|()| stdout.write_all(&output))
            .map_err(|error| Failure::OutputFailed(error).for_operator())
    }
}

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
