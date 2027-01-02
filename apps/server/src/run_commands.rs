//! Connect entry points for authorized Formation operations.

use std::{collections::BTreeMap, sync::Arc, time::SystemTime};

use axum::Router;
use azami_application::{
    InitialSeating, LoadRunError, RunAuthorizationError, RunCommand, RunCommandError, RunIntent,
    RunLifecycle, RunPrincipal, SeatingCommand,
};
use azami_formation::{
    DeliveryDeferralReason, DeliveryId, EnrolledCreate, FormationDefinition, MemberId, ReportId,
    ReportKind, RoleId, Run, RunId, RunStart, SeatBinding, SeatingActor, SeatingChange, Task,
    TaskId, TransitionError,
};
use azami_protocol::azami::v1::{
    ApplySeatingPlanRequest, ApplySeatingPlanResponse, CancelAssignmentRequest,
    CancelAssignmentResponse, CloseAssignmentRequest, CloseAssignmentResponse,
    CreateAssignmentRequest, CreateAssignmentResponse, Delivery, DeliveryAction,
    DeliveryInputLeaseActive, EndRunRequest, EndRunResponse,
    FORMATION_SERVICE_READ_PICKER_VIEW_SPEC, FORMATION_SERVICE_START_RUN_SPEC,
    ListMemberPanesResponse, MemberPane, Message, ObservationFreshness, PickerSeat, PickerSeating,
    ReadPickerViewRequest, ReadPickerViewResponse, RenameTeamRequest, RenameTeamResponse,
    ReportKind as WireReportKind, SeatTarget, SeatingChange as WireSeatingChange, StartRunRequest,
    StartRunResponse, SubmitReportRequest, SubmitReportResponse, TaskCreateDeliveryStatus,
    WorkerCreateSource, seating_change::Action,
};
use azami_protocol::owned_session::ExternalSession;
use azami_protocol::start_run_id;
use azami_storage::{LedgerError, ObservedSeatingWindow, SeatingAdmission, TaskOfferChecks};
use connectrpc::{
    ConnectError, ErrorDetail, RequestContext, Response, ServiceResult, handler::FnHandler,
};
use sha2::{Digest as _, Sha256};

use crate::{
    WorkerConnections,
    formation_reads::wire_deferral_reason,
    workers::{SeatingBindingRejection, TaskOfferDispatch, caller_seating_proof},
};

/// Data the product assembly uses to render a Formation notice.
pub enum FormationNoticeCopy<'a> {
    NonDelivery(&'a azami_storage::messages::DirectDeliveryNotice),
    SocketStart(&'a azami_storage::messages::DirectMessage),
    Coordinator {
        team: &'a str,
        coordinator: &'a str,
        seats: &'a [FormationNoticeSeat<'a>],
        addition: bool,
    },
    RoleChanged(&'a str, &'a str, bool),
    Closure {
        team: &'a str,
    },
}

/// One authoritative seat shown in a Coordinator's notice.
pub struct FormationNoticeSeat<'a> {
    pub member: &'a str,
    pub role: &'a str,
    pub window: Option<&'a str>,
    pub activity: Option<&'a str>,
}

pub type FormationNoticeRenderer = fn(&str, FormationNoticeCopy<'_>) -> Option<String>;

pub(crate) fn router(
    lifecycle: Arc<RunLifecycle>,
    workers: Arc<WorkerConnections>,
    renderer: Option<FormationNoticeRenderer>,
) -> Router {
    let start = FORMATION_SERVICE_START_RUN_SPEC;
    let view = FORMATION_SERVICE_READ_PICKER_VIEW_SPEC;
    let service = connectrpc::Router::new()
        .route(
            start.service(),
            start.method(),
            FnHandler::new({
                let lifecycle = Arc::clone(&lifecycle);
                let workers = Arc::clone(&workers);
                move |context, request| {
                    let lifecycle = Arc::clone(&lifecycle);
                    let workers = Arc::clone(&workers);
                    async move { start_run(&lifecycle, &workers, renderer, context, request).await }
                }
            }),
        )
        .route(
            view.service(),
            view.method(),
            FnHandler::new({
                let lifecycle = Arc::clone(&lifecycle);
                move |context, request| {
                    let lifecycle = Arc::clone(&lifecycle);
                    let workers = Arc::clone(&workers);
                    async move { read_picker_view(&lifecycle, &workers, context, request).await }
                }
            }),
        );
    let service = service.into_axum_service();
    Router::new()
        .route_service(start.procedure, service.clone())
        .route_service(view.procedure, service)
}

async fn start_run(
    lifecycle: &RunLifecycle,
    workers: &WorkerConnections,
    renderer: Option<FormationNoticeRenderer>,
    context: RequestContext,
    request: StartRunRequest,
) -> ServiceResult<StartRunResponse> {
    let worker_create = if let Some(source) = request.worker_create.into_option() {
        let (origin, digest) = crate::workers::request_credential(&context)?;
        let identity = enrolled_create_source(lifecycle, origin, &digest, &source).await?;
        if request.source_run_id.is_some() {
            return Err(worker_create_denied());
        }
        Some((source, origin, digest, identity))
    } else {
        None
    };
    let principal = if worker_create.is_none() {
        Some(authenticate_run_principal(&context).await?)
    } else {
        None
    };
    let name = azami_formation::TeamName::parse(&request.team_name)
        .map_err(|_| ConnectError::invalid_argument("invalid_arguments"))?;
    let definition = FormationDefinition::from_toml(&request.formation_toml)
        .map_err(|_| ConnectError::invalid_argument("invalid_arguments"))?;
    let source_id = request.source_run_id.map(RunId);
    let source = if let Some(source) = &source_id {
        Some(
            lifecycle
                .load_authorized_run(
                    principal.as_ref().ok_or_else(worker_create_denied)?,
                    source,
                    RunIntent::Seat,
                )
                .await
                .map_err(load_error)?
                .ok_or_else(run_not_found)?,
        )
    } else {
        None
    };
    let plan = seating_changes(
        request
            .initial_seats
            .into_iter()
            .map(|seat| WireSeatingChange {
                action: seat.into(),
                ..Default::default()
            })
            .collect(),
    )?;
    let notice = requested_formation_notice(
        workers,
        renderer,
        request.formation_notice_language.as_deref(),
        false,
    );
    let notified = notice.is_some();
    let lifecycle_override = notice.map(|notice| lifecycle.with_formation_notice(notice));
    let lifecycle = lifecycle_override.as_ref().unwrap_or(lifecycle);
    let run = RunId(start_run_id(&request.command_id));
    if let Some((source, _, _, identity)) = &worker_create
        && !plan.changes.iter().any(|change| {
            matches!(change,
                SeatingChange::Add { role, binding, .. } if role == &definition.coordinator
                    && binding.node_id == identity.node_id && binding.pane_id == identity.pane_id
                    && binding.session_id == source.session_id
            )
        })
    {
        return Err(worker_create_denied());
    }
    // Preserve recorded metadata on a retry without giving Worker creation a general Team read.
    let recorded = match &worker_create {
        Some((_, origin, digest, identity)) => lifecycle
            .read_enrolled_create(&run, &request.command_id, identity, (origin, digest))
            .await
            .map_err(ledger_error)?,
        None => lifecycle.load_run(&run).await.map_err(load_error)?,
    };
    let communication_tag = match &recorded {
        Some(run) => run.communication_tag().map(str::to_owned),
        None => request
            .formation_notice_language
            .filter(|tag| azami_formation::valid_communication_tag(tag)),
    };
    check_owned_coordinator(&definition.coordinator, &plan.changes, |binding| {
        ExternalSession::classify(&binding.session_id).is_owned_codex()
            && worker_create
                .as_ref()
                .is_some_and(|(source, _, _, identity)| {
                    binding.node_id == identity.node_id
                        && binding.pane_id == identity.pane_id
                        && binding.session_id == source.session_id
                })
            && (recorded.is_some()
                || workers.is_native_target(binding)
                || workers.owned_revision(binding).is_some())
    })?;
    let enrolled_create = if let Some(recorded) = &recorded {
        recorded.start_facts().enrolled_create.clone()
    } else if let Some((_, _, _, identity)) = &worker_create {
        Some(identity.clone())
    } else if let Some(RunPrincipal { binding, .. }) = &principal {
        let intent = serde_json::to_vec(&(
            source_id.as_ref().map(|id| id.0.as_str()),
            name.as_str(),
            &request.formation_toml,
            &request.command_id,
        ))
        .map_err(|_| ConnectError::invalid_argument("invalid_arguments"))?;
        Some(EnrolledCreate {
            node_id: binding.node_id.clone(),
            pane_id: binding.pane_id.clone(),
            intent_digest: Sha256::digest(intent).into(),
        })
    } else {
        None
    };
    let start = RunStart {
        definition,
        enrolled_create,
        definition_digest: hex::encode(Sha256::digest(request.formation_toml.as_bytes())),
        azami_version: recorded.as_ref().map_or_else(
            || env!("CARGO_PKG_VERSION").into(),
            |run| run.start_facts().azami_version.clone(),
        ),
        policy_version: recorded.as_ref().map_or_else(
            || "1".into(),
            |run| run.start_facts().policy_version.clone(),
        ),
    };
    let at = now()?;
    let mut new_seating = false;
    let outcome = if let Some((source, origin, digest, identity)) = worker_create {
        let actor = SeatingActor::EnrolledWorker {
            node_id: identity.node_id.clone(),
        };
        lifecycle
            .start_enrolled(
                &SeatingCommand {
                    run: &run,
                    command_id: &request.command_id,
                    occurred_at: at,
                    actor: &actor,
                },
                InitialSeating {
                    start,
                    operator_id: "operator".into(),
                    communication_tag,
                    source_run: None,
                    seats: plan.changes.clone(),
                },
                name,
                (origin, &digest),
                async {
                    new_seating = true;
                    let guard = Arc::clone(&workers.create_observations).read_owned().await;
                    workers
                        .check_seating_bindings(&plan.targets)
                        .map_err(|_| LedgerError::TargetSessionIneligible)?;
                    let guide = source.coordinator_guide
                        && azami_protocol::valid_coordinator_guide_team_id(&run.0)
                        && workers.supports_native_recovery(&identity.node_id);
                    let observation = workers.observed_create_source(
                        &identity.node_id,
                        &identity.pane_id,
                        &source.session_id,
                    );
                    Ok((guard, guide, observation))
                },
                workers.seating_commit(&plan.targets, None),
            )
            .await
            .map_err(ledger_error)?
    } else {
        let principal = principal.ok_or_else(worker_create_denied)?;
        let authority = principal
            .authorize_start(&start.definition.id, source.as_ref())
            .map_err(authorization_error)?;
        let transport = crate::workers_for_member(context.extensions())
            .map_err(crate::workers::MemberAuthFailure::rpc_error)?;
        let credential = Some(transport.member_worker_credential(&context)?);
        let mut confirmed = None;
        lifecycle
            .start_named_with_admission(
                &SeatingCommand {
                    run: &run,
                    command_id: &request.command_id,
                    occurred_at: at,
                    actor: &authority.actor,
                },
                InitialSeating {
                    start,
                    operator_id: authority.operator_id,
                    communication_tag,
                    source_run: source_id,
                    seats: plan.changes.clone(),
                },
                name,
                principal.placement_event(),
                SeatingAdmission {
                    binding_window: Box::new(|binding| {
                        new_seating = true;
                        seating_window(workers, &plan.targets, &mut confirmed, binding)
                    }),
                    member: None,
                    derived_team_credential: credential
                        .as_ref()
                        .map(|(origin, digest)| (*origin, digest)),
                    confirm_commit: workers.seating_commit(&plan.targets, None),
                },
            )
            .await
            .map_err(|error| seating_ledger_error(error, confirmed))?
    };
    let transport = crate::workers_for_member(context.extensions()).ok();
    if new_seating {
        finish_seating(
            (workers, transport),
            &outcome,
            &request.command_id,
            &plan,
            1,
        )
        .await;
        let projection = &outcome.projection;
        if notified
            && let Some(transport) = transport
            && let Some(binding) = projection
                .occupant(&projection.start_facts().definition.coordinator)
                .and_then(|member| projection.seat_binding(member))
        {
            transport
                .push_direct_node(&binding.node_id, Some(&binding.pane_id))
                .await;
        }
    }
    let mut response = start_response(&outcome.projection)?;
    if notified {
        response.formation_notice_status = Some(
            lifecycle
                .coordinator_formation_notice_status(&request.command_id, &outcome.projection)
                .await,
        );
    }
    Ok(Response::new(response))
}

async fn finish_seating(
    (workers, transport): (&WorkerConnections, Option<&crate::workers::WorkerTransport>),
    outcome: &azami_storage::LedgerCommandResult,
    command: &str,
    plan: &ConfirmedSeatingChanges,
    mut event_index: usize,
) {
    let run = &outcome.projection;
    let mut targets = plan.targets.iter();
    let mut windows = Vec::new();
    for change in &plan.changes {
        let placement_index = event_index;
        event_index += 1;
        if let SeatingChange::Transfer { tasks, .. } = change {
            event_index += tasks.len();
        }
        let Some((_, member, _)) = change.placement() else {
            continue;
        };
        let Some((target, revision)) = targets.next() else {
            break;
        };
        if let Some(binding) = run
            .seat_binding(member)
            .filter(|binding| *binding == target)
            && !binding.awaiting_session()
            && let Some(window) = workers.observed_seat_window(binding, revision)
        {
            windows.push((
                member.clone(),
                azami_storage::seating_event_id(command, placement_index),
                window,
            ));
        }
    }
    if let Some(transport) = transport {
        transport.remember_seating_windows(run.id(), &windows).await;
    }
}

fn worker_create_denied() -> ConnectError {
    ConnectError::permission_denied("run_actor_required")
}

async fn enrolled_create_source(
    lifecycle: &RunLifecycle,
    origin: &str,
    digest: &[u8; 32],
    source: &WorkerCreateSource,
) -> Result<EnrolledCreate, ConnectError> {
    let node_id = lifecycle
        .enrolled_node(origin, digest)
        .await
        .map_err(|_| ConnectError::unavailable("worker_registry_unavailable"))?
        .ok_or_else(|| ConnectError::unauthenticated("Worker credential rejected"))?;
    if source.pane_id.is_empty() || source.session_id.is_empty() {
        return Err(worker_create_denied());
    }
    Ok(EnrolledCreate {
        node_id,
        pane_id: source.pane_id.clone(),
        intent_digest: source
            .intent_digest
            .as_slice()
            .try_into()
            .map_err(|_| worker_create_denied())?,
    })
}

fn start_response(run: &Run) -> Result<StartRunResponse, ConnectError> {
    let recorded = run.start_facts();
    Ok(StartRunResponse {
        run_id: run.id().0.clone(),
        team_name: run
            .name()
            .ok_or_else(|| ledger_error(LedgerError::InvalidEvent))?
            .as_str()
            .to_owned(),
        formation_definition_digest: recorded.definition_digest.clone(),
        azami_version: recorded.azami_version.clone(),
        policy_version: recorded.policy_version.clone(),
        ..Default::default()
    })
}

pub(crate) async fn rename_team_with_authority(
    lifecycle: &RunLifecycle,
    principal: &RunPrincipal,
    request: RenameTeamRequest,
    confirm_live: impl Fn() -> Result<(), LedgerError> + Send,
    prepared: Option<(&str, azami_storage::MemberWriteAdmission<'_>)>,
) -> ServiceResult<RenameTeamResponse> {
    let run = explicit_team_id(request.team_id)?;
    let name = azami_formation::TeamName::parse(&request.name)
        .map_err(|_| ConnectError::invalid_argument("invalid_arguments"))?;
    let recorded = lifecycle
        .rename_team_with_entry(
            principal,
            &RunCommand {
                run: &run,
                command_id: &request.command_id,
                occurred_at: now()?,
            },
            &name,
            confirm_live,
            prepared,
        )
        .await
        .map_err(ledger_error)?;
    Ok(Response::new(RenameTeamResponse {
        team_id: run.0,
        team_name: recorded.into(),
        ..Default::default()
    }))
}

fn explicit_team_id(value: String) -> Result<RunId, ConnectError> {
    if value
        .strip_prefix("run:")
        .is_none_or(|suffix| suffix.is_empty())
        || value.chars().any(char::is_control)
    {
        return Err(ConnectError::invalid_argument("team_target_id_required"));
    }
    Ok(RunId(value))
}

pub(crate) fn member_pane_inventory(workers: &WorkerConnections) -> ListMemberPanesResponse {
    // Construct a closed projection: never forward session, binding, seating,
    // activity, or unknown fields from the full coordinator picker response.
    let panes = workers
        .picker_observations()
        .into_iter()
        .map(|observation| MemberPane {
            node_id: observation.node_id,
            pane_id: observation.pane.pane_id.clone(),
            label: observation.pane.label.clone(),
            freshness: observation.freshness,
            eligible: observation.freshness == ObservationFreshness::Current
                && observation.binding_revision.is_some()
                && !observation.seating_issue.is_set(),
            seating_issue: observation.seating_issue,
            ..Default::default()
        })
        .collect();
    ListMemberPanesResponse {
        panes,
        ..Default::default()
    }
}

async fn read_node_picker_view(
    lifecycle: &RunLifecycle,
    workers: &WorkerConnections,
    context: &RequestContext,
    mut request: ReadPickerViewRequest,
) -> ServiceResult<ReadPickerViewResponse> {
    if request.team_name.is_some()
        || request.run_id.is_some()
        || request.seating_command_id.is_some()
        || request.seating_intent.is_some()
        || request.worker_create_command_id.is_some()
        || request.enrolled_team_status.is_set()
        || (request.enrolled_current_panes && request.enrolled_team_directory.is_set())
    {
        return Err(worker_create_denied());
    }
    let (origin, digest) = crate::workers::request_credential(context)?;
    let node = lifecycle
        .enrolled_node(origin, &digest)
        .await
        .map_err(|_| ConnectError::unavailable("worker_registry_unavailable"))?
        .ok_or_else(|| ConnectError::unauthenticated("Worker credential rejected"))?;
    if let Some(directory) = request.enrolled_team_directory.take() {
        let limit = crate::formation_reads::team_directory_limit(&directory)?;
        let scope = vec!["picker_node".into(), origin.into(), node.clone()];
        let view = lifecycle
            .read_enrolled_team_directory(
                &node,
                (origin, &digest),
                directory.machine_id.as_deref(),
                scope,
                || Ok(()),
            )
            .await
            .map_err(ledger_error)?;
        return Ok(Response::new(ReadPickerViewResponse {
            enrolled_team_directory: Some(
                crate::formation_reads::team_directory_response(lifecycle, view, &directory, limit)
                    .await?,
            )
            .into(),
            ..Default::default()
        }));
    }

    read_node_picker_panes(
        lifecycle,
        &node,
        (origin, &digest),
        workers.picker_observations(),
    )
    .await
}

async fn read_node_picker_panes(
    lifecycle: &RunLifecycle,
    node: &str,
    credential: (&str, &[u8; 32]),
    mut panes: Vec<azami_protocol::azami::v1::PickerPaneObservation>,
) -> ServiceResult<ReadPickerViewResponse> {
    panes.retain(|pane| pane.node_id == node && pane.freshness == ObservationFreshness::Current);
    let candidates: Vec<_> = panes
        .iter()
        .map(|pane| (pane.node_id.clone(), pane.pane.pane_id.clone()))
        .collect();
    let vacant = lifecycle
        .enrolled_vacancies(node, credential, &candidates, None)
        .await
        .map_err(ledger_error)?;
    for pane in &mut panes {
        if !vacant.contains(&(pane.node_id.clone(), pane.pane.pane_id.clone())) {
            pane.binding_revision = None;
        }
    }
    Ok(Response::new(ReadPickerViewResponse {
        panes,
        enrolled_current_panes: true,
        ..Default::default()
    }))
}

async fn read_picker_view(
    lifecycle: &RunLifecycle,
    workers: &WorkerConnections,
    context: RequestContext,
    mut request: ReadPickerViewRequest,
) -> ServiceResult<ReadPickerViewResponse> {
    if !request.worker_create.is_set()
        && (request.enrolled_current_panes || request.enrolled_team_directory.is_set())
    {
        return read_node_picker_view(lifecycle, workers, &context, request).await;
    }
    if let Some(source) = request.worker_create.take() {
        if request.team_name.is_some()
            || request.run_id.is_some()
            || request.seating_command_id.is_some()
            || request.seating_intent.is_some()
        {
            return Err(worker_create_denied());
        }
        let (origin, digest) = crate::workers::request_credential(&context)?;
        let identity = enrolled_create_source(lifecycle, origin, &digest, &source).await?;
        if request.enrolled_team_status.is_set() || request.enrolled_team_directory.is_set() {
            if request.worker_create_command_id.is_some()
                || request.enrolled_current_panes
                || (request.enrolled_team_status.is_set()
                    && request.enrolled_team_directory.is_set())
            {
                return Err(worker_create_denied());
            }
            let binding = SeatBinding {
                node_id: identity.node_id,
                pane_id: identity.pane_id,
                session_id: source.session_id,
                window_id: None,
            };
            let observed = workers
                .enrolled_directory_binding(&binding)
                .ok_or_else(|| ledger_error(LedgerError::MemberObservationUnavailable))?;
            let confirm = || {
                if workers.enrolled_directory_binding(&binding).as_ref() == Some(&observed) {
                    Ok(())
                } else {
                    Err(LedgerError::MemberObservationUnavailable)
                }
            };
            if let Some(status) = request.enrolled_team_status.take() {
                let missing = || ConnectError::not_found("run_not_found");
                let invalid = || ConnectError::invalid_argument("invalid_arguments");
                if status.message_recipients_only
                    || status.team_name.is_some() != status.run_id.is_empty()
                {
                    return Err(invalid());
                }
                let id = RunId(status.run_id);
                let name = status
                    .team_name
                    .as_deref()
                    .map(azami_formation::TeamName::parse_selector)
                    .transpose()
                    .map_err(|_| invalid())?;
                let team = lifecycle
                    .read_enrolled_team_summary(
                        &binding,
                        (origin, &digest),
                        name.as_ref().map_or(Ok(&id), Err),
                        confirm,
                    )
                    .await
                    .map_err(ledger_error)?
                    .ok_or_else(missing)?;
                let response = azami_protocol::azami::v1::EnrolledTeamSummary {
                    team_id: team.id().0.clone(),
                    team_name: team.name().ok_or_else(missing)?.as_str().to_owned(),
                    formation_id: team.start_facts().definition.id.0.clone(),
                    has_open_work: team.has_open_tasks(),
                    roles: team
                        .effective_roles()
                        .map(|role| azami_protocol::azami::v1::EnrolledTeamRole {
                            role_id: role.id.0.clone(),
                            member_id: team.occupant(&role.id).map(|member| member.0.clone()),
                            coordinator: role.id == team.start_facts().definition.coordinator,
                            ..Default::default()
                        })
                        .collect(),
                    ..Default::default()
                };
                return Ok(Response::new(ReadPickerViewResponse {
                    enrolled_team_status: Some(response).into(),
                    ..Default::default()
                }));
            }
            let directory = request
                .enrolled_team_directory
                .take()
                .expect("one enrolled read");
            let limit = crate::formation_reads::team_directory_limit(&directory)?;
            let scope = vec![
                "enrolled_node".into(),
                origin.into(),
                binding.node_id.clone(),
                binding.pane_id.clone(),
                binding.session_id.clone(),
            ];
            let view = lifecycle
                .read_enrolled_team_directory(
                    &binding.node_id,
                    (origin, &digest),
                    directory.machine_id.as_deref(),
                    scope,
                    confirm,
                )
                .await
                .map_err(ledger_error)?;
            return Ok(Response::new(ReadPickerViewResponse {
                enrolled_team_directory: Some(
                    crate::formation_reads::team_directory_response(
                        lifecycle, view, &directory, limit,
                    )
                    .await?,
                )
                .into(),
                ..Default::default()
            }));
        }
        if let Some(command) = request.worker_create_command_id {
            if request.enrolled_current_panes {
                return Err(worker_create_denied());
            }
            let run = RunId(start_run_id(&command));
            let result = lifecycle
                .read_enrolled_create(&run, &command, &identity, (origin, &digest))
                .await
                .map_err(ledger_error)?;
            let committed = if let Some(run) = result.as_ref() {
                let mut response = start_response(run)?;
                response.formation_notice_status = Some(
                    lifecycle
                        .coordinator_formation_notice_status(&command, run)
                        .await,
                );
                Some(response)
            } else {
                None
            };
            return Ok(Response::new(ReadPickerViewResponse {
                committed_worker_create: committed.into(),
                ..Default::default()
            }));
        }
        let mut panes = workers.picker_panes_for(Some(&identity.node_id));
        let observation_unavailable =
            || ConnectError::unavailable(azami_protocol::MEMBER_OBSERVATION_UNAVAILABLE);
        let current = panes
            .iter()
            .find(|pane| {
                pane.node_id == identity.node_id
                    && pane.pane.pane_id == identity.pane_id
                    && pane.freshness == ObservationFreshness::Current
            })
            .ok_or_else(observation_unavailable)?;
        let session = current
            .pane
            .session
            .as_option()
            .map(|entry| entry.session_id.as_str());
        let seatable = current.binding_revision.is_some();
        let continuity_read = match caller_seating_proof(&source.session_id, session, seatable) {
            Ok(Some(true)) => false,
            Ok(Some(false)) if request.enrolled_current_panes => true,
            Ok(_) => return Err(observation_unavailable()),
            Err(_) => return Err(worker_create_denied()),
        };
        if continuity_read {
            return read_node_picker_panes(lifecycle, &identity.node_id, (origin, &digest), panes)
                .await;
        }
        // Keep pending observations in the same vacancy check so the CLI
        // can explain why a selected pane cannot be seated.
        panes.retain(|pane| {
            pane.node_id == identity.node_id
                && if request.enrolled_current_panes {
                    pane.freshness == ObservationFreshness::Current
                } else {
                    pane.binding_revision.is_some() || pane.seating_issue.is_set()
                }
        });
        let binding = SeatBinding {
            node_id: identity.node_id.clone(),
            pane_id: identity.pane_id.clone(),
            session_id: source.session_id.clone(),
            window_id: None,
        };
        let read_binding = || workers.enrolled_directory_binding(&binding);
        let observed = request
            .enrolled_current_panes
            .then(|| read_binding().ok_or_else(observation_unavailable))
            .transpose()?;
        let candidates: Vec<_> = panes
            .iter()
            .map(|pane| (pane.node_id.clone(), pane.pane.pane_id.clone()))
            .collect();
        let observation = workers.observed_create_source(
            &identity.node_id,
            &identity.pane_id,
            &source.session_id,
        );
        let vacant = lifecycle
            .enrolled_vacancies(
                &identity.node_id,
                (origin, &digest),
                &candidates,
                observation.as_ref(),
            )
            .await
            .map_err(ledger_error)?;
        let is_vacant = |pane: &azami_protocol::azami::v1::PickerPaneObservation| {
            vacant.contains(&(pane.node_id.clone(), pane.pane.pane_id.clone()))
        };
        if request.enrolled_current_panes {
            if read_binding() != observed {
                return Err(observation_unavailable());
            }
            for pane in &mut panes {
                if !is_vacant(pane) {
                    pane.binding_revision = None;
                }
            }
        } else {
            panes.retain(is_vacant);
        }
        return Ok(Response::new(ReadPickerViewResponse {
            panes,
            caller_node_id: identity.node_id,
            enrolled_current_panes: request.enrolled_current_panes,
            ..Default::default()
        }));
    }
    if request.worker_create_command_id.is_some()
        || request.enrolled_team_directory.is_set()
        || request.enrolled_team_status.is_set()
        || request.enrolled_current_panes
    {
        return Err(worker_create_denied());
    }
    let principal = authenticate_run_principal(&context).await?;
    if let Some(name) = request.team_name.take() {
        if request.run_id.is_some() {
            return Err(ConnectError::invalid_argument("invalid_arguments"));
        }
        azami_formation::TeamName::parse(&name)
            .map_err(|_| ConnectError::invalid_argument("invalid_arguments"))?;
        return Err(authorization_error(RunAuthorizationError::Denied));
    }
    let lookup = match (
        request.run_id.as_ref(),
        request.seating_command_id.as_deref(),
        request.seating_intent.as_deref(),
    ) {
        (Some(run), Some(command), Some(intent)) if !command.trim().is_empty() => {
            let run = RunId(run.clone());
            read_committed_seating(lifecycle, &principal, &run, command, intent, || {
                confirm_role_add_actor(&principal, &context)
            })
            .await?
        }
        (_, None, None) => None,
        _ => {
            return Err(ConnectError::invalid_argument(
                "Invalid seating command lookup",
            ));
        }
    };
    if let Some(committed) = lookup {
        return Ok(Response::new(ReadPickerViewResponse {
            seating: Some(committed).into(),
            committed_seating_run_id: request.run_id,
            ..Default::default()
        }));
    }
    let Some(run_id) = request.run_id else {
        return Err(authorization_error(RunAuthorizationError::Denied));
    };
    let seating = Some(
        lifecycle
            .read_picker_seating(&principal, &RunId(run_id), picker_seating)
            .await
            .map_err(load_error)?
            .ok_or_else(run_not_found)?,
    );
    let caller = principal.binding.node_id.as_str();
    Ok(Response::new(ReadPickerViewResponse {
        panes: workers.picker_panes_for(Some(caller)),
        caller_node_id: caller.into(),
        seating: seating.into(),
        ..Default::default()
    }))
}

pub(crate) async fn read_committed_seating(
    lifecycle: &RunLifecycle,
    principal: &RunPrincipal,
    run: &RunId,
    command: &str,
    intent: &[u8],
    confirm_actor: impl Fn() -> Result<(), LedgerError> + Copy + Send,
) -> Result<Option<PickerSeating>, ConnectError> {
    if let Some(roles) = role_add_intent(intent, run)? {
        let found = lifecycle
            .read_role_add_intent(run, command, principal, roles.digest, confirm_actor)
            .await
            .map(|found| {
                found.map(|run| {
                    let mut seating = picker_seating(&run);
                    seating
                        .seats
                        .retain(|seat| roles.pairs.iter().any(|pair| pair.role == seat.role_id));
                    for seat in &mut seating.seats {
                        seat.session_id.clear();
                    }
                    seating
                        .role_ids
                        .retain(|id| roles.pairs.iter().any(|pair| &pair.role == id));
                    seating.added_role_ids.clone_from(&seating.role_ids);
                    seating
                })
            })
            .map_err(command_error)?;
        if found.is_some() {
            confirm_actor().map_err(ledger_error)?;
        }
        Ok(found)
    } else {
        lifecycle
            .read_seating_intent(run, command, principal, seating_intent_digest(intent)?)
            .await
            .map(|found| found.map(|run| picker_seating(&run)))
            .map_err(command_error)
    }
}

pub(crate) fn canonical_member_seating_intent(
    intent: &[u8],
    team: &RunId,
    member: &MemberId,
) -> Result<Vec<u8>, ConnectError> {
    if intent.len() > 64 * 1024 {
        return Err(ConnectError::invalid_argument("invalid_arguments"));
    }
    if !(intent.starts_with(br#"[2,"member-add","#) || intent.starts_with(b"[3,")) {
        seating_intent_digest(intent)?;
        return Ok(intent.to_vec());
    }
    let invalid = || ConnectError::invalid_argument("invalid_arguments");
    let mut parts: Vec<serde_json::Value> =
        serde_json::from_slice(intent).map_err(|_| invalid())?;
    match parts.as_mut_slice() {
        [version, mode, run, _, actor, _]
            if version.as_u64() == Some(2) && mode == "member-add" =>
        {
            run.clone_from(&serde_json::Value::String(team.0.clone()));
            *actor = serde_json::Value::String(member.0.clone());
        }
        [version, mode, run, _] if version.as_u64() == Some(3) && mode == "member-add" => {
            *run = serde_json::Value::String(team.0.clone());
        }
        _ => return Err(invalid()),
    }
    serde_json::to_vec(&parts).map_err(|_| invalid())
}

pub(crate) fn picker_seating(run: &Run) -> PickerSeating {
    let roles = run.effective_roles();
    let seats = roles
        .clone()
        .filter_map(|role| {
            let member = run.occupant(&role.id)?;
            let binding = run.seat_binding(member);
            Some(PickerSeat {
                role_id: role.id.0.clone(),
                member_id: member.0.clone(),
                node_id: binding.map_or_else(String::new, |binding| binding.node_id.clone()),
                pane_id: binding.map_or_else(String::new, |binding| binding.pane_id.clone()),
                session_id: binding.map_or_else(String::new, |binding| binding.session_id.clone()),
                window_id: binding.and_then(|binding| binding.window_id.clone()),
                ..Default::default()
            })
        })
        .collect();
    PickerSeating {
        run_id: run.id().0.clone(),
        team_name: run.name().map(|name| name.as_str().to_owned()),
        seating_plan_revision: picker_revision(run),
        role_ids: roles.map(|role| role.id.0.clone()).collect(),
        added_role_ids: run
            .added_roles()
            .iter()
            .map(|role| role.id.0.clone())
            .collect(),
        seats,
        ..Default::default()
    }
}

fn picker_revision(run: &Run) -> String {
    use std::fmt::Write as _;

    let (seating, members) = run.seating_revision_snapshot();
    let mut token = format!("view:{},{seating}", hex::encode(&run.id().0));
    for (member, revision) in members {
        write!(token, ",{}={revision}", hex::encode(&member.0))
            .expect("writing to a string cannot fail");
    }
    token
}

fn expected_seating_revision(
    run: &RunId,
    token: &str,
    changes: &[SeatingChange],
) -> Result<Vec<usize>, ConnectError> {
    let invalid = || ConnectError::invalid_argument("Invalid seating plan revision");
    let Some(view) = token.strip_prefix("view:") else {
        return token
            .split(',')
            .map(|part| part.parse().map_err(|_| invalid()))
            .collect();
    };
    let mut fields = view.split(',');
    if fields.next() != Some(hex::encode(&run.0).as_str()) {
        return Err(invalid());
    }
    let seating = fields
        .next()
        .ok_or_else(invalid)?
        .parse()
        .map_err(|_| invalid())?;
    let members = fields
        .map(|field| {
            let (member, revision) = field.split_once('=').ok_or_else(invalid)?;
            Ok((member, revision.parse::<usize>().map_err(|_| invalid())?))
        })
        .collect::<Result<BTreeMap<_, _>, ConnectError>>()?;
    Ok(Run::seating_revision_from_snapshot(
        changes,
        seating,
        |member| members.get(hex::encode(&member.0).as_str()).copied(),
    ))
}

pub(super) async fn create_task_with_authority(
    lifecycle: &RunLifecycle,
    workers: &Arc<WorkerConnections>,
    principal: RunPrincipal,
    request: CreateAssignmentRequest,
    admission: Option<azami_storage::MemberWriteAdmission<'_>>,
    dispatcher: Option<&crate::workers::WorkerTransport>,
) -> ServiceResult<CreateAssignmentResponse> {
    if !CreateAssignmentRequest::accepts_command_id(&request.command_id) {
        return Err(ConnectError::invalid_argument("invalid_arguments"));
    }
    let run = RunId(request.run_id);
    let task = Task {
        id: TaskId(format!("task:{}", request.command_id)),
        member: MemberId(request.member_id),
        summary: request.summary,
        touching: request.editable_paths,
        acceptance: request.acceptance_criteria,
    };
    if !task.is_well_formed() {
        return Err(ConnectError::invalid_argument("invalid_arguments"));
    }
    let occurred_at = now()?;
    let summary = task.summary.clone();
    let mut reservation = None;
    let command = RunCommand {
        run: &run,
        command_id: &request.command_id,
        occurred_at,
    };
    let delivery = DeliveryId(format!("delivery:{}", request.command_id));
    let order_probe = workers.task_order_probe();
    let fence_commit = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let checks = TaskOfferChecks {
        order_probe: Some(&order_probe),
        fence_commit: Some(&fence_commit),
    };
    let (checked, mut receiver_hold) = match dispatcher {
        Some(dispatcher) => dispatcher.task_receiver_hold(&run, &task.member.0).await,
        None => (None, None),
    };
    let reserve = |destination: &SeatBinding, previous_generation: Option<&str>| {
        if checked
            .as_ref()
            .is_some_and(|seat| seat.same_delivery_window(destination))
        {
            if receiver_hold.is_some() {
                return Err(DeliveryDeferralReason::WorkerQueueFull);
            }
        } else {
            // The seat moved after the check, so the result is about another window.
            receiver_hold = None;
            if dispatcher.is_some() && workers.limits_input(destination) {
                // Recovery checks the new window at once.
                return Err(DeliveryDeferralReason::WorkerQueueFull);
            }
        }
        let reserved = workers.reserve_tracked_task_offer(
            &delivery,
            destination,
            previous_generation,
            Some(Arc::clone(&fence_commit)),
        )?;
        let capability = (reserved.generation.clone(), true);
        reservation = Some((reserved, destination.clone()));
        Ok(capability)
    };
    let prepared = admission.is_some();
    let result = match admission {
        Some(admission) => {
            lifecycle
                .create_task_with_entry(&command, &principal, task, checks, reserve, admission)
                .await
        }
        None => {
            lifecycle
                .create_task_with_fenced_delivery_ordered(
                    &command, &principal, task, checks, reserve,
                )
                .await
        }
    };
    let (projection, reoffer_error, commit_unknown, first_sequence) = match result {
        Ok(result) => (
            result.projection,
            result.delivery_reoffer_error,
            false,
            result.sequences.first().copied(),
        ),
        Err(RunCommandError::Ledger(LedgerError::DeliveryCommitUnknown(projection))) => {
            (*projection, None, true, None)
        }
        Err(RunCommandError::TargetNotSeated) if prepared => {
            return Err(recipient_unavailable());
        }
        Err(error) => return Err(command_error(error)),
    };
    let id = projection
        .delivery_binding(&delivery)
        .ok_or_else(|| ledger_error(LedgerError::InvalidEvent))?
        .0
        .0
        .clone();
    if let Some(error) = &reoffer_error {
        tracing::warn!(
            code = error.code(),
            "Unable to confirm Task Delivery reoffer"
        );
    }
    let offer_uncertain = commit_unknown || reoffer_error == Some(LedgerError::CommitUnknown);
    let dispatch = if let Some((reserved, destination)) = reservation
        && projection.delivery_is_pending(&delivery)
        && (offer_uncertain
            || (reoffer_error.is_none()
                && projection.fenced_delivery_generation(&delivery) == Some(&reserved.generation)))
    {
        // Bind and BeginDeliveryInput check this Delivery's persisted reservation
        // before input, including when COMMIT could not be acknowledged here.
        let member = &projection
            .task(&TaskId(id.clone()))
            .ok_or_else(|| ledger_error(LedgerError::InvalidEvent))?
            .task()
            .member;
        let mut offer = task_offer(
            &run,
            &request.command_id,
            &id,
            &member.0,
            &destination,
            summary,
        );
        offer.destination_team_name = projection
            .name()
            .map_or_else(String::new, |name| name.as_str().to_owned());
        #[cfg(test)]
        workers.pause_after_recovery_commit().await;
        offer.short_reference = lifecycle
            .task_delivery_reference(&run, &TaskId(id.clone()), member, &destination)
            .await
            .map_or_else(String::new, |reference| reference.to_string());
        if workers
            .await_earlier_cancellations(lifecycle, &projection, &delivery, &reserved)
            .await
        {
            Some(
                workers
                    .dispatch_task_offer(lifecycle, reserved, offer, |recipient| {
                        if let Some(dispatcher) = dispatcher {
                            dispatcher.wake_direct(recipient);
                        }
                    })
                    .await,
            )
        } else {
            workers
                .recover_task_after_publication_wait(lifecycle, reserved, &delivery, first_sequence)
                .await
        }
    } else {
        let reason = projection.current_task_delivery_deferral(&delivery);
        if reason == Some(DeliveryDeferralReason::AwaitingFirstTurn)
            && let Some(dispatcher) = dispatcher
            && let Some(task) = projection.task(&TaskId(id.clone()))
        {
            dispatcher.wake_direct(azami_formation::message::MessageEndpoint {
                team: run.clone(),
                member: task.task().member.clone(),
            });
        }
        if reason == Some(DeliveryDeferralReason::WorkerQueueFull)
            && let Some(destination) = projection.delivery_destination(&delivery)
        {
            workers.wake_queued_task_recovery(&destination.node_id, first_sequence);
        }
        if reason == Some(DeliveryDeferralReason::ObservationUnavailable)
            && let Some(destination) = projection.delivery_destination(&delivery)
            && let Some(sequence) = first_sequence
        {
            workers.wake_observation_task_recovery(destination, sequence);
        }
        if reason.is_some()
            && let Some(dispatcher) = dispatcher
            && let Some(member) =
                projection.occupant(&projection.start_facts().definition.coordinator)
        {
            dispatcher.wake_direct(azami_formation::message::MessageEndpoint {
                team: run.clone(),
                member: member.clone(),
            });
        }
        reason.map(TaskOfferDispatch::Deferred)
    };
    if commit_unknown {
        return Err(ledger_error(LedgerError::CommitUnknown));
    }
    if reoffer_error.is_some() {
        return Ok(Response::new(CreateAssignmentResponse {
            assignment_id: id,
            delivery_status: TaskCreateDeliveryStatus::ReofferUnconfirmed.into(),
            ..Default::default()
        }));
    }
    let (status, reason) = match dispatch {
        Some(TaskOfferDispatch::Queued) => (TaskCreateDeliveryStatus::Queued, None),
        Some(TaskOfferDispatch::Deferred(reason)) => {
            (TaskCreateDeliveryStatus::Deferred, Some(reason))
        }
        Some(TaskOfferDispatch::WorkerConnectionEnded) => {
            (TaskCreateDeliveryStatus::WorkerConnectionEnded, None)
        }
        Some(TaskOfferDispatch::DeferralUnconfirmed(reason)) => {
            (TaskCreateDeliveryStatus::DeferralUnconfirmed, Some(reason))
        }
        None => (TaskCreateDeliveryStatus::Unspecified, None),
    };
    // The Ledger records one reason for every full queue. Only this reply names the window.
    let reason = match reason {
        Some(DeliveryDeferralReason::WorkerQueueFull) if receiver_hold.is_some() => receiver_hold,
        reason => reason.map(wire_deferral_reason),
    };
    Ok(Response::new(CreateAssignmentResponse {
        assignment_id: id,
        delivery_status: status.into(),
        delivery_deferral_reason: reason.unwrap_or_default().into(),
        ..Default::default()
    }))
}

pub(super) fn task_offer(
    run: &RunId,
    command_id: &str,
    assignment_id: &str,
    member_id: &str,
    destination: &azami_formation::SeatBinding,
    summary: String,
) -> Delivery {
    Delivery {
        delivery_id: format!("delivery:{command_id}"),
        run_id: run.0.clone(),
        assignment_id: assignment_id.to_owned(),
        member_id: member_id.to_owned(),
        pane_id: destination.pane_id.clone(),
        expected_session_id: destination.session_id.clone(),
        message: Message {
            message_id: format!("message:{command_id}"),
            body: summary,
            ..Default::default()
        }
        .into(),
        action: DeliveryAction::FencedHandOff.into(),
        ..Default::default()
    }
}

pub(crate) async fn close_task_with_authority(
    lifecycle: &RunLifecycle,
    workers: &WorkerConnections,
    principal: RunPrincipal,
    request: CloseAssignmentRequest,
    admission: Option<azami_storage::MemberWriteAdmission<'_>>,
) -> ServiceResult<CloseAssignmentResponse> {
    if request.run_id.trim().is_empty()
        || request.assignment_id.trim().is_empty()
        || request.command_id.trim().is_empty()
    {
        return Err(ConnectError::invalid_argument("invalid_arguments"));
    }
    let run = RunId(request.run_id);
    let task = TaskId(request.assignment_id);
    let abandoned = std::sync::Mutex::new(Vec::new());
    let closed = lifecycle
        .close_task_with_entry(
            &RunCommand {
                run: &run,
                command_id: &request.command_id,
                occurred_at: now()?,
            },
            &principal,
            &task,
            |delivery, admitted_at, deadline, now| {
                workers.confirm_input_lease(
                    delivery,
                    admitted_at,
                    deadline,
                    now,
                    tokio::time::Instant::now(),
                )?;
                abandoned
                    .lock()
                    .expect("Task close lease mutex")
                    .push(delivery.clone());
                Ok(())
            },
            admission,
        )
        .await
        .map_err(command_error)?;
    for delivery in abandoned.into_inner().expect("Task close lease mutex") {
        workers.forget_input_admission(&delivery);
    }
    wake_observation_order_after_task_change(workers, &closed, &task);
    Ok(Response::new(CloseAssignmentResponse {
        run_id: run.0,
        assignment_id: task.0,
        ..Default::default()
    }))
}

pub(crate) async fn cancel_task_with_authority(
    lifecycle: &RunLifecycle,
    workers: &WorkerConnections,
    principal: RunPrincipal,
    request: CancelAssignmentRequest,
    admission: azami_storage::MemberWriteAdmission<'_>,
) -> ServiceResult<CancelAssignmentResponse> {
    if request.run_id.trim().is_empty()
        || request.assignment_id.trim().is_empty()
        || request.command_id.trim().is_empty()
        || (!request.reason.is_empty() && request.reason.trim().is_empty())
    {
        return Err(ConnectError::invalid_argument("invalid_arguments"));
    }
    let task = TaskId(request.assignment_id);
    let result = lifecycle
        .cancel_task_with_entry(
            &RunCommand {
                run: &RunId(request.run_id),
                command_id: &request.command_id,
                occurred_at: now()?,
            },
            &principal,
            task.clone(),
            request.reason,
            Some(admission),
        )
        .await;
    let result = match result {
        Ok(result) => result,
        Err(RunCommandError::Authorization(RunAuthorizationError::Denied)) => {
            return Err(ledger_error(LedgerError::RunActorRequired));
        }
        Err(RunCommandError::Load(error)) => return Err(load_error(error)),
        Err(RunCommandError::Ledger(error)) => {
            return Err(input_rejection(lifecycle, workers, error).await);
        }
        Err(other) => return Err(command_error(other)),
    };
    wake_observation_order_after_task_change(workers, &result, &task);
    let notice = cancellation_response_notice(&result.projection, &task);
    Ok(Response::new(CancelAssignmentResponse {
        notice: notice
            .map(crate::formation_reads::wire_cancellation_notice)
            .into(),
        run_id: result.projection.id().0.clone(),
        assignment_id: task.0,
        ..Default::default()
    }))
}

fn cancellation_response_notice(
    run: &azami_formation::Run,
    task: &TaskId,
) -> Option<azami_formation::CancellationNoticeSummary> {
    run.cancellation_notice_summary(task)
}

fn wake_observation_order_after_task_change(
    workers: &WorkerConnections,
    result: &azami_storage::LedgerCommandResult,
    task: &TaskId,
) {
    if !result.sequences.is_empty()
        && let Some(task) = result.projection.task(task)
        && let Some(binding) = result.projection.seat_binding(&task.task().member)
    {
        workers.wake_observation_order(Some(binding));
    }
}

pub(super) async fn submit_report_with_authority(
    lifecycle: &RunLifecycle,
    principal: RunPrincipal,
    request: SubmitReportRequest,
    admission: Option<azami_storage::MemberWriteAdmission<'_>>,
    workers: &WorkerConnections,
    extensions: &axum::http::Extensions,
) -> ServiceResult<SubmitReportResponse> {
    let RunPrincipal { run, member, .. } = &principal;
    let kind = match request.kind.as_known() {
        Some(WireReportKind::Progress) => ReportKind::Progress,
        Some(WireReportKind::Result) => ReportKind::Result,
        _ => return Err(ConnectError::invalid_argument("Invalid report kind")),
    };
    let id = ReportId(format!("report:{}", request.command_id));
    let command = RunCommand {
        run,
        command_id: &request.command_id,
        occurred_at: now()?,
    };
    let task = TaskId(request.assignment_id);
    let outcome = match admission {
        Some(admission) => {
            lifecycle
                .report_with_entry(
                    &command,
                    &principal,
                    &task,
                    azami_formation::Report {
                        id: id.clone(),
                        kind,
                        by: member.clone(),
                    },
                    &request.body,
                    admission,
                )
                .await
        }
        None => {
            lifecycle
                .report_with_notification(
                    &command,
                    &principal,
                    &task,
                    id.clone(),
                    kind,
                    &request.body,
                )
                .await
        }
    };
    let (projection, commit_unknown, notification_waiting) = match outcome {
        Ok((result, notification_waiting)) => (result.projection, false, notification_waiting),
        Err(RunCommandError::Ledger(LedgerError::DeliveryCommitUnknown(projection))) => {
            (*projection, true, None)
        }
        Err(error) => return Err(command_error(error)),
    };
    workers.report_committed(&run.0, &task.0);
    if let Some(transport) = extensions.get::<Arc<crate::workers::WorkerTransport>>()
        && let Some(member) = projection.occupant(&projection.start_facts().definition.coordinator)
    {
        let _dispatch = transport.wake_admitted_direct(
            azami_formation::message::MessageEndpoint {
                team: run.clone(),
                member: member.clone(),
            },
            extensions.get::<crate::AdmittedRequest>().cloned(),
        );
    }
    if commit_unknown {
        return Err(ledger_error(LedgerError::CommitUnknown));
    }
    Ok(Response::new(SubmitReportResponse {
        report_id: id.0,
        notification_waiting,
        ..Default::default()
    }))
}

#[expect(
    clippy::too_many_arguments,
    reason = "seating uses distinct caller and destination admission"
)]
pub(crate) async fn apply_seating_with_authority(
    lifecycle: &RunLifecycle,
    workers: &WorkerConnections,
    renderer: Option<FormationNoticeRenderer>,
    principal: &RunPrincipal,
    request: ApplySeatingPlanRequest,
    transport: Option<&crate::workers::WorkerTransport>,
    member_admission: azami_storage::MemberWriteAdmission<'_>,
    confirm_actor: impl Fn() -> Result<(), LedgerError> + Copy + Send + Sync,
) -> ServiceResult<ApplySeatingPlanResponse> {
    let run = RunId(request.run_id);
    let role_add = request
        .seating_intent
        .as_deref()
        .map(|intent| role_add_intent(intent, &run))
        .transpose()?
        .flatten();
    let plan = seating_changes(request.changes)?;
    if let Some(intent) = request.seating_intent.as_deref()
        && intent.starts_with(br#"[2,"member-add","#)
    {
        let invalid = || ConnectError::invalid_argument("Invalid seat addition intent");
        let (_, _, _, _, _, pairs): (u8, &str, &str, &str, &str, Vec<RolePane>) =
            serde_json::from_slice(intent).map_err(|_| invalid())?;
        if pairs.iter().any(|pair| pair.target.is_some())
            && !addition_matches_plan(&pairs, &plan.changes)
        {
            return Err(invalid());
        }
    }
    if plan
        .targets
        .iter()
        .any(|(binding, _)| !ExternalSession::classify(&binding.session_id).is_native())
    {
        let current = lifecycle
            .load_run(&run)
            .await
            .map_err(load_error)?
            .ok_or_else(|| ConnectError::not_found("Team is unavailable"))?;
        check_owned_coordinator(
            &current.start_facts().definition.coordinator,
            &plan.changes,
            |_| false,
        )?;
    }
    let revision = expected_seating_revision(&run, &request.seating_plan_revision, &plan.changes)?;
    let command = RunCommand {
        run: &run,
        command_id: &request.command_id,
        occurred_at: now()?,
    };
    let notice = if request.formation_notice_language.is_some()
        && !plan.changes.is_empty()
        && plan
            .changes
            .iter()
            .all(|change| matches!(change, SeatingChange::Add { .. }))
    {
        requested_formation_notice(
            workers,
            renderer,
            request.formation_notice_language.as_deref(),
            true,
        )
    } else if plan
        .changes
        .iter()
        .any(|change| matches!(change, SeatingChange::Reseat { .. }))
    {
        renderer.map(role_change_notices)
    } else {
        None
    };
    let notified = notice.is_some() && request.formation_notice_language.is_some();
    let lifecycle_override = notice.map(|notice| lifecycle.with_formation_notice(notice));
    let lifecycle = lifecycle_override.as_ref().unwrap_or(lifecycle);
    let mut confirmed = None;
    let mut new_seating = false;
    let admission = SeatingAdmission {
        member: Some(member_admission.clone()),
        derived_team_credential: None,
        binding_window: Box::new(|binding| {
            new_seating = true;
            seating_window(workers, &plan.targets, &mut confirmed, binding)
        }),
        confirm_commit: workers.seating_commit(&plan.targets, Some(member_admission)),
    };
    let outcome = if let Some(intent) = &role_add {
        if !addition_matches_plan(&intent.pairs, &plan.changes) {
            return Err(ConnectError::invalid_argument("Invalid Role addition plan"));
        }
        lifecycle
            .add_roles(
                &command,
                principal,
                &revision,
                &plan.changes,
                intent.digest,
                admission,
                confirm_actor,
            )
            .await
    } else {
        let digest = request
            .seating_intent
            .as_deref()
            .map(seating_intent_digest)
            .transpose()?;
        lifecycle
            .seat_with_admission(
                &command,
                principal,
                &revision,
                &plan.changes,
                digest,
                admission,
            )
            .await
    };
    let outcome = match outcome {
        Ok(outcome) => outcome,
        Err(RunCommandError::Ledger(error @ LedgerError::InvalidSeatingPlan(_))) => {
            return Err(input_rejection(lifecycle, workers, error).await);
        }
        Err(RunCommandError::Ledger(error)) => return Err(seating_ledger_error(error, confirmed)),
        Err(other) => return Err(command_error(other)),
    };
    if new_seating {
        finish_seating(
            (workers, transport),
            &outcome,
            &request.command_id,
            &plan,
            1 + usize::from(role_add.is_some()),
        )
        .await;
    }
    if let Some(transport) = transport {
        transport.wake_committed_seating(outcome.sequences.first());
    }
    let member_add = role_add.is_some()
        || request
            .seating_intent
            .as_deref()
            .is_some_and(|intent| intent.starts_with(br#"[2,"member-add","#));
    let added_seats = if member_add {
        let roles = plan.changes.iter().filter_map(|change| match change {
            SeatingChange::Add { role, .. } => Some(role.0.as_str()),
            _ => None,
        });
        let receipt = committed_role_add_seats(&outcome.projection, roles, confirm_actor);
        receipt?
    } else {
        Vec::new()
    };
    let formation_notice_status = if notified {
        Some(
            lifecycle
                .coordinator_formation_notice_status(&request.command_id, &outcome.projection)
                .await,
        )
    } else {
        None
    };
    Ok(Response::new(ApplySeatingPlanResponse {
        run_id: run.0,
        added_seats,
        formation_notice_status,
        ..Default::default()
    }))
}

fn role_change_notices(renderer: FormationNoticeRenderer) -> Arc<azami_storage::FormationNotice> {
    use azami_formation::RunTransition::ChangeSeat;
    Arc::new(move |run, entries| {
        entries
            .iter()
            .filter_map(|entry| {
                let ChangeSeat(SeatingChange::Reseat {
                    member,
                    destination,
                    ..
                }) = &entry.event.transition
                else {
                    return None;
                };
                let coordinator = *destination == run.start_facts().definition.coordinator;
                let copy = FormationNoticeCopy::RoleChanged(
                    run.name()?.as_str(),
                    &destination.0,
                    coordinator,
                );
                let body = renderer(run.communication_tag().unwrap_or("en"), copy)?;
                Some((member.clone(), body))
            })
            .collect()
    })
}

fn requested_formation_notice(
    workers: &WorkerConnections,
    renderer: Option<FormationNoticeRenderer>,
    language: Option<&str>,
    addition: bool,
) -> Option<Arc<azami_storage::FormationNotice>> {
    let (renderer, actor_language) = (renderer?, language?.to_owned());
    let observed = workers.picker_observations();
    Some(Arc::new(move |run, entries| {
        let mut notices = std::collections::HashMap::new();
        let coordinator = &run.start_facts().definition.coordinator;
        let (Some(team), Some(coordinator_member)) = (run.name(), run.occupant(coordinator)) else {
            return notices;
        };
        let language = run.communication_tag().unwrap_or(&actor_language);
        let rows = run
            .effective_roles()
            .filter_map(|role| {
                let member = run.occupant(&role.id)?;
                if addition
                    && !entries.iter().any(|entry| {
                        matches!(
                            &entry.event.transition, azami_formation::RunTransition::ChangeSeat(
                                SeatingChange::Add { member: added, role: added_role, .. }
                            ) if added == member && added_role == &role.id
                        )
                    })
                {
                    return None;
                }
                let binding = run.seat_binding(member);
                let pane = binding.and_then(|binding| {
                    observed.iter().find_map(|entry| {
                        let pane = entry.pane.as_option()?;
                        (entry.node_id == binding.node_id
                            && pane.pane_id == binding.pane_id
                            && entry.freshness == ObservationFreshness::Current
                            && if binding.awaiting_session() {
                                pane.window_id == binding.window_id
                            } else {
                                pane.session
                                    .as_option()
                                    .is_some_and(|session| session.session_id == binding.session_id)
                            })
                        .then_some(pane)
                    })
                });
                let session = pane.and_then(|pane| pane.session.as_option());
                let activity = match binding {
                    Some(binding) if !binding.session_id.is_empty() => {
                        session.and_then(|session| session.activity.as_deref())
                    }
                    _ => Some("waiting_for_conversation"),
                };
                Some(FormationNoticeSeat {
                    member: &member.0,
                    role: &role.id.0,
                    window: pane.and_then(|pane| pane.label.as_deref()),
                    activity,
                })
            })
            .collect::<Vec<_>>();
        if !rows.is_empty()
            && let Some(overview) = renderer(
                language,
                FormationNoticeCopy::Coordinator {
                    team: team.as_str(),
                    coordinator: &coordinator.0,
                    seats: &rows,
                    addition,
                },
            )
        {
            notices.insert(coordinator_member.clone(), overview);
        }
        notices
    }))
}

fn committed_role_add_seats<'a>(
    run: &Run,
    roles: impl Iterator<Item = &'a str>,
    confirm_actor: impl FnOnce() -> Result<(), LedgerError>,
) -> Result<Vec<PickerSeat>, ConnectError> {
    let seats = picker_seating(run).seats;
    let added = roles
        .map(|role| {
            let mut seat = seats
                .iter()
                .find(|seat| seat.role_id == role)
                .cloned()
                .ok_or_else(|| ledger_error(LedgerError::CommitUnknown))?;
            seat.session_id.clear();
            Ok(seat)
        })
        .collect::<Result<Vec<_>, ConnectError>>()?;
    // This check gates the receipt after the Ledger command has completed.
    confirm_actor().map_err(|_| ledger_error(LedgerError::CommitUnknown))?;
    Ok(added)
}

fn confirm_role_add_actor(
    principal: &RunPrincipal,
    context: &RequestContext,
) -> Result<(), LedgerError> {
    let RunPrincipal {
        run,
        member,
        binding,
        placement_event,
        ..
    } = principal;
    let placement_event = placement_event
        .clone()
        .ok_or(LedgerError::RunActorRequired)?;
    let seat = crate::worker_access::MemberBinding {
        run_id: run.0.clone(),
        member_id: member.0.clone(),
        node_id: binding.node_id.clone(),
        pane_id: binding.pane_id.clone(),
        session_id: binding.session_id.clone(),
        placement_event,
    };
    crate::workers_for_member(context.extensions())
        .is_ok_and(|workers| workers.recheck_member_credential(context.headers(), &seat))
        .then_some(())
        .ok_or(LedgerError::RunActorRequired)
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RolePane {
    role: String,
    label: Option<String>,
    target: Option<(String, String, String, Option<String>)>,
}

fn addition_matches_plan(pairs: &[RolePane], changes: &[SeatingChange]) -> bool {
    pairs.len() == changes.len()
        && pairs.iter().zip(changes).all(|(pair, change)| {
            matches!(change, SeatingChange::Add { role, binding, .. }
            if role.0 == pair.role && pair.target.as_ref().is_none_or(|target| {
                target.0 == binding.node_id
                    && target.1 == binding.pane_id
                    && target.2 == binding.session_id
                    && target.3 == binding.window_id
            }))
        })
}

struct RoleAddIntent {
    digest: [u8; 32],
    pairs: Vec<RolePane>,
}

fn role_add_intent(intent: &[u8], run: &RunId) -> Result<Option<RoleAddIntent>, ConnectError> {
    use azami_protocol::SeatingIntentVersion;

    if SeatingIntentVersion::from_bytes(intent) != Some(SeatingIntentVersion::NewRoles) {
        return Ok(None);
    }
    let invalid = || ConnectError::invalid_argument("Invalid Role addition intent");
    if intent.len() > 64 * 1024 {
        return Err(invalid());
    }
    let (version, mode, team, pairs): (u8, &str, &str, Vec<RolePane>) =
        serde_json::from_slice(intent).map_err(|_| invalid())?;
    let mut roles = std::collections::HashSet::new();
    if version != SeatingIntentVersion::NewRoles as u8
        || mode != "member-add"
        || team != run.0
        || pairs.is_empty()
        || pairs.iter().any(|pair| {
            pair.role.trim().is_empty()
                || pair.role.chars().any(char::is_control)
                || match (&pair.label, &pair.target) {
                    (Some(label), None) => label.trim().is_empty(),
                    (None, _) => false,
                    (Some(_), Some(_)) => true,
                }
                || !roles.insert(&pair.role)
        })
    {
        return Err(invalid());
    }
    Ok(Some(RoleAddIntent {
        digest: Sha256::digest(intent).into(),
        pairs,
    }))
}

// The versioned bytes identify the original selection. The resolved changes
// still go through the same authorization and observation checks on first use.
fn seating_intent_digest(intent: &[u8]) -> Result<[u8; 32], ConnectError> {
    use azami_protocol::SeatingIntentVersion;

    if intent.len() > 64 * 1024
        || !matches!(
            SeatingIntentVersion::from_bytes(intent),
            Some(SeatingIntentVersion::Legacy | SeatingIntentVersion::ExistingRoles)
        )
        || std::str::from_utf8(intent).is_err()
    {
        return Err(ConnectError::invalid_argument("invalid_arguments"));
    }
    Ok(Sha256::digest(intent).into())
}

fn check_owned_coordinator(
    coordinator: &RoleId,
    changes: &[SeatingChange],
    allow_native_owned: impl Fn(&SeatBinding) -> bool,
) -> Result<(), ConnectError> {
    for (role, binding) in changes.iter().filter_map(|change| match change {
        SeatingChange::Add { role, binding, .. }
        | SeatingChange::Transfer { role, binding, .. } => Some((role, binding)),
        SeatingChange::Reseat {
            destination,
            binding,
            ..
        } => Some((destination, binding)),
        SeatingChange::Vacate { .. } => None,
    }) {
        if role == coordinator
            && !ExternalSession::classify(&binding.session_id).is_native()
            && !allow_native_owned(binding)
        {
            return Err(ConnectError::failed_precondition(
                "target_session_ineligible",
            ));
        }
    }
    Ok(())
}

struct ConfirmedSeatingChanges {
    changes: Vec<SeatingChange>,
    targets: Vec<(SeatBinding, String)>,
}

fn seating_changes(
    changes: Vec<WireSeatingChange>,
) -> Result<ConfirmedSeatingChanges, ConnectError> {
    let mut targets = Vec::<(SeatBinding, String)>::new();
    let mut bind = |target: Option<SeatTarget>| {
        let target =
            target.ok_or_else(|| ConnectError::invalid_argument("Missing seating target"))?;
        let binding = SeatBinding {
            window_id: target.window_id,
            node_id: target.node_id,
            pane_id: target.pane_id,
            session_id: target.session_id,
        };
        targets.push((binding.clone(), target.binding_revision));
        Ok::<_, ConnectError>(binding)
    };
    let changes = changes
        .into_iter()
        .map(|change| {
            let change = match change.action {
                Some(Action::Add(entry)) => SeatingChange::Add {
                    role: RoleId(entry.role_id),
                    member: MemberId(entry.member_id),
                    binding: bind(entry.target.into_option())?,
                },
                Some(Action::Vacate(entry)) => SeatingChange::Vacate {
                    role: RoleId(entry.role_id),
                    member: MemberId(entry.member_id),
                },
                Some(Action::Transfer(entry)) => SeatingChange::Transfer {
                    role: RoleId(entry.role_id),
                    outgoing: MemberId(entry.outgoing_member_id),
                    successor: MemberId(entry.successor_member_id),
                    binding: bind(entry.target.into_option())?,
                    tasks: entry.assignment_ids.into_iter().map(TaskId).collect(),
                },
                Some(Action::Reseat(entry)) => SeatingChange::Reseat {
                    source: RoleId(entry.source_role_id),
                    destination: RoleId(entry.destination_role_id),
                    member: MemberId(entry.member_id),
                    binding: bind(entry.target.into_option())?,
                },
                None => return Err(ConnectError::invalid_argument("Missing seating change")),
            };
            Ok(change)
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(ConfirmedSeatingChanges { changes, targets })
}

pub(crate) async fn end_run_with_authority(
    lifecycle: &RunLifecycle,
    principal: &RunPrincipal,
    request: EndRunRequest,
    admission: Option<azami_storage::MemberWriteAdmission<'_>>,
    transport: Option<&crate::workers::WorkerTransport>,
) -> ServiceResult<EndRunResponse> {
    let run = explicit_team_id(request.run_id)?;
    let command = RunCommand {
        run: &run,
        command_id: &request.command_id,
        occurred_at: now()?,
    };
    let renderer = transport
        .and_then(|transport| transport.formation_notice_renderer)
        .zip(request.closure_notice_language.as_deref());
    let render = |team: &azami_formation::Run| {
        renderer.and_then(|(renderer, language)| render_end_notice(renderer, team, language))
    };
    let details = std::sync::Mutex::default();
    let notice = renderer.map(|_| azami_storage::ClosingNotice {
        confirmed_seating_revision: request.confirmed_seating_revision,
        render: &render,
        details: &details,
    });
    let supported = notice.is_some();
    let outcome = lifecycle
        .end_with_entry(&command, principal, admission, notice)
        .await
        .map_err(command_error)?;
    if let Some(transport) = transport {
        transport.wake_committed_seating(outcome.sequences.first());
    }
    let details = details.into_inner().expect("closure notice details");
    let closure_notices_reported = supported.then_some(details.is_some());
    if let Some(transport) = transport.filter(|_| supported) {
        let projection = &outcome.projection;
        let nodes = projection
            .effective_roles()
            .filter_map(|role| {
                let member = projection.occupant(&role.id)?;
                Some(projection.seat_binding(member)?.node_id.clone())
            })
            .collect();
        transport.wake_committed_close_notices(nodes);
    }
    let details = details.unwrap_or_default();
    Ok(Response::new(EndRunResponse {
        run_id: run.0,
        unconfirmed_notice_roles: details.pending,
        notice_roles_without_window: details.no_window,
        notice_roles_over_capacity: details.capacity,
        closure_notices_reported,
        ..Default::default()
    }))
}

fn render_end_notice(
    render: FormationNoticeRenderer,
    run: &azami_formation::Run,
    actor_language: &str,
) -> Option<String> {
    render(
        run.communication_tag().unwrap_or(actor_language),
        FormationNoticeCopy::Closure {
            team: run.name().map_or("", |name| name.as_str()),
        },
    )
}

async fn authenticate_run_principal(
    context: &RequestContext,
) -> Result<azami_application::RunPrincipal, ConnectError> {
    crate::authenticated_principal(context.headers(), context.extensions())
        .await
        .map_err(crate::workers::MemberAuthFailure::rpc_error)
}

fn now() -> Result<i64, ConnectError> {
    run_epoch_ms(SystemTime::now())
}

fn run_epoch_ms(time: SystemTime) -> Result<i64, ConnectError> {
    crate::unix_epoch_milliseconds(time)
        .ok_or_else(|| ConnectError::internal("The server clock is unavailable"))
}

fn authorization_error(error: RunAuthorizationError) -> ConnectError {
    match error {
        RunAuthorizationError::Denied => {
            ConnectError::permission_denied("The caller cannot perform this Team operation")
        }
        RunAuthorizationError::RunEnded => ledger_error(LedgerError::RunEnded),
        RunAuthorizationError::SourceFormationMismatch => {
            ConnectError::failed_precondition("source_formation_mismatch")
        }
    }
}

fn run_not_found() -> ConnectError {
    ConnectError::not_found("The Team does not exist")
}

fn load_error(error: LoadRunError) -> ConnectError {
    if let Some(diagnostic) = crate::formation_reads::ledger_read_diagnostic(&error) {
        return diagnostic;
    }
    match error {
        LoadRunError::Authorization(error) => authorization_error(error),
        LoadRunError::Ledger(error) => ledger_error(error),
        LoadRunError::InvalidHistory(_) => ConnectError::internal("The Team could not be loaded"),
    }
}

pub(crate) fn recipient_unavailable() -> ConnectError {
    ConnectError::failed_precondition("message_destination_unavailable")
}

fn command_error(error: RunCommandError) -> ConnectError {
    match error {
        RunCommandError::Authorization(error) => authorization_error(error),
        RunCommandError::MissingRun => run_not_found(),
        RunCommandError::Load(error) => load_error(error),
        RunCommandError::TargetNotSeated => {
            ConnectError::failed_precondition("target_member_not_seated")
        }
        RunCommandError::Ledger(error) => ledger_error(error),
    }
}

pub(crate) fn seating_revision_token(revision: &[usize]) -> String {
    revision
        .iter()
        .map(usize::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

type CheckedSeatingWindows = Result<Vec<Option<ObservedSeatingWindow>>, SeatingBindingRejection>;

fn seating_window(
    workers: &WorkerConnections,
    targets: &[(SeatBinding, String)],
    confirmed: &mut Option<CheckedSeatingWindows>,
    binding: &SeatBinding,
) -> Result<Option<ObservedSeatingWindow>, LedgerError> {
    let windows = confirmed
        .get_or_insert_with(|| workers.check_seating_windows(targets))
        .as_ref()
        .map_err(|_| LedgerError::TargetSessionIneligible)?;
    let window = targets
        .iter()
        .zip(windows)
        .find(|((target, _), _)| target == binding)
        .ok_or(LedgerError::TargetSessionIneligible)?
        .1;
    Ok(window.clone())
}

fn seating_ledger_error(
    error: LedgerError,
    confirmed: Option<CheckedSeatingWindows>,
) -> ConnectError {
    if matches!(error, LedgerError::TargetSessionIneligible)
        && let Some(Err(rejection)) = confirmed
    {
        return rejection.into_rpc_error();
    }
    ledger_error(error)
}

async fn input_rejection(
    lifecycle: &RunLifecycle,
    workers: &WorkerConnections,
    error: LedgerError,
) -> ConnectError {
    let delivery = match &error {
        LedgerError::DeliveryTransition(TransitionError::DeliveryInputUnresolved { delivery }) => {
            Some(delivery)
        }
        LedgerError::InvalidSeatingPlan(rejection) => rejection.blocking_delivery.as_ref(),
        _ => None,
    };
    let Some(delivery) = delivery else {
        return ledger_error(error);
    };
    let mut response =
        ConnectError::failed_precondition(error.code()).with_detail(ErrorDetail::from_message(
            "azami.v1.UnresolvedDeliveryInput",
            &azami_protocol::azami::v1::UnresolvedDeliveryInput {
                delivery_id: delivery.0.clone(),
                ..Default::default()
            },
        ));
    if let Ok(Some((admitted, deadline, now))) =
        lifecycle.delivery_input_lease_times(delivery).await
    {
        let after = match workers.confirm_input_lease(
            delivery,
            admitted,
            deadline,
            now,
            tokio::time::Instant::now(),
        ) {
            Ok(()) => Some(deadline),
            Err(LedgerError::DeliveryTransition(TransitionError::DeliveryInputLeaseActive {
                abandon_after_ms,
            })) => Some(abandon_after_ms),
            Err(_) => None,
        };
        if let Some(after) = after {
            response = response.with_detail(input_lease_detail(after));
        }
    }
    response
}

fn input_lease_detail(abandon_after_ms: i64) -> ErrorDetail {
    ErrorDetail::from_message(
        "azami.v1.DeliveryInputLeaseActive",
        &DeliveryInputLeaseActive {
            abandon_after_unix_ms: abandon_after_ms,
            ..Default::default()
        },
    )
}

pub(crate) fn ledger_error(error: LedgerError) -> ConnectError {
    match error {
        LedgerError::InvalidCommand
        | LedgerError::TeamNameUnchanged
        | LedgerError::ReservedMemberId
        | LedgerError::ReportBodyTooLarge
        | LedgerError::ContainsSecret => ConnectError::invalid_argument(error.code()),
        LedgerError::InvalidEvent => ConnectError::internal(error.code()),
        LedgerError::InvalidSeatingPlan(_) if error.code() == "invalid_arguments" => {
            ConnectError::invalid_argument(error.code())
        }
        LedgerError::InvalidSeatingPlan(_) => ConnectError::failed_precondition(error.code()),
        LedgerError::SeatingWindowOccupied {
            ref member,
            ref team,
        } => {
            ConnectError::failed_precondition(error.code()).with_detail(ErrorDetail::from_message(
                "azami.v1.SeatingWindowOccupied",
                &azami_protocol::azami::v1::SeatingWindowOccupied {
                    member_id: member.clone(),
                    team_id: team.0.clone(),
                    ..Default::default()
                },
            ))
        }
        LedgerError::RunActorRequired | LedgerError::FormationPreparationRejected => {
            ConnectError::permission_denied(error.code())
        }
        LedgerError::MemberObservationUnavailable => {
            ConnectError::unavailable(azami_protocol::MEMBER_OBSERVATION_UNAVAILABLE)
        }
        LedgerError::WorkerCredentialRejected => ConnectError::unauthenticated(error.code()),
        LedgerError::CommitUnknown | LedgerError::DeliveryCommitUnknown(_) => {
            ConnectError::failed_precondition(error.code())
        }
        LedgerError::SeatingPlanStale {
            ref current_revision,
        } => {
            let mut error = ConnectError::failed_precondition(error.code());
            error.response_headers_mut().insert(
                "azami-seating-plan-revision",
                axum::http::HeaderValue::from_str(&seating_revision_token(current_revision))
                    .expect("the revision token contains only integers and commas"),
            );
            error
        }
        LedgerError::DeliveryTransition(TransitionError::DeliveryInputUnresolved {
            ref delivery,
        }) => {
            ConnectError::failed_precondition(error.code()).with_detail(ErrorDetail::from_message(
                "azami.v1.UnresolvedDeliveryInput",
                &azami_protocol::azami::v1::UnresolvedDeliveryInput {
                    delivery_id: delivery.0.clone(),
                    ..Default::default()
                },
            ))
        }
        LedgerError::DeliveryTransition(TransitionError::DeliveryInputLeaseActive {
            abandon_after_ms,
        }) => ConnectError::failed_precondition(error.code())
            .with_detail(input_lease_detail(abandon_after_ms)),
        LedgerError::CommandConflict
        | LedgerError::TeamNameConflict
        | LedgerError::TaskClosure(_)
        | LedgerError::DeliveryTransition(_)
        | LedgerError::RunEnded
        | LedgerError::RunHasOpenTasks
        | LedgerError::ClosureSeatsChanged
        | LedgerError::ManagedRestartPending
        | LedgerError::ManagedChildRunning
        | LedgerError::ManagedParentUnavailable
        | LedgerError::ManagedRestartWorkUnresolved
        | LedgerError::EventKindUnavailable
        | LedgerError::SeatBindingChanged
        | LedgerError::TargetSessionIneligible => ConnectError::failed_precondition(error.code()),
        _ => ConnectError::internal("The Team operation could not be recorded"),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use axum::http::StatusCode;
    use azami_application::{InitialSeating, SeatingCommand};
    use azami_formation::{
        FormationDefinition, MemberId, RoleId, RunStart, RunTransition, SeatBinding, SeatingActor,
        SeatingChange,
    };
    use azami_protocol::azami::v1::{SeatAdd, SeatVacate};
    use azami_storage::{MigrationMode, Storage};

    use super::*;

    #[test]
    fn run_clock_error_is_internal() {
        let epoch = std::time::UNIX_EPOCH;
        let error = run_epoch_ms(epoch - std::time::Duration::from_millis(1)).unwrap_err();
        assert_eq!(error.code, connectrpc::ErrorCode::Internal);
        assert_eq!(
            error.message.as_deref(),
            Some("The server clock is unavailable")
        );
    }

    #[test]
    fn closure_error_identifies_the_unresolved_delivery_without_changing_the_code() {
        let id = DeliveryId("delivery:older".into());
        let error = ledger_error(LedgerError::DeliveryTransition(
            TransitionError::DeliveryInputUnresolved {
                delivery: id.clone(),
            },
        ));
        assert_eq!(error.message.as_deref(), Some("delivery_input_unresolved"));
        let expected = ErrorDetail::from_message(
            "azami.v1.UnresolvedDeliveryInput",
            &azami_protocol::azami::v1::UnresolvedDeliveryInput {
                delivery_id: id.0,
                ..Default::default()
            },
        );
        assert_eq!(error.details.len(), 1);
        assert_eq!(error.details[0].type_url, expected.type_url);
        assert_eq!(error.details[0].value, expected.value);
    }

    pub(crate) async fn assert_assignment_and_report_rpcs(
        storage: &Storage,
        http: &reqwest::Client,
        (origin, worker): (&str, &str),
        coordinator_token: &str,
        assignee_token: &str,
    ) {
        let unary = |rpc: &str, token: &str| {
            http.post(format!("{origin}/azami.v1.{rpc}"))
                .bearer_auth(token)
                .header("content-type", "application/proto")
                .header("connect-protocol-version", "1")
        };
        use azami_protocol::{
            FORMATION_PREPARATION_HEADER,
            azami::v1::{
                ExecuteFormationEntryRequest, ExecuteFormationEntryResponse,
                PrepareFormationEntryRequest, execute_formation_entry_request::Command,
                execute_formation_entry_response::Result as Reply,
            },
            formation_entry::Intent,
        };
        let execute = async |(pane, session): (&str, &str),
                             intent: Intent<'_>,
                             target: &str,
                             command_id: &str,
                             command: Command| {
            let prepared = unary("WorkerService/PrepareFormationEntry", worker)
                .body(
                    connectrpc::codec::encode_proto(&PrepareFormationEntryRequest {
                        version: 1,
                        route: i32::from(intent.route() as u8).into(),
                        pane_id: pane.into(),
                        session_id: session.into(),
                        team_id: "run:member-fixture".into(),
                        target_ids: vec![target.into()],
                        command_id: command_id.into(),
                        payload_digest: intent.payload_digest().to_vec(),
                        ..Default::default()
                    })
                    .unwrap(),
                )
                .send()
                .await
                .unwrap();
            if !prepared.status().is_success() {
                return prepared;
            }
            unary("WorkerService/ExecuteFormationEntry", worker)
                .header(
                    FORMATION_PREPARATION_HEADER,
                    prepared.headers()[FORMATION_PREPARATION_HEADER].clone(),
                )
                .body(
                    connectrpc::codec::encode_proto(&ExecuteFormationEntryRequest {
                        command: Some(command),
                        ..Default::default()
                    })
                    .unwrap(),
                )
                .send()
                .await
                .unwrap()
        };
        let leader = ("pane", "session");
        let assignee = ("other-pane", "other-session");

        let assign = CreateAssignmentRequest {
            command_id: "assign-fixture".into(),
            run_id: "run:member-fixture".into(),
            member_id: "other-member".into(),
            summary: "Review the fixture".into(),
            acceptance_criteria: vec!["Confirm the fixture".into()],
            ..Default::default()
        };
        let create = |binding| {
            execute(
                binding,
                Intent::TaskCreate {
                    recipient: &assign.member_id,
                    summary: &assign.summary,
                    editable_paths: &assign.editable_paths,
                    acceptance: &assign.acceptance_criteria,
                },
                &assign.member_id,
                &assign.command_id,
                assign.clone().into(),
            )
        };
        assert_eq!(create(assignee).await.status(), StatusCode::FORBIDDEN);
        let created = async |response: reqwest::Response| {
            assert_eq!(response.status(), StatusCode::OK);
            let result: ExecuteFormationEntryResponse =
                connectrpc::codec::decode_proto(&response.bytes().await.unwrap()).unwrap();
            let Some(Reply::CreatedTask(task)) = result.result else {
                panic!("expected Task creation");
            };
            *task
        };
        let assigned = created(create(leader).await).await;
        let already_assigned = created(create(leader).await).await;
        assert_eq!(assigned.assignment_id, "task:assign-fixture");
        assert_eq!(assigned.assignment_id, already_assigned.assignment_id);
        assert_eq!(
            assigned.delivery_status.as_known(),
            Some(TaskCreateDeliveryStatus::Queued)
        );
        // A prepared replay can report a current delivery outcome. The Event
        // comparison below verifies that it did not create another Delivery.

        let close_request = CloseAssignmentRequest {
            command_id: "close-assignment-fixture".into(),
            run_id: "run:member-fixture".into(),
            assignment_id: assigned.assignment_id.clone(),
            ..Default::default()
        };
        let retired = unary("FormationService/CloseAssignment", coordinator_token)
            .body(connectrpc::codec::encode_proto(&close_request).unwrap())
            .send()
            .await
            .unwrap();
        assert_eq!(retired.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert!(retired.bytes().await.unwrap().is_empty());
        let close = |pane, session| {
            execute(
                (pane, session),
                Intent::TaskClose {
                    task: &close_request.assignment_id,
                },
                &close_request.assignment_id,
                &close_request.command_id,
                close_request.clone().into(),
            )
        };
        let too_early = close("pane", "session").await;
        assert!(!too_early.status().is_success());
        assert!(
            too_early
                .text()
                .await
                .unwrap()
                .contains("assignment_result_required")
        );

        let report_body = "The fixture is verified.";
        let report = SubmitReportRequest {
            command_id: "report-fixture".into(),
            assignment_id: assigned.assignment_id.clone(),
            kind: WireReportKind::Result.into(),
            body: report_body.into(),
            ..Default::default()
        };
        let write = |binding| {
            execute(
                binding,
                Intent::TaskWrite {
                    task: Some(&report.assignment_id),
                    kind: WireReportKind::Result,
                    body: report_body.as_bytes(),
                },
                &report.assignment_id,
                &report.command_id,
                report.clone().into(),
            )
        };
        assert_eq!(write(leader).await.status(), StatusCode::FORBIDDEN);
        for _ in 0..2 {
            let response = write(assignee).await;
            assert_eq!(response.status(), StatusCode::OK);
            let result: ExecuteFormationEntryResponse =
                connectrpc::codec::decode_proto(&response.bytes().await.unwrap()).unwrap();
            let Some(Reply::WrittenTask(report)) = result.result else {
                panic!("expected the recorded Report");
            };
            assert_eq!(report.report_id, "report:report-fixture");
        }

        let run_id = RunId("run:member-fixture".into());
        let events = storage.read_run_events(&run_id).await.unwrap();
        let tasks = events
            .iter()
            .filter(|row| matches!(row.entry.event.transition, RunTransition::IssueTask { .. }))
            .collect::<Vec<_>>();
        let reports = events
            .iter()
            .filter(|row| {
                matches!(
                    row.entry.event.transition,
                    RunTransition::RecordReport { .. }
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(tasks.len(), 1);
        let registrations = events
            .iter()
            .filter(|row| {
                matches!(
                    row.entry.event.transition,
                    RunTransition::RegisterDelivery { .. }
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            registrations.len(),
            1,
            "a retry must share its original Delivery"
        );
        assert_eq!(registrations[0].entry.command_id, tasks[0].entry.command_id);

        assert_eq!(reports.len(), 1);
        assert_eq!(tasks[0].entry.actor.member, Some(MemberId("member".into())));
        assert_eq!(
            reports[0].entry.actor.member,
            Some(MemberId("other-member".into()))
        );
        let bodies = storage
            .read_report_bodies(&run_id, &[reports[0].sequence])
            .await
            .unwrap();
        assert_eq!(
            bodies.get(&reports[0].sequence).map(String::as_str),
            Some(report_body)
        );

        let denied = close("other-pane", "other-session").await;
        assert!(!denied.status().is_success());
        assert_eq!(storage.read_run_events(&run_id).await.unwrap(), events);

        for _ in 0..2 {
            use azami_protocol::azami::v1::{
                ExecuteFormationEntryResponse, execute_formation_entry_response::Result as Reply,
            };
            let closed = close("pane", "session").await;
            assert_eq!(closed.status(), StatusCode::OK);
            let result: ExecuteFormationEntryResponse =
                connectrpc::codec::decode_proto(&closed.bytes().await.unwrap()).unwrap();
            let Some(Reply::ClosedTask(closed)) = result.result else {
                panic!("expected Task closure");
            };
            assert_eq!(closed.run_id, run_id.0);
            assert_eq!(closed.assignment_id, assigned.assignment_id);
        }
        let settled = storage.read_run_events(&run_id).await.unwrap();
        assert_eq!(settled.len(), events.len() + 1);
        let closure = &settled.last().unwrap().entry;
        assert_eq!(closure.actor.member, Some(MemberId("member".into())));
        assert_eq!(
            closure.event.transition,
            RunTransition::CloseTask {
                by: MemberId("member".into()),
                task: TaskId(assigned.assignment_id),
            },
        );

        let retired_cancel = unary("FormationService/CancelAssignment", coordinator_token)
            .body(connectrpc::codec::encode_proto(&CancelAssignmentRequest::default()).unwrap())
            .send()
            .await
            .unwrap();
        assert_eq!(retired_cancel.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert!(retired_cancel.bytes().await.unwrap().is_empty());

        for (procedure, body) in [
            (
                "FormationService/RenameTeam",
                connectrpc::codec::encode_proto(&RenameTeamRequest {
                    command_id: "rename-retired".into(),
                    team_id: run_id.0.clone(),
                    name: "fixture-renamed".into(),
                    ..Default::default()
                })
                .unwrap(),
            ),
            (
                "FormationService/EndRun",
                connectrpc::codec::encode_proto(&EndRunRequest {
                    run_id: run_id.0.clone(),
                    command_id: "end-retired".into(),
                    ..Default::default()
                })
                .unwrap(),
            ),
        ] {
            let response = unary(procedure, coordinator_token)
                .body(body)
                .send()
                .await
                .unwrap();
            assert_eq!(
                response.status(),
                StatusCode::SERVICE_UNAVAILABLE,
                "{procedure}"
            );
            assert!(response.bytes().await.unwrap().is_empty());
        }
        for (token, run) in [
            (assignee_token, run_id.0.as_str()),
            (coordinator_token, "run:another-run"),
        ] {
            let request = connectrpc::codec::encode_proto(&EndRunRequest {
                run_id: run.into(),
                command_id: "end-denied".into(),
                ..Default::default()
            })
            .unwrap();
            let response = unary("FormationService/EndRun", token)
                .body(request)
                .send()
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        }
        assert_eq!(storage.read_run_events(&run_id).await.unwrap(), settled);
    }

    #[tokio::test]
    async fn picker_status_and_view_share_one_cold_team_replay() {
        use azami_protocol::azami::v1::ReadRunStatusRequest;
        use azami_storage::test_fixtures::{count_cold_snapshot_replays, count_run_event_reads};

        let directory = tempfile::tempdir().unwrap();
        let url = format!(
            "sqlite://{}?mode=rwc",
            directory.path().join("picker.sqlite").display()
        );
        let storage = Arc::new(Storage::connect(&url).await.unwrap());
        storage.migrate(MigrationMode::Explicit).await.unwrap();
        let reader = Arc::new(storage.register_ledger_reader().await.unwrap());
        let fixture = RunLifecycle::new(Arc::clone(&storage));
        let run = RunId("run:picker-cold".into());
        let member = MemberId("lead-member".into());
        let role = RoleId("lead".into());
        let binding = SeatBinding {
            node_id: "node".into(),
            pane_id: "pane".into(),
            session_id: "session".into(),
            window_id: None,
        };
        let principal = RunPrincipal {
            run: run.clone(),
            member: member.clone(),
            role: role.clone(),
            binding: binding.clone(),
            placement_event: None,
        };
        let start = fixture
            .start_with_seating(
                &SeatingCommand {
                    run: &run,
                    command_id: "picker-cold-start",
                    occurred_at: 1,
                    actor: &SeatingActor::Operator {
                        operator_id: "operator".into(),
                    },
                },
                InitialSeating {
                    start: RunStart {
                        definition: FormationDefinition::from_toml(
                            "version = 1
id = 'team'
coordinator = 'lead'
[[roles]]
id = 'lead'
",
                        )
                        .unwrap(),
                        definition_digest: "fixture-digest".into(),
                        azami_version: "fixture".into(),
                        policy_version: "1".into(),
                        enrolled_create: None,
                    },
                    operator_id: "operator".into(),
                    communication_tag: None,
                    source_run: None,
                    seats: vec![SeatingChange::Add {
                        role: role.clone(),
                        member: member.clone(),
                        binding: binding.clone(),
                    }],
                },
                |_| true,
            )
            .await
            .unwrap();

        // Credentials come from their own Storage so each read below still starts cold.
        const WORKER: &str = "picker-cold-worker";
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        azami_storage::test_fixtures::seed_enrolled_worker(
            &storage,
            "node",
            &origin,
            &Sha256::digest(WORKER).into(),
        )
        .await
        .unwrap();
        let transport = Arc::new(crate::workers::WorkerTransport::new(
            Arc::new(Storage::connect(&url).await.unwrap()),
            std::time::Duration::from_secs(30),
            azami_config::ServerCredentialLifetimes::resolve(None).unwrap(),
        ));
        let workers = &transport.connections;
        workers.connect(
            "node",
            "generation",
            azami_protocol::azami::v1::WorkerResources::default(),
            vec![azami_protocol::WORKER_OBSERVATIONS_CAPABILITY.into()],
        );
        let (_phase, status) = tokio::sync::watch::channel(crate::ServerPhase::Ready);
        let router = crate::api_router(
            Arc::clone(&transport),
            false,
            crate::ApiAdmission {
                reader,
                phase: status,
                active: Arc::new(tokio::sync::RwLock::new(())),
            },
        );
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let token = crate::tests::exchange_member_credential(
            &reqwest::Client::builder().no_proxy().build().unwrap(),
            &origin,
            WORKER,
            azami_protocol::azami::v1::MemberCredentialBinding {
                run_id: run.0.clone(),
                member_id: member.0.clone(),
                pane_id: "pane".into(),
                session_id: "session".into(),
                ..Default::default()
            },
        )
        .await;
        for prepare_first in [false, true] {
            // Use a different Storage to keep the fixture's writer cache out of the read path.
            let storage = Arc::new(Storage::connect(&url).await.unwrap());
            let lifecycle = RunLifecycle::new(Arc::clone(&storage));
            let ((), raw_reads) = count_run_event_reads(Box::pin(async {
                if prepare_first {
                    let (placement, prep) = count_cold_snapshot_replays(
                        storage.read_member_placement_snapshot(&run, &member),
                    )
                    .await;
                    assert!(placement.unwrap().is_some());
                    assert_eq!(prep, (1, start.sequences.len()));
                    let (placement, exchange) = count_cold_snapshot_replays(
                        storage.read_member_placement_snapshot(&run, &member),
                    )
                    .await;
                    assert!(placement.unwrap().is_some());
                    assert_eq!(exchange, (0, 0));
                }
                let (status, status_replay) =
                    count_cold_snapshot_replays(crate::formation_reads::read_status_with_entry(
                        &lifecycle,
                        workers,
                        &principal,
                        ReadRunStatusRequest {
                            run_id: run.0.clone(),
                            ..Default::default()
                        },
                        None,
                    ))
                    .await;
                let status = status.unwrap().body;
                assert_eq!(status.run_id, run.0);
                let coordinator = &status.member_overview.as_option().unwrap().members[0];
                assert_eq!(coordinator.member_id, member.0);
                assert_eq!(coordinator.is_coordinator, Some(true));
                assert_eq!(
                    status_replay,
                    if prepare_first {
                        (0, 0)
                    } else {
                        (1, start.sequences.len())
                    }
                );

                let context_for = || {
                    let mut headers = axum::http::HeaderMap::new();
                    headers.insert(
                        axum::http::header::AUTHORIZATION,
                        format!("Bearer {token}").parse().unwrap(),
                    );
                    let mut extensions = axum::http::Extensions::new();
                    extensions.insert(Arc::clone(&transport));
                    RequestContext::new(headers).with_extensions(extensions)
                };
                let (view, view_replay) = count_cold_snapshot_replays(read_picker_view(
                    &lifecycle,
                    workers,
                    context_for(),
                    ReadPickerViewRequest {
                        run_id: Some(run.0.clone()),
                        ..Default::default()
                    },
                ))
                .await;
                let seating = view.unwrap().body.seating.into_option().unwrap();
                assert!(!seating.seating_plan_revision.is_empty());
                assert_eq!(seating.seats[0].role_id, role.0);
                assert_eq!(view_replay, (0, 0));

                for (request, expected_code) in [
                    (
                        ReadPickerViewRequest {
                            team_name: Some("team".into()),
                            ..Default::default()
                        },
                        connectrpc::ErrorCode::PermissionDenied,
                    ),
                    (
                        ReadPickerViewRequest::default(),
                        connectrpc::ErrorCode::PermissionDenied,
                    ),
                    (
                        ReadPickerViewRequest {
                            run_id: Some(run.0.clone()),
                            team_name: Some("team".into()),
                            ..Default::default()
                        },
                        connectrpc::ErrorCode::InvalidArgument,
                    ),
                    (
                        ReadPickerViewRequest {
                            team_name: Some("INVALID NAME".into()),
                            ..Default::default()
                        },
                        connectrpc::ErrorCode::InvalidArgument,
                    ),
                ] {
                    let err = read_picker_view(&lifecycle, workers, context_for(), request)
                        .await
                        .unwrap_err();
                    assert_eq!(err.code, expected_code);
                }
            }))
            .await;
            assert_eq!(raw_reads, (0, 0));
        }
        server.abort();
    }

    #[tokio::test]
    async fn run_rpcs_validate_seating_and_record_one_prepared_close() {
        let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
            .await
            .unwrap();
        const FORMATION: &str = "version = 1\nid = 'team'\ncoordinator = 'coordinator'\n[[roles]]\nid = 'coordinator'\n[[roles]]\nid = 'reviewer'\n[[roles]]\nid = 'tester'\n[[roles]]\nid = 'observer'\n";
        let storage = Arc::new(Storage::connect(sqlite_fixture.url()).await.unwrap());
        storage.migrate(MigrationMode::Explicit).await.unwrap();
        let reader = Arc::new(storage.register_ledger_reader().await.unwrap());
        let lifecycle = Arc::new(RunLifecycle::new(Arc::clone(&storage)));
        let run = RunId("run:run-fixture".into());
        let actor = SeatingActor::Operator {
            operator_id: "operator".into(),
        };
        let start = lifecycle
            .start_with_seating(
                &SeatingCommand {
                    run: &run,
                    command_id: "start-fixture",
                    occurred_at: 1,
                    actor: &actor,
                },
                InitialSeating {
                    start: RunStart {
                        definition: FormationDefinition::from_toml(FORMATION).unwrap(),
                        definition_digest: "fixture-digest".into(),
                        azami_version: "0.0.2".into(),
                        policy_version: "1".into(),
                        enrolled_create: None,
                    },
                    operator_id: "operator".into(),
                    communication_tag: None,
                    source_run: None,
                    seats: ["coordinator", "reviewer"]
                        .into_iter()
                        .map(|role| SeatingChange::Add {
                            role: RoleId(role.into()),
                            member: MemberId(format!("{role}-member")),
                            binding: SeatBinding {
                                window_id: None,
                                node_id: "node-fixture".into(),
                                pane_id: format!("{role}-pane"),
                                session_id: format!("{role}-session"),
                            },
                        })
                        .collect(),
                },
                |_| true,
            )
            .await
            .unwrap();
        let lost_actor =
            committed_role_add_seats(&start.projection, ["reviewer"].into_iter(), || {
                Err(LedgerError::RunActorRequired)
            })
            .unwrap_err();
        assert_eq!(lost_actor.code, connectrpc::ErrorCode::FailedPrecondition);
        assert_eq!(
            lost_actor.message.as_deref(),
            Some("formation_outcome_unknown")
        );
        assert!(lost_actor.details.is_empty());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        const WORKER: &str = "registered-seating-fixture-worker";
        azami_storage::test_fixtures::seed_enrolled_worker(
            &storage,
            "node-fixture",
            &origin,
            &Sha256::digest(WORKER).into(),
        )
        .await
        .unwrap();
        let transport = Arc::new(crate::workers::WorkerTransport::new(
            Arc::clone(&storage),
            std::time::Duration::from_secs(5),
            azami_config::ServerCredentialLifetimes::resolve(None).unwrap(),
        ));
        transport.connections.connect(
            "node-fixture",
            "generation",
            azami_protocol::azami::v1::WorkerResources::default(),
            vec![azami_protocol::WORKER_OBSERVATIONS_CAPABILITY.into()],
        );
        let (_phase, status) = tokio::sync::watch::channel(crate::ServerPhase::Ready);
        let router = crate::api_router(
            transport,
            false,
            crate::ApiAdmission {
                reader,
                phase: status,
                active: Arc::new(tokio::sync::RwLock::new(())),
            },
        );
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        http.post(format!(
            "{origin}/azami.v1.WorkerService/ReportObservations"
        ))
        .bearer_auth(WORKER)
        .header("content-type", "application/proto")
        .header("connect-protocol-version", "1")
        .body(
            connectrpc::codec::encode_proto(
                &azami_protocol::azami::v1::ReportObservationsRequest {
                    connection_generation: "generation".into(),
                    sequence: 1,
                    report: Some(
                        azami_protocol::azami::v1::report_observations_request::Report::Snapshot(
                            Box::new(azami_protocol::azami::v1::ObservationSnapshot {
                                panes: vec![azami_protocol::azami::v1::ObservedPane {
                                    pane_id: "coordinator-pane".into(),
                                    session: azami_protocol::azami::v1::ObservedSession {
                                        session_id: "coordinator-session".into(),
                                        ..Default::default()
                                    }
                                    .into(),
                                    ..Default::default()
                                }],
                                ..Default::default()
                            }),
                        ),
                    ),
                    ..Default::default()
                },
            )
            .unwrap(),
        )
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
        let rejected_start_id = "reserved-start";
        let rejected_start = http
            .post(format!(
                "{origin}{}",
                FORMATION_SERVICE_START_RUN_SPEC.procedure
            ))
            .bearer_auth(WORKER)
            .header("content-type", "application/proto")
            .header("connect-protocol-version", "1")
            .body(
                connectrpc::codec::encode_proto(&StartRunRequest {
                    team_name: "rejected-start".into(),
                    command_id: rejected_start_id.into(),
                    formation_toml: FORMATION.into(),
                    worker_create: Some(WorkerCreateSource {
                        pane_id: "coordinator-pane".into(),
                        session_id: "coordinator-session".into(),
                        intent_digest: vec![0; 32],
                        ..Default::default()
                    })
                    .into(),
                    initial_seats: vec![SeatAdd {
                        role_id: "coordinator".into(),
                        member_id: "sELf".into(),
                        target: SeatTarget {
                            node_id: "node-fixture".into(),
                            pane_id: "coordinator-pane".into(),
                            session_id: "coordinator-session".into(),
                            binding_revision: "former-revision".into(),
                            ..Default::default()
                        }
                        .into(),
                        ..Default::default()
                    }],
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap();
        assert_eq!(rejected_start.status(), reqwest::StatusCode::BAD_REQUEST);
        assert!(
            rejected_start
                .text()
                .await
                .unwrap()
                .contains("reserved_member_id")
        );
        assert!(
            storage
                .read_run_events(&RunId(start_run_id(rejected_start_id)))
                .await
                .unwrap()
                .is_empty()
        );
        let coordinator_binding = azami_protocol::azami::v1::MemberCredentialBinding {
            run_id: run.0.clone(),
            member_id: "coordinator-member".into(),
            pane_id: "coordinator-pane".into(),
            session_id: "coordinator-session".into(),
            ..Default::default()
        };
        let prepared_member = http
            .post(format!(
                "{origin}/azami.v1.WorkerService/PrepareMemberCredential"
            ))
            .bearer_auth(WORKER)
            .header("content-type", "application/proto")
            .header("connect-protocol-version", "1")
            .body(connectrpc::codec::encode_proto(&coordinator_binding).unwrap())
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        let member_proof =
            prepared_member.headers()[azami_protocol::MEMBER_PREPARATION_HEADER].clone();
        let member_revision: azami_protocol::azami::v1::MemberCredentialRevision =
            connectrpc::codec::decode_proto(&prepared_member.bytes().await.unwrap()).unwrap();
        let exchanged_member = http
            .post(format!(
                "{origin}/azami.v1.WorkerService/ExchangeMemberCredential"
            ))
            .bearer_auth(WORKER)
            .header("content-type", "application/proto")
            .header("connect-protocol-version", "1")
            .header(azami_protocol::MEMBER_PREPARATION_HEADER, member_proof)
            .body(
                connectrpc::codec::encode_proto(
                    &azami_protocol::azami::v1::ExchangeMemberCredentialRequest {
                        binding: coordinator_binding.into(),
                        revision: member_revision.into(),
                        ..Default::default()
                    },
                )
                .unwrap(),
            )
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        let member_token = exchanged_member.headers()[azami_protocol::MEMBER_CREDENTIAL_HEADER]
            .to_str()
            .unwrap()
            .to_owned();
        let body = connectrpc::codec::encode_proto(&EndRunRequest {
            run_id: run.0.clone(),
            command_id: "end-fixture".into(),
            ..Default::default()
        })
        .unwrap();
        let request = |credential: &str| {
            http.post(format!("{origin}/azami.v1.FormationService/EndRun"))
                .bearer_auth(credential)
                .header("content-type", "application/proto")
                .header("connect-protocol-version", "1")
                .body(body.clone())
        };

        assert_eq!(
            request(WORKER).send().await.unwrap().status(),
            reqwest::StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            request(&member_token).send().await.unwrap().status(),
            reqwest::StatusCode::SERVICE_UNAVAILABLE
        );
        assert_eq!(
            storage.read_run_events(&run).await.unwrap().len(),
            start.sequences.len()
        );

        use azami_protocol::{
            FORMATION_PREPARATION_HEADER,
            azami::v1::{
                ExecuteFormationEntryRequest, ExecuteFormationEntryResponse,
                PrepareFormationEntryRequest, execute_formation_entry_response::Result as Reply,
            },
            formation_entry::Intent,
        };
        let worker_rpc = |method: &str| {
            http.post(format!("{origin}/azami.v1.WorkerService/{method}"))
                .bearer_auth(WORKER)
                .header("content-type", "application/proto")
                .header("connect-protocol-version", "1")
        };
        let execute = async |intent: Intent<'_>, team_id: &str, command_id: &str, command| {
            let prepared = worker_rpc("PrepareFormationEntry")
                .body(
                    connectrpc::codec::encode_proto(&PrepareFormationEntryRequest {
                        version: 1,
                        route: i32::from(intent.route() as u8).into(),
                        team_id: team_id.into(),
                        pane_id: "coordinator-pane".into(),
                        session_id: "coordinator-session".into(),
                        command_id: command_id.into(),
                        payload_digest: intent.payload_digest().to_vec(),
                        ..Default::default()
                    })
                    .unwrap(),
                )
                .send()
                .await
                .unwrap();
            if !prepared.status().is_success() {
                return prepared;
            }
            worker_rpc("ExecuteFormationEntry")
                .header(
                    FORMATION_PREPARATION_HEADER,
                    prepared.headers()[FORMATION_PREPARATION_HEADER].clone(),
                )
                .body(
                    connectrpc::codec::encode_proto(&ExecuteFormationEntryRequest {
                        command: Some(command),
                        ..Default::default()
                    })
                    .unwrap(),
                )
                .send()
                .await
                .unwrap()
        };
        let seat_request = async |mut request: ApplySeatingPlanRequest| {
            let selection = request
                .seating_intent
                .get_or_insert_with(|| br#"[2,[],[],[]]"#.to_vec())
                .clone();
            execute(
                Intent::MemberSeating(&selection),
                &request.run_id.clone(),
                &request.command_id.clone(),
                request.into(),
            )
            .await
        };
        let target = SeatBinding {
            window_id: None,
            node_id: "missing-node".into(),
            pane_id: "missing-pane".into(),
            session_id: "missing-session".into(),
        };
        let add = SeatingChange::Add {
            role: RoleId("tester".into()),
            member: MemberId("tester-member".into()),
            binding: target.clone(),
        };
        let request_to_add = ApplySeatingPlanRequest {
            command_id: "ineligible-fixture".into(),
            run_id: run.0.clone(),
            seating_plan_revision: seating_revision_token(
                &start.projection.seating_revision(&[add]),
            ),
            changes: vec![WireSeatingChange {
                action: SeatAdd {
                    role_id: "tester".into(),
                    member_id: "tester-member".into(),
                    target: SeatTarget {
                        node_id: target.node_id,
                        pane_id: target.pane_id,
                        session_id: target.session_id,
                        binding_revision: "former-revision".into(),
                        ..Default::default()
                    }
                    .into(),
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut reserved = request_to_add.clone();
        reserved.command_id = "reserved-add".into();
        let Some(Action::Add(add)) = &mut reserved.changes[0].action else {
            unreachable!("fixture fills a vacant Role");
        };
        add.member_id = "cOoRdInAtOr".into();
        let rejection = seat_request(reserved).await;
        assert_eq!(rejection.status(), reqwest::StatusCode::BAD_REQUEST);
        assert!(
            rejection
                .text()
                .await
                .unwrap()
                .contains("reserved_member_id")
        );

        let response = seat_request(request_to_add.clone()).await;
        assert_eq!(response.status(), reqwest::StatusCode::BAD_REQUEST);
        assert!(
            response
                .text()
                .await
                .unwrap()
                .contains("target_seat_unavailable")
        );
        assert_eq!(
            storage.read_run_events(&run).await.unwrap().len(),
            start.sequences.len()
        );

        let vacate = SeatingChange::Vacate {
            role: RoleId("reviewer".into()),
            member: MemberId("reviewer-member".into()),
        };
        let request_to_vacate = ApplySeatingPlanRequest {
            command_id: "seat-fixture".into(),
            run_id: run.0.clone(),
            seating_plan_revision: seating_revision_token(
                &start.projection.seating_revision(&[vacate]),
            ),
            changes: vec![WireSeatingChange {
                action: SeatVacate {
                    role_id: "reviewer".into(),
                    member_id: "reviewer-member".into(),
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        // The committed intent must match an exact retry.
        let current_intent = br#"[2,[],["reviewer"],[]]"#.to_vec();
        let request_to_vacate = ApplySeatingPlanRequest {
            seating_intent: Some(current_intent.clone()),
            ..request_to_vacate
        };
        let legacy_intent = br#"[1,[],["reviewer"],[]]"#.to_vec();
        let legacy_request = ApplySeatingPlanRequest {
            seating_intent: Some(legacy_intent.clone()),
            ..request_to_vacate.clone()
        };
        let before = storage.read_run_events(&run).await.unwrap();
        let first = seat_request(legacy_request.clone()).await;
        assert!(first.status().is_success(), "{first:?}");
        let after = storage.read_run_events(&run).await.unwrap();
        assert!(after.starts_with(&before));
        assert_eq!(after.len(), before.len() + 2);
        let conflict = seat_request(request_to_vacate.clone()).await;
        assert_eq!(conflict.status(), reqwest::StatusCode::BAD_REQUEST);
        assert_eq!(storage.read_run_events(&run).await.unwrap(), after);
        let request_to_vacate = legacy_request;

        // The matching replay reaches the ledger before freshness checks.
        for _ in 0..2 {
            let response = seat_request(request_to_vacate.clone()).await;
            assert!(response.status().is_success(), "{response:?}");
        }
        assert_eq!(
            storage.read_run_events(&run).await.unwrap().len(),
            start.sequences.len() + 2
        );

        // A concurrent same-intent commit can have resolved the label to a
        // different pane after the caller read the picker view.
        let recorded_add = SeatingChange::Add {
            role: RoleId("tester".into()),
            member: MemberId("tester-member".into()),
            binding: SeatBinding {
                node_id: "recorded-node".into(),
                pane_id: "recorded-pane".into(),
                session_id: "recorded-session".into(),
                window_id: None,
            },
        };
        let mut replay_add = request_to_add;
        replay_add.command_id = "member-add-fixture".into();
        let intent = serde_json::json!([
            2, "member-add", run.0, "member", "coordinator-member", [{"role": "tester", "label": "work"}],
        ])
        .to_string()
        .into_bytes();
        let current = lifecycle.load_run(&run).await.unwrap().unwrap();
        let revision = current.seating_revision(std::slice::from_ref(&recorded_add));
        lifecycle
            .seat_with_admission(
                &RunCommand {
                    run: &run,
                    command_id: &replay_add.command_id,
                    occurred_at: 2,
                },
                &RunPrincipal {
                    run: run.clone(),
                    member: MemberId("coordinator-member".into()),
                    role: RoleId("coordinator".into()),
                    binding: current
                        .seat_binding(&MemberId("coordinator-member".into()))
                        .unwrap()
                        .clone(),
                    placement_event: None,
                },
                &revision,
                &[recorded_add],
                Some(seating_intent_digest(&intent).unwrap()),
                azami_storage::SeatingAdmission::new(|_| true),
            )
            .await
            .unwrap();
        replay_add.seating_intent = Some(intent);
        let before_replay = storage.read_run_events(&run).await.unwrap();
        let response = seat_request(replay_add).await.error_for_status().unwrap();
        let response: ExecuteFormationEntryResponse =
            connectrpc::codec::decode_proto(&response.bytes().await.unwrap()).unwrap();
        let Some(Reply::AppliedSeating(reply)) = response.result else {
            panic!("missing seating result");
        };
        let [seat] = reply.added_seats.as_slice() else {
            panic!("missing recorded seat");
        };
        assert_eq!(seat.member_id, "tester-member");
        assert_eq!(seat.node_id, "recorded-node");
        assert_eq!(seat.pane_id, "recorded-pane");
        assert!(seat.session_id.is_empty());
        assert_eq!(storage.read_run_events(&run).await.unwrap(), before_replay);

        let current = lifecycle.load_run(&run).await.unwrap().unwrap();
        let principal = RunPrincipal {
            run: run.clone(),
            member: MemberId("coordinator-member".into()),
            role: RoleId("coordinator".into()),
            binding: current
                .seat_binding(&MemberId("coordinator-member".into()))
                .unwrap()
                .clone(),
            placement_event: None,
        };
        let picker_command = "picker-targeted-add";
        let bindings = ["reviewer", "observer"].map(|role| SeatBinding {
            node_id: "recorded-node".into(),
            pane_id: format!("{role}-pane"),
            session_id: format!("{role}-session"),
            window_id: None,
        });
        let roles = ["reviewer", "observer"];
        let intent_for = |indices: [usize; 2]| {
            let pairs = roles.into_iter().zip(indices).map(|(role, index)| {
                let binding = &bindings[index];
                serde_json::json!({
                    "role": role,
                    "target": [&binding.node_id, &binding.pane_id, &binding.session_id, &binding.window_id],
                })
            }).collect::<Vec<_>>();
            serde_json::to_vec(&serde_json::json!([
                2,
                "member-add",
                run.0,
                "operator",
                "",
                pairs
            ]))
            .unwrap()
        };
        let original = intent_for([0, 1]);
        let swapped = intent_for([1, 0]);
        let additions = roles
            .into_iter()
            .zip(&bindings)
            .map(|(role, binding)| SeatingChange::Add {
                role: RoleId(role.into()),
                member: MemberId(format!("{role}-replacement")),
                binding: binding.clone(),
            })
            .collect::<Vec<_>>();
        let revision = lifecycle
            .load_run(&run)
            .await
            .unwrap()
            .unwrap()
            .seating_revision(&additions);
        lifecycle
            .seat_with_admission(
                &RunCommand {
                    run: &run,
                    command_id: picker_command,
                    occurred_at: 3,
                },
                &principal,
                &revision,
                &additions,
                Some(seating_intent_digest(&original).unwrap()),
                azami_storage::SeatingAdmission::new(|_| true),
            )
            .await
            .unwrap();

        let conflict = read_committed_seating(
            &lifecycle,
            &principal,
            &run,
            picker_command,
            &swapped,
            || Ok(()),
        )
        .await
        .expect_err("swapped targets must conflict");
        assert_eq!(
            conflict.message.as_deref(),
            Some(LedgerError::CommandConflict.code())
        );
        let recorded = read_committed_seating(
            &lifecycle,
            &principal,
            &run,
            picker_command,
            &original,
            || Ok(()),
        )
        .await
        .unwrap()
        .unwrap();
        for (role, binding) in roles.into_iter().zip(&bindings) {
            assert!(
                recorded
                    .seats
                    .iter()
                    .any(|seat| seat.role_id == role && seat.pane_id == binding.pane_id)
            );
        }
        let before_close = storage.read_run_events(&run).await.unwrap();

        for _ in 0..2 {
            let response = execute(
                Intent::TeamClose,
                &run.0,
                "end-fixture",
                EndRunRequest {
                    run_id: run.0.clone(),
                    command_id: "end-fixture".into(),
                    ..Default::default()
                }
                .into(),
            )
            .await;
            assert!(response.status().is_success(), "{response:?}");
            let reply: ExecuteFormationEntryResponse =
                connectrpc::codec::decode_proto(&response.bytes().await.unwrap()).unwrap();
            let Some(Reply::ClosedTeam(reply)) = reply.result else {
                panic!("missing Team close result");
            };
            assert_eq!(reply.run_id, run.0);
        }
        let replay = seat_request(request_to_vacate).await;
        assert!(
            !replay.status().is_success(),
            "an ended Team cannot prepare seating"
        );
        let history = storage.read_run_events(&run).await.unwrap();
        assert_eq!(history.len(), before_close.len() + 1);
        assert_eq!(
            history.last().unwrap().entry.event.transition,
            RunTransition::End
        );
        server.abort();
    }

    async fn assert_cancel_task_projects_only_selected_notice(storage: Arc<Storage>) {
        use azami_formation::{
            DeliveryDeferralReason, Task, begin_cancellation_summary_projection_count,
            take_cancellation_summary_projection_count,
        };
        use azami_storage::{MemberEntryQuery, MemberWriteAdmission};

        storage.migrate(MigrationMode::Explicit).await.unwrap();
        let _reader = storage.register_ledger_reader().await.unwrap();
        let lifecycle = RunLifecycle::new(Arc::clone(&storage));
        let workers = WorkerConnections::new(std::time::Duration::from_secs(30));
        let origin = "http://127.0.0.1:8000";
        let worker_digest: [u8; 32] = Sha256::digest("cancel-notice-projection-worker").into();
        azami_storage::test_fixtures::seed_enrolled_worker(
            &storage,
            "node",
            origin,
            &worker_digest,
        )
        .await
        .unwrap();

        let run = RunId("run:cancel-single-projection".into());
        let lead = MemberId("lead-member".into());
        let worker = MemberId("worker-member".into());
        let lead_binding = SeatBinding {
            window_id: None,
            node_id: "node".into(),
            pane_id: "lead".into(),
            session_id: "lead-session".into(),
        };
        let worker_binding = SeatBinding {
            window_id: None,
            node_id: "node".into(),
            pane_id: "worker".into(),
            session_id: "worker-session".into(),
        };
        lifecycle
            .start_with_seating(
                &SeatingCommand {
                    run: &run,
                    command_id: "start",
                    occurred_at: 1,
                    actor: &SeatingActor::Operator {
                        operator_id: "operator".into(),
                    },
                },
                InitialSeating {
                    start: RunStart {
                        definition: FormationDefinition::from_toml(
                            "version = 1\nid = 'team'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'work'\n",
                        )
                        .unwrap(),
                        definition_digest: "fixture-digest".into(),
                        azami_version: "0.0.3".into(),
                        policy_version: "1".into(),
                        enrolled_create: None,
                    },
                    operator_id: "operator".into(),
                    communication_tag: None,
                    source_run: None,
                    seats: vec![
                        SeatingChange::Add {
                            role: RoleId("lead".into()),
                            member: lead.clone(),
                            binding: lead_binding.clone(),
                        },
                        SeatingChange::Add {
                            role: RoleId("work".into()),
                            member: worker.clone(),
                            binding: worker_binding,
                        },
                    ],
                },
                |_| true,
            )
            .await
            .unwrap();

        let principal = RunPrincipal {
            run: run.clone(),
            member: lead.clone(),
            role: RoleId("lead".into()),
            binding: lead_binding.clone(),
            placement_event: None,
        };

        for index in 0..32usize {
            let task_id = TaskId(format!("task:cancel-{index}"));
            lifecycle
                .create_task_with_fenced_delivery_ordered(
                    &RunCommand {
                        run: &run,
                        command_id: &format!("issue-{index}"),
                        occurred_at: i64::try_from(10 + index).unwrap(),
                    },
                    &principal,
                    Task {
                        id: task_id.clone(),
                        member: worker.clone(),
                        summary: "Bounded work".into(),
                        touching: vec![],
                        acceptance: vec!["Check cancellation".into()],
                    },
                    azami_storage::TaskOfferChecks::default(),
                    |_, _| Err(DeliveryDeferralReason::WorkerUnavailable),
                )
                .await
                .unwrap();
            if index < 31 {
                lifecycle
                    .cancel_task_with_entry(
                        &RunCommand {
                            run: &run,
                            command_id: &format!("cancel-{index}"),
                            occurred_at: i64::try_from(100 + index).unwrap(),
                        },
                        &principal,
                        task_id,
                        "Superseded".into(),
                        None,
                    )
                    .await
                    .unwrap();
            }
        }

        let consume = |placements: &[azami_storage::MemberPlacement]| {
            if placements.len() == 1 {
                Ok(())
            } else {
                Err(LedgerError::SeatBindingChanged)
            }
        };
        let confirm_live = || Ok(());
        let record_outcome = |_: azami_storage::MemberWriteOutcome| {};
        let admission = MemberWriteAdmission {
            query: MemberEntryQuery {
                binding: &lead_binding,
                team: Some(&run),
                team_name: None,
                authorize: None,
                allow_ended_coordinator: false,
                infer_task: false,
            },
            credential: (origin, &worker_digest),
            consume: &consume,
            confirm_live: &confirm_live,
            commit_gate: None,
            record_outcome: &record_outcome,
        };

        begin_cancellation_summary_projection_count();
        let response = cancel_task_with_authority(
            &lifecycle,
            &workers,
            principal,
            CancelAssignmentRequest {
                run_id: run.0.clone(),
                assignment_id: "task:cancel-31".into(),
                command_id: "cancel-31".into(),
                reason: "Final cancellation".into(),
                ..Default::default()
            },
            admission,
        )
        .await
        .unwrap()
        .body;
        let projected = take_cancellation_summary_projection_count();

        assert_eq!(response.run_id, run.0);
        assert_eq!(response.assignment_id, "task:cancel-31");
        let notice = response.notice.into_option().expect("cancellation notice");
        assert_eq!(notice.task_id, "task:cancel-31");
        assert_eq!(notice.member_id, worker.0);
        assert_eq!(notice.delivery_id, "delivery:cancel:cancel-31");
        assert_eq!(notice.message_id, "message:delivery:cancel:cancel-31");
        assert_eq!(notice.state, "pending");
        assert_eq!(
            projected, 1,
            "cancellation notice summaries assembled for cancel_task_with_authority"
        );
    }

    #[tokio::test]
    async fn cancel_task_projects_only_the_canceled_task_notice() {
        let sqlite = azami_storage::test_fixtures::SqliteFixture::new()
            .await
            .unwrap();
        let storage = Arc::new(Storage::connect(sqlite.url()).await.unwrap());
        assert_cancel_task_projects_only_selected_notice(storage).await;
    }

    #[tokio::test]
    #[ignore = "requires a disposable PostgreSQL cluster"]
    async fn postgres_cancel_task_projects_only_the_canceled_task_notice() {
        let database = azami_storage::PostgresDatabase::create().await.unwrap();
        let storage = Arc::new(Storage::connect(database.url()).await.unwrap());
        assert_cancel_task_projects_only_selected_notice(storage).await;
    }
}

#[cfg(test)]
#[test]
fn new_role_intent_may_repeat_display_labels_but_not_roles() {
    let run = RunId("run:team".into());
    let intent = |role| {
        serde_json::to_vec(&serde_json::json!([
            azami_protocol::SeatingIntentVersion::NewRoles as u8,
            "member-add",
            run.0,
            [
                { "role": "first", "label": "Editor" },
                { "role": role, "label": "Editor" },
            ],
        ]))
        .unwrap()
    };
    assert!(role_add_intent(&intent("second"), &run).unwrap().is_some());
    assert!(role_add_intent(&intent("first"), &run).is_err());
}

#[test]
fn seating_intent_digest_keeps_the_legacy_encoding_distinct() {
    let legacy = seating_intent_digest(br#"[1,[],[],[]]"#).unwrap();
    assert_ne!(legacy, seating_intent_digest(br#"[2,[],[],[]]"#).unwrap());
    let current = seating_intent_digest(br#"[2,[],[],[]]"#).unwrap();
    assert_eq!(current, seating_intent_digest(br#"[2,[],[],[]]"#).unwrap());
    assert!(seating_intent_digest(br#"[3,[],[],[]]"#).is_err());
}
