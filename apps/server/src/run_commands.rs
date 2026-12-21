//! Connect entry points for authorized Formation operations.

use std::{collections::BTreeMap, sync::Arc, time::SystemTime};

use axum::Router;
use azami_application::{
    InitialSeating, LoadRunError, RunAuthorizationError, RunCommand, RunCommandError, RunIntent,
    RunLifecycle, RunPrincipal, SeatingCommand,
};
use azami_formation::{
    DeliveryId, EnrolledCreate, FormationDefinition, MemberId, ReportId, ReportKind, RoleId, Run,
    RunId, RunStart, SeatBinding, SeatingActor, SeatingChange, Task, TaskId, TransitionError,
};
use azami_protocol::azami::v1::{
    AbandonDeliveryInputRequest, AbandonDeliveryInputResponse, ApplySeatingPlanRequest,
    ApplySeatingPlanResponse, CancelAssignmentRequest, CancelAssignmentResponse,
    CloseAssignmentRequest, CloseAssignmentResponse, CreateAssignmentRequest,
    CreateAssignmentResponse, Delivery, DeliveryAction, DeliveryInputLeaseActive, EndRunRequest,
    EndRunResponse, FORMATION_SERVICE_ABANDON_DELIVERY_INPUT_SPEC,
    FORMATION_SERVICE_APPLY_SEATING_PLAN_SPEC, FORMATION_SERVICE_CANCEL_ASSIGNMENT_SPEC,
    FORMATION_SERVICE_CREATE_ASSIGNMENT_SPEC, FORMATION_SERVICE_END_RUN_SPEC,
    FORMATION_SERVICE_READ_PICKER_VIEW_SPEC, FORMATION_SERVICE_RENAME_TEAM_SPEC,
    FORMATION_SERVICE_START_RUN_SPEC, FORMATION_SERVICE_SUBMIT_REPORT_SPEC,
    ListMemberPanesResponse, MemberPane, Message, ObservationFreshness, PickerSeat, PickerSeating,
    ReadPickerViewRequest, ReadPickerViewResponse, RenameTeamRequest, RenameTeamResponse,
    ReportKind as WireReportKind, SeatTarget, SeatingChange as WireSeatingChange, StartRunRequest,
    StartRunResponse, SubmitReportRequest, SubmitReportResponse, TaskCreateDeliveryStatus,
    WorkerCreateSource, seating_change::Action,
};
use azami_protocol::owned_session::ExternalSession;
use azami_protocol::start_run_id;
use azami_storage::{LedgerError, SeatingAdmission};
use connectrpc::{
    ConnectError, ErrorDetail, RequestContext, Response, ServiceResult, handler::FnHandler,
};
use sha2::{Digest as _, Sha256};

use crate::{
    WorkerConnections,
    formation_reads::wire_deferral_reason,
    workers::{SeatingBindingRejection, TaskOfferDispatch},
};

pub(crate) fn router(lifecycle: Arc<RunLifecycle>, workers: Arc<WorkerConnections>) -> Router {
    let start = FORMATION_SERVICE_START_RUN_SPEC;
    let rename = FORMATION_SERVICE_RENAME_TEAM_SPEC;
    let view = FORMATION_SERVICE_READ_PICKER_VIEW_SPEC;
    let end = FORMATION_SERVICE_END_RUN_SPEC;
    let abandon = FORMATION_SERVICE_ABANDON_DELIVERY_INPUT_SPEC;
    let seat = FORMATION_SERVICE_APPLY_SEATING_PLAN_SPEC;
    let create = FORMATION_SERVICE_CREATE_ASSIGNMENT_SPEC;
    let cancel = FORMATION_SERVICE_CANCEL_ASSIGNMENT_SPEC;
    let report = FORMATION_SERVICE_SUBMIT_REPORT_SPEC;
    let service =
        connectrpc::Router::new()
            .route(
                start.service(),
                start.method(),
                FnHandler::new({
                    let lifecycle = Arc::clone(&lifecycle);
                    let workers = Arc::clone(&workers);
                    move |context, request| {
                        let lifecycle = Arc::clone(&lifecycle);
                        let workers = Arc::clone(&workers);
                        async move { start_run(&lifecycle, &workers, context, request).await }
                    }
                }),
            )
            .route(
                rename.service(),
                rename.method(),
                FnHandler::new({
                    let lifecycle = Arc::clone(&lifecycle);
                    move |context, request| {
                        let lifecycle = Arc::clone(&lifecycle);
                        async move { rename_team(&lifecycle, context, request).await }
                    }
                }),
            )
            .route(
                view.service(),
                view.method(),
                FnHandler::new({
                    let lifecycle = Arc::clone(&lifecycle);
                    let workers = Arc::clone(&workers);
                    move |context, request| {
                        let lifecycle = Arc::clone(&lifecycle);
                        let workers = Arc::clone(&workers);
                        async move { read_picker_view(&lifecycle, &workers, context, request).await }
                    }
                }),
            )
            .route(
                end.service(),
                end.method(),
                FnHandler::new({
                    let lifecycle = Arc::clone(&lifecycle);
                    move |context, request| {
                        let lifecycle = Arc::clone(&lifecycle);
                        async move { end_run(&lifecycle, context, request).await }
                    }
                }),
            )
            .route(
                abandon.service(),
                abandon.method(),
                FnHandler::new({
                    let lifecycle = Arc::clone(&lifecycle);
                    let workers = Arc::clone(&workers);
                    move |context, request| {
                        let lifecycle = Arc::clone(&lifecycle);
                        let workers = Arc::clone(&workers);
                        async move { abandon_delivery_input(&lifecycle, &workers, context, request).await }
                    }
                }),
            )
            .route(
                create.service(),
                create.method(),
                FnHandler::new({
                    let lifecycle = Arc::clone(&lifecycle);
                    let workers = Arc::clone(&workers);
                    move |context, request| {
                        let lifecycle = Arc::clone(&lifecycle);
                        let workers = Arc::clone(&workers);
                        async move { create_task(&lifecycle, &workers, context, request).await }
                    }
                }),
            )
            .route(
                cancel.service(),
                cancel.method(),
                FnHandler::new({
                    let lifecycle = Arc::clone(&lifecycle);
                    move |context, request| {
                        let lifecycle = Arc::clone(&lifecycle);
                        async move { cancel_task(&lifecycle, context, request).await }
                    }
                }),
            )
            .route(
                report.service(),
                report.method(),
                FnHandler::new({
                    let lifecycle = Arc::clone(&lifecycle);
                    let workers = Arc::clone(&workers);
                    move |context, request| {
                        let lifecycle = Arc::clone(&lifecycle);
                        let workers = Arc::clone(&workers);
                        async move { submit_report(&lifecycle, &workers, context, request).await }
                    }
                }),
            )
            .route(
                seat.service(),
                seat.method(),
                FnHandler::new(move |context, request| {
                    let lifecycle = Arc::clone(&lifecycle);
                    let workers = Arc::clone(&workers);
                    async move {
                        apply_seating_plan(&lifecycle, &workers, context, request).await
                    }
                }),
            )
            .into_axum_service();
    Router::new()
        .route_service(start.procedure, service.clone())
        .route_service(rename.procedure, service.clone())
        .route_service(view.procedure, service.clone())
        .route_service(end.procedure, service.clone())
        .route_service(abandon.procedure, service.clone())
        .route_service(create.procedure, service.clone())
        .route_service(cancel.procedure, service.clone())
        .route_service(report.procedure, service.clone())
        .route_service(seat.procedure, service)
}

async fn start_run(
    lifecycle: &RunLifecycle,
    workers: &WorkerConnections,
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
    check_owned_coordinator(&definition.coordinator, &plan.changes)?;
    let start = RunStart {
        definition,
        enrolled_create: worker_create
            .as_ref()
            .map(|(_, _, _, identity)| identity.clone()),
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
                    communication_tag: None,
                    source_run: None,
                    seats: plan.changes,
                },
                name,
                (origin, &digest),
                async {
                    let guard = Arc::clone(&workers.create_observations).read_owned().await;
                    workers
                        .check_seating_bindings(&plan.targets)
                        .map_err(|_| LedgerError::TargetSessionIneligible)?;
                    let guide = source.coordinator_guide
                        && azami_protocol::valid_coordinator_guide_team_id(&run.0)
                        && workers.supports_coordinator_guide(&identity.node_id);
                    Ok((guard, guide))
                },
                workers.owned_seating_commit(&plan.targets),
            )
            .await
            .map_err(ledger_error)?
    } else {
        let principal = principal.ok_or_else(worker_create_denied)?;
        let authority = principal
            .authorize_start(&start.definition.id, source.as_ref())
            .map_err(authorization_error)?;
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
                    communication_tag: None,
                    source_run: source_id,
                    seats: plan.changes,
                },
                name,
                principal.placement_event(),
                SeatingAdmission {
                    binding_is_current: Box::new(|_| {
                        confirmed
                            .get_or_insert_with(|| workers.check_seating_bindings(&plan.targets))
                            .is_ok()
                    }),
                    confirm_commit: workers.owned_seating_commit(&plan.targets),
                },
            )
            .await
            .map_err(|error| seating_ledger_error(error, confirmed))?
    };
    Ok(Response::new(start_response(&outcome.projection)?))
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

async fn rename_team(
    lifecycle: &RunLifecycle,
    context: RequestContext,
    request: RenameTeamRequest,
) -> ServiceResult<RenameTeamResponse> {
    let principal = require_run_operator(&context).await?;
    rename_team_with_authority(lifecycle, &principal, request, || Ok(()), None).await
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
                && observation.binding_revision.is_some(),
            seating_issue: observation.seating_issue,
            ..Default::default()
        })
        .collect();
    ListMemberPanesResponse {
        panes,
        ..Default::default()
    }
}

async fn read_picker_view(
    lifecycle: &RunLifecycle,
    workers: &WorkerConnections,
    context: RequestContext,
    mut request: ReadPickerViewRequest,
) -> ServiceResult<ReadPickerViewResponse> {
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
        if let Some(command) = request.worker_create_command_id {
            let run = RunId(start_run_id(&command));
            let result = lifecycle
                .read_enrolled_create(&run, &command, &identity, (origin, &digest))
                .await
                .map_err(ledger_error)?;
            return Ok(Response::new(ReadPickerViewResponse {
                committed_worker_create: result.as_ref().map(start_response).transpose()?.into(),
                ..Default::default()
            }));
        }
        let mut panes = workers.picker_observations();
        if !panes.iter().any(|pane| {
            pane.node_id == identity.node_id
                && pane.pane.pane_id == identity.pane_id
                && pane.binding_revision.is_some()
                && pane
                    .pane
                    .session
                    .as_option()
                    .is_some_and(|session| session.session_id == source.session_id)
        }) {
            return Err(worker_create_denied());
        }
        // Keep pending observations in the same vacancy check so the CLI
        // can explain why a selected pane cannot be seated.
        panes.retain(|pane| pane.binding_revision.is_some() || pane.seating_issue.is_set());
        let candidates: Vec<_> = panes
            .iter()
            .map(|pane| (pane.node_id.clone(), pane.pane.pane_id.clone()))
            .collect();
        let vacant = lifecycle
            .enrolled_vacancies(&identity.node_id, (origin, &digest), &candidates)
            .await
            .map_err(ledger_error)?;
        panes.retain(|pane| vacant.contains(&(pane.node_id.clone(), pane.pane.pane_id.clone())));
        return Ok(Response::new(ReadPickerViewResponse {
            panes,
            ..Default::default()
        }));
    }
    if request.worker_create_command_id.is_some() {
        return Err(worker_create_denied());
    }
    let principal = authenticate_run_principal(&context).await?;
    let named = if let Some(name) = request.team_name.take() {
        if request.run_id.is_some() {
            return Err(ConnectError::invalid_argument("invalid_arguments"));
        }
        let name = azami_formation::TeamName::parse(&name)
            .map_err(|_| ConnectError::invalid_argument("invalid_arguments"))?;
        let (run, _) = lifecycle
            .load_operator_named_team(&principal, &name)
            .await
            .map_err(load_error)?
            .ok_or_else(|| ConnectError::failed_precondition("team_name_not_found"))?;
        request.run_id = Some(run.id().0.clone());
        if let Some(intent) = &mut request.seating_intent {
            let mut value: serde_json::Value = serde_json::from_slice(intent)
                .map_err(|_| ConnectError::invalid_argument("invalid_arguments"))?;
            if let Some(items) = value.as_array_mut()
                && items.get(1).and_then(serde_json::Value::as_str) == Some("member-add")
            {
                if items.get(2).and_then(serde_json::Value::as_str) != Some(name.as_str()) {
                    return Err(ConnectError::invalid_argument("invalid_arguments"));
                }
                items[2] = serde_json::Value::String(run.id().0.clone());
                *intent = serde_json::to_vec(&value)
                    .map_err(|_| ConnectError::invalid_argument("invalid_arguments"))?;
            }
        }
        Some(run)
    } else {
        None
    };
    let lookup = match (
        request.run_id.as_ref(),
        request.seating_command_id.as_deref(),
        request.seating_intent.as_deref(),
    ) {
        (Some(run), Some(command), Some(intent)) if !command.trim().is_empty() => {
            let run = RunId(run.clone());
            if let Some(roles) = role_add_intent(intent, &run)? {
                let confirm_actor = || confirm_role_add_actor(&principal, &context);
                let found = lifecycle
                    .read_role_add_intent(&run, command, &principal, roles.digest, confirm_actor)
                    .await
                    .map(|found| {
                        found.map(|run| {
                            let mut seating = picker_seating(&run);
                            seating.seats.retain(|seat| {
                                roles.pairs.iter().any(|pair| pair.role == seat.role_id)
                            });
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
                found
            } else {
                lifecycle
                    .read_seating_intent(&run, command, &principal, seating_intent_digest(intent)?)
                    .await
                    .map(|found| found.map(|run| picker_seating(&run)))
                    .map_err(command_error)?
            }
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
    let seating = if let Some(run) = named {
        principal
            .authorize(&run, RunIntent::Seat)
            .map_err(authorization_error)?;
        Some(picker_seating(&run))
    } else if let Some(run_id) = request.run_id {
        let run = lifecycle
            .load_authorized_run(&principal, &RunId(run_id), RunIntent::Seat)
            .await
            .map_err(load_error)?
            .ok_or_else(run_not_found)?;
        Some(picker_seating(&run))
    } else {
        if !matches!(principal, RunPrincipal::Operator { .. }) {
            return Err(authorization_error(RunAuthorizationError::Denied));
        }
        None
    };
    Ok(Response::new(ReadPickerViewResponse {
        panes: workers.picker_observations(),
        seating: seating.into(),
        ..Default::default()
    }))
}

fn picker_seating(run: &Run) -> PickerSeating {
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

async fn create_task(
    lifecycle: &RunLifecycle,
    workers: &WorkerConnections,
    context: RequestContext,
    request: CreateAssignmentRequest,
) -> ServiceResult<CreateAssignmentResponse> {
    let principal = authenticate_run_principal(&context).await?;
    create_task_with_authority(lifecycle, workers, principal, request, None).await
}

pub(super) async fn create_task_with_authority(
    lifecycle: &RunLifecycle,
    workers: &WorkerConnections,
    principal: RunPrincipal,
    request: CreateAssignmentRequest,
    admission: Option<azami_storage::MemberWriteAdmission<'_>>,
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
    let member = task.member.0.clone();
    let mut reservation = None;
    let command = RunCommand {
        run: &run,
        command_id: &request.command_id,
        occurred_at,
    };
    let reserve = |destination: &SeatBinding, previous_generation: Option<&str>| {
        let reserved = workers.reserve_task_offer(destination, previous_generation)?;
        let capability = (reserved.generation.clone(), true);
        reservation = Some((reserved, destination.clone()));
        Ok(capability)
    };
    let result = match admission {
        Some(admission) => {
            lifecycle
                .create_task_with_entry(&command, &principal, task, reserve, admission)
                .await
        }
        None => {
            lifecycle
                .create_task_with_fenced_delivery(&command, &principal, task, reserve)
                .await
        }
    }
    .map_err(command_error)?;
    let delivery = DeliveryId(format!("delivery:{}", request.command_id));
    let id = result
        .projection
        .delivery_binding(&delivery)
        .ok_or_else(|| ledger_error(LedgerError::InvalidEvent))?
        .0
        .0
        .clone();
    if let Some(error) = result.delivery_reoffer_error {
        tracing::warn!(
            code = error.code(),
            "Unable to confirm Task Delivery reoffer"
        );
        return Ok(Response::new(CreateAssignmentResponse {
            assignment_id: id,
            delivery_status: TaskCreateDeliveryStatus::ReofferUnconfirmed.into(),
            ..Default::default()
        }));
    }
    let dispatch = if let Some((reserved, destination)) = reservation
        && result.projection.delivery_is_pending(&delivery)
    {
        let mut offer = task_offer(
            &run,
            &request.command_id,
            &id,
            &member,
            &destination,
            summary,
        );
        offer.destination_team_name = result
            .projection
            .name()
            .map_or_else(String::new, |name| name.as_str().to_owned());
        offer.short_reference = lifecycle
            .task_delivery_reference(
                &run,
                &TaskId(id.clone()),
                &MemberId(member.clone()),
                &destination,
            )
            .await
            .map_or_else(String::new, |reference| reference.to_string());
        Some(
            workers
                .dispatch_task_offer(lifecycle, reserved, offer)
                .await,
        )
    } else {
        result
            .projection
            .delivery_deferral_reason(&delivery)
            .map(TaskOfferDispatch::Deferred)
    };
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
    Ok(Response::new(CreateAssignmentResponse {
        assignment_id: id,
        delivery_status: status.into(),
        delivery_deferral_reason: reason.map(wire_deferral_reason).unwrap_or_default().into(),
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
    lifecycle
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
    Ok(Response::new(CloseAssignmentResponse {
        run_id: run.0,
        assignment_id: task.0,
        ..Default::default()
    }))
}

async fn cancel_task(
    lifecycle: &RunLifecycle,
    context: RequestContext,
    request: CancelAssignmentRequest,
) -> ServiceResult<CancelAssignmentResponse> {
    let principal = require_run_operator(&context).await?;
    cancel_task_with_authority(lifecycle, principal, request, None).await
}

pub(crate) async fn cancel_task_with_authority(
    lifecycle: &RunLifecycle,
    principal: RunPrincipal,
    request: CancelAssignmentRequest,
    admission: Option<azami_storage::MemberWriteAdmission<'_>>,
) -> ServiceResult<CancelAssignmentResponse> {
    if (request.run_id.trim().is_empty() == request.team_name.is_none())
        || request.assignment_id.trim().is_empty()
        || request.command_id.trim().is_empty()
        || request.reason.trim().is_empty()
    {
        return Err(ConnectError::invalid_argument("invalid_arguments"));
    }
    let task = TaskId(request.assignment_id);
    let result = if let Some(name) = request.team_name {
        let name = azami_formation::TeamName::parse(&name)
            .map_err(|_| ConnectError::invalid_argument("invalid_arguments"))?;
        lifecycle
            .cancel_named_task(
                &principal,
                &name,
                &request.command_id,
                now()?,
                task.clone(),
                request.reason,
            )
            .await
    } else {
        lifecycle
            .cancel_task_with_entry(
                &RunCommand {
                    run: &RunId(request.run_id),
                    command_id: &request.command_id,
                    occurred_at: now()?,
                },
                &principal,
                task.clone(),
                request.reason,
                admission,
            )
            .await
    }
    .map_err(|error| match error {
        RunCommandError::Authorization(RunAuthorizationError::Denied) => {
            ledger_error(LedgerError::RunActorRequired)
        }
        RunCommandError::Load(error) => load_error(error),
        other => command_error(other),
    })?;
    let notice = result
        .projection
        .cancellation_notice_summaries()
        .into_iter()
        .find(|notice| notice.task_id == task.0);
    Ok(Response::new(CancelAssignmentResponse {
        notice: notice
            .map(crate::formation_reads::wire_cancellation_notice)
            .into(),
        run_id: result.projection.id().0.clone(),
        assignment_id: task.0,
        ..Default::default()
    }))
}

async fn submit_report(
    lifecycle: &RunLifecycle,
    workers: &WorkerConnections,
    context: RequestContext,
    request: SubmitReportRequest,
) -> ServiceResult<SubmitReportResponse> {
    let principal = authenticate_run_principal(&context).await?;
    submit_report_with_authority(lifecycle, principal, request, None, workers).await
}

pub(super) async fn submit_report_with_authority(
    lifecycle: &RunLifecycle,
    principal: RunPrincipal,
    request: SubmitReportRequest,
    admission: Option<azami_storage::MemberWriteAdmission<'_>>,
    workers: &WorkerConnections,
) -> ServiceResult<SubmitReportResponse> {
    let RunPrincipal::Member { run, member, .. } = &principal else {
        return Err(authorization_error(RunAuthorizationError::Denied));
    };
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
    match admission {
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
                .report_with_body(&command, &principal, &task, id.clone(), kind, &request.body)
                .await
        }
    }
    .map_err(command_error)?;
    workers.report_committed(&run.0, &task.0);
    Ok(Response::new(SubmitReportResponse {
        report_id: id.0,
        ..Default::default()
    }))
}

async fn apply_seating_plan(
    lifecycle: &RunLifecycle,
    workers: &WorkerConnections,
    context: RequestContext,
    request: ApplySeatingPlanRequest,
) -> ServiceResult<ApplySeatingPlanResponse> {
    let principal = authenticate_run_principal(&context).await?;
    let run = RunId(request.run_id);
    let role_add = request
        .seating_intent
        .as_deref()
        .map(|intent| role_add_intent(intent, &run))
        .transpose()?
        .flatten();
    let plan = seating_changes(request.changes)?;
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
        check_owned_coordinator(&current.start_facts().definition.coordinator, &plan.changes)?;
    }
    let revision = expected_seating_revision(&run, &request.seating_plan_revision, &plan.changes)?;
    let command = RunCommand {
        run: &run,
        command_id: &request.command_id,
        occurred_at: now()?,
    };
    let mut confirmed = None;
    let confirm_actor = || confirm_role_add_actor(&principal, &context);
    let admission = SeatingAdmission {
        binding_is_current: Box::new(|_| {
            confirmed
                .get_or_insert_with(|| workers.check_seating_bindings(&plan.targets))
                .is_ok()
        }),
        confirm_commit: workers.owned_seating_commit(&plan.targets),
    };
    let outcome = if let Some(intent) = &role_add {
        if intent.pairs.len() != plan.changes.len()
            || intent.pairs.iter().zip(&plan.changes).any(|(entry, change)| !matches!(change, SeatingChange::Add { role, .. } if role.0 == entry.role)) {
            return Err(ConnectError::invalid_argument("Invalid Role addition plan"));
        }
        lifecycle.add_roles(&command, &principal, &revision, &plan.changes, intent.digest, admission, confirm_actor).await
    } else {
        let digest = request.seating_intent.as_deref().map(seating_intent_digest).transpose()?;
        lifecycle.seat_with_admission(&command, &principal, &revision, &plan.changes, digest, admission).await
    }.map_err(|error| match error {
        RunCommandError::Ledger(error) => seating_ledger_error(error, confirmed),
        other => command_error(other),
    })?;
    let added_seats = if let Some(intent) = role_add {
        let seats = picker_seating(&outcome.projection).seats;
        let added = intent
            .pairs
            .iter()
            .map(|pair| {
                let mut seat = seats
                    .iter()
                    .find(|seat| seat.role_id == pair.role)
                    .cloned()
                    .ok_or_else(|| ConnectError::internal("Missing committed Role allocation"))?;
                seat.session_id.clear();
                Ok(seat)
            })
            .collect::<Result<Vec<_>, ConnectError>>()?;
        confirm_actor().map_err(ledger_error)?;
        added
    } else {
        Vec::new()
    };
    Ok(Response::new(ApplySeatingPlanResponse {
        run_id: run.0,
        added_seats,
        ..Default::default()
    }))
}

fn confirm_role_add_actor(
    principal: &RunPrincipal,
    context: &RequestContext,
) -> Result<(), LedgerError> {
    match principal {
        RunPrincipal::Operator { .. } => Ok(()),
        RunPrincipal::Member {
            run,
            member,
            binding,
            placement_event,
            ..
        } => {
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
        _ => Err(LedgerError::RunActorRequired),
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RolePane {
    role: String,
    label: String,
}

struct RoleAddIntent {
    digest: [u8; 32],
    pairs: Vec<RolePane>,
}

fn role_add_intent(intent: &[u8], run: &RunId) -> Result<Option<RoleAddIntent>, ConnectError> {
    if !intent.starts_with(b"[3,") {
        return Ok(None);
    }
    let invalid = || ConnectError::invalid_argument("Invalid Role addition intent");
    if intent.len() > 64 * 1024 {
        return Err(invalid());
    }
    let (version, mode, team, pairs): (u8, &str, &str, Vec<RolePane>) =
        serde_json::from_slice(intent).map_err(|_| invalid())?;
    let mut roles = std::collections::HashSet::new();
    let mut labels = std::collections::HashSet::new();
    if version != 3
        || mode != "member-add"
        || team != run.0
        || pairs.is_empty()
        || pairs.iter().any(|pair| {
            pair.role.trim().is_empty()
                || pair.role.chars().any(char::is_control)
                || pair.label.trim().is_empty()
                || !roles.insert(&pair.role)
                || !labels.insert(&pair.label)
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
    if intent.len() > 64 * 1024
        || !intent.starts_with(b"[2,")
        || std::str::from_utf8(intent).is_err()
    {
        return Err(ConnectError::invalid_argument("invalid_arguments"));
    }
    Ok(Sha256::digest(intent).into())
}

fn check_owned_coordinator(
    coordinator: &RoleId,
    changes: &[SeatingChange],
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
        if role == coordinator && !ExternalSession::classify(&binding.session_id).is_native() {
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

async fn end_run(
    lifecycle: &RunLifecycle,
    context: RequestContext,
    request: EndRunRequest,
) -> ServiceResult<EndRunResponse> {
    let principal = require_run_operator(&context).await?;
    end_run_with_authority(lifecycle, &principal, request, None).await
}

pub(crate) async fn end_run_with_authority(
    lifecycle: &RunLifecycle,
    principal: &RunPrincipal,
    request: EndRunRequest,
    admission: Option<azami_storage::MemberWriteAdmission<'_>>,
) -> ServiceResult<EndRunResponse> {
    let run = explicit_team_id(request.run_id)?;
    lifecycle
        .end_with_entry(
            &RunCommand {
                run: &run,
                command_id: &request.command_id,
                occurred_at: now()?,
            },
            principal,
            admission,
        )
        .await
        .map_err(command_error)?;
    Ok(Response::new(EndRunResponse {
        run_id: run.0,
        ..Default::default()
    }))
}

async fn abandon_delivery_input(
    lifecycle: &RunLifecycle,
    workers: &WorkerConnections,
    context: RequestContext,
    request: AbandonDeliveryInputRequest,
) -> ServiceResult<AbandonDeliveryInputResponse> {
    let principal = authenticate_run_principal(&context).await?;
    let run = explicit_team_id(request.run_id)?;
    let delivery = lifecycle
        .abandon_delivery_input(
            &RunCommand {
                run: &run,
                command_id: &request.command_id,
                occurred_at: now()?,
            },
            &principal,
            DeliveryId(request.delivery_id),
            request.reason,
            |delivery, admitted_at, deadline, now| {
                workers.confirm_input_lease(
                    delivery,
                    admitted_at,
                    deadline,
                    now,
                    tokio::time::Instant::now(),
                )
            },
        )
        .await
        .map_err(command_error)?;
    workers.forget_input_admission(&delivery);
    Ok(Response::new(AbandonDeliveryInputResponse {
        delivery_id: delivery.0,
        ..Default::default()
    }))
}

async fn require_run_operator(context: &RequestContext) -> Result<RunPrincipal, ConnectError> {
    crate::workers_for_member(context.extensions())
        .map_err(crate::workers::MemberAuthFailure::rpc_error)?
        .enrolled_operator(context.headers(), context.extensions())
        .await
        .map_err(crate::workers::MemberAuthFailure::rpc_error)
}

async fn authenticate_run_principal(
    context: &RequestContext,
) -> Result<azami_application::RunPrincipal, ConnectError> {
    crate::workers_for_member(context.extensions())
        .map_err(crate::workers::MemberAuthFailure::rpc_error)?
        .context_principal(context.headers(), context.extensions(), false)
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

fn command_error(error: RunCommandError) -> ConnectError {
    match error {
        RunCommandError::Authorization(error) => authorization_error(error),
        RunCommandError::MissingRun => run_not_found(),
        RunCommandError::TeamNameNotFound => {
            ConnectError::failed_precondition("team_name_not_found")
        }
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

fn seating_ledger_error(
    error: LedgerError,
    confirmed: Option<Result<(), SeatingBindingRejection>>,
) -> ConnectError {
    if matches!(error, LedgerError::TargetSessionIneligible)
        && let Some(Err(rejection)) = confirmed
    {
        return rejection.into_rpc_error();
    }
    ledger_error(error)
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
        LedgerError::RunActorRequired => ConnectError::permission_denied(error.code()),
        LedgerError::MemberObservationUnavailable => {
            ConnectError::unavailable(azami_protocol::MEMBER_OBSERVATION_UNAVAILABLE)
        }
        LedgerError::WorkerCredentialRejected => ConnectError::unauthenticated(error.code()),
        LedgerError::CommitUnknown => ConnectError::failed_precondition(error.code()),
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
        }) => {
            ConnectError::failed_precondition(error.code()).with_detail(ErrorDetail::from_message(
                "azami.v1.DeliveryInputLeaseActive",
                &DeliveryInputLeaseActive {
                    abandon_after_unix_ms: abandon_after_ms,
                    ..Default::default()
                },
            ))
        }
        LedgerError::CommandConflict
        | LedgerError::TeamNameConflict
        | LedgerError::TaskClosure(_)
        | LedgerError::DeliveryTransition(_)
        | LedgerError::RunEnded
        | LedgerError::RunHasOpenTasks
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
        let assign_procedure = "FormationService/CreateAssignment";
        let assign_body = connectrpc::codec::encode_proto(&CreateAssignmentRequest {
            command_id: "assign-fixture".into(),
            run_id: "run:member-fixture".into(),
            member_id: "other-member".into(),
            summary: "Review the fixture".into(),
            acceptance_criteria: vec!["Confirm the fixture".into()],
            ..Default::default()
        })
        .unwrap();
        let denied = unary(assign_procedure, assignee_token)
            .body(assign_body.clone())
            .send()
            .await
            .unwrap();
        assert_eq!(denied.status(), StatusCode::FORBIDDEN);
        let assigned = unary(assign_procedure, coordinator_token)
            .body(assign_body.clone())
            .send()
            .await
            .unwrap();
        assert_eq!(assigned.status(), StatusCode::OK);
        let assigned: CreateAssignmentResponse =
            connectrpc::codec::decode_proto(&assigned.bytes().await.unwrap()).unwrap();
        let already_assigned = unary(assign_procedure, coordinator_token)
            .body(assign_body)
            .send()
            .await
            .unwrap();
        assert_eq!(already_assigned.status(), StatusCode::OK);
        let already_assigned: CreateAssignmentResponse =
            connectrpc::codec::decode_proto(&already_assigned.bytes().await.unwrap()).unwrap();
        assert_eq!(assigned.assignment_id, "task:assign-fixture");
        assert_eq!(assigned.assignment_id, already_assigned.assignment_id);
        assert_eq!(
            assigned.delivery_status.as_known(),
            Some(TaskCreateDeliveryStatus::Queued)
        );
        assert_eq!(
            already_assigned.delivery_status.as_known(),
            Some(TaskCreateDeliveryStatus::Unspecified)
        );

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
        assert_eq!(retired.status(), StatusCode::NOT_IMPLEMENTED);
        let error: serde_json::Value =
            serde_json::from_slice(&retired.bytes().await.unwrap()).unwrap();
        assert_eq!(error["code"], "unimplemented");
        let close = async |pane: &str, session: &str| {
            use azami_protocol::{
                FORMATION_PREPARATION_HEADER,
                azami::v1::{ExecuteFormationEntryRequest, PrepareFormationEntryRequest},
                formation_entry::Intent,
            };
            let intent = Intent::TaskClose {
                task: &close_request.assignment_id,
            };
            let prepared = unary("WorkerService/PrepareFormationEntry", worker)
                .body(
                    connectrpc::codec::encode_proto(&PrepareFormationEntryRequest {
                        version: 1,
                        route: i32::from(intent.route() as u8).into(),
                        pane_id: pane.into(),
                        session_id: session.into(),
                        team_id: close_request.run_id.clone(),
                        target_ids: vec![close_request.assignment_id.clone()],
                        command_id: close_request.command_id.clone(),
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
                        command: Some(close_request.clone().into()),
                        ..Default::default()
                    })
                    .unwrap(),
                )
                .send()
                .await
                .unwrap()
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

        let report_procedure = "FormationService/SubmitReport";
        let report_body = "The fixture is verified.";
        let report_request = connectrpc::codec::encode_proto(&SubmitReportRequest {
            command_id: "report-fixture".into(),
            assignment_id: assigned.assignment_id.clone(),
            kind: WireReportKind::Result.into(),
            body: report_body.into(),
            ..Default::default()
        })
        .unwrap();
        let denied = unary(report_procedure, coordinator_token)
            .body(report_request.clone())
            .send()
            .await
            .unwrap();
        assert_eq!(denied.status(), StatusCode::FORBIDDEN);
        let reported = unary(report_procedure, assignee_token)
            .body(report_request.clone())
            .send()
            .await
            .unwrap();
        assert_eq!(reported.status(), StatusCode::OK);
        let reported: SubmitReportResponse =
            connectrpc::codec::decode_proto(&reported.bytes().await.unwrap()).unwrap();
        let already_reported = unary(report_procedure, assignee_token)
            .body(report_request)
            .send()
            .await
            .unwrap();
        assert_eq!(already_reported.status(), StatusCode::OK);
        let already_reported: SubmitReportResponse =
            connectrpc::codec::decode_proto(&already_reported.bytes().await.unwrap()).unwrap();
        assert_eq!(reported.report_id, already_reported.report_id);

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

        for (procedure, body) in [
            (
                "FormationService/CancelAssignment",
                connectrpc::codec::encode_proto(&CancelAssignmentRequest {
                    command_id: "cancel-retired".into(),
                    run_id: run_id.0.clone(),
                    assignment_id: close_request.assignment_id.clone(),
                    reason: "Fixture cancellation".into(),
                    ..Default::default()
                })
                .unwrap(),
            ),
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
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{procedure}");
            let detail: serde_json::Value =
                serde_json::from_str(&response.text().await.unwrap()).unwrap();
            assert_eq!(
                detail["message"], "Caller credential rejected",
                "{procedure}"
            );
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
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        }
        assert_eq!(storage.read_run_events(&run_id).await.unwrap(), settled);
    }

    #[tokio::test]
    async fn run_rpcs_validate_seating_and_record_one_end_for_the_operator() {
        seating_intent_contract("sqlite://:memory:").await;
    }

    #[tokio::test]
    #[ignore = "requires a dedicated disposable PostgreSQL database supplied by CI"]
    async fn postgres_run_rpcs_validate_seating_and_record_one_end_for_the_operator() {
        let database = azami_storage::PostgresDatabase::create().await.unwrap();
        let url = database.url().to_owned();
        seating_intent_contract(&url).await;
    }

    async fn seating_intent_contract(url: &str) {
        const FORMATION: &str = "version = 1\nid = 'team'\ncoordinator = 'coordinator'\n[[roles]]\nid = 'coordinator'\n[[roles]]\nid = 'reviewer'\n[[roles]]\nid = 'tester'\n";
        let storage = Arc::new(Storage::connect(url).await.unwrap());
        storage.migrate(MigrationMode::Explicit).await.unwrap();
        let _reader = storage.register_ledger_reader().await.unwrap();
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
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        azami_storage::test_fixtures::seed_enrolled_client(
            &storage,
            "fixture-client",
            &origin,
            &Sha256::digest("fixture-operator").into(),
        )
        .await
        .unwrap();
        let workers = Arc::new(crate::workers::WorkerTransport::new(
            Arc::clone(&storage),
            std::time::Duration::from_secs(5),
            azami_config::ServerCredentialLifetimes::resolve(None).unwrap(),
        ));
        let router = crate::workers::with_request_origin(
            router(lifecycle, Arc::clone(&workers.connections)),
            false,
        )
        .layer(axum::Extension(workers));
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let rejected_start_id = "reserved-start";
        let rejected_start = http
            .post(format!(
                "{origin}{}",
                FORMATION_SERVICE_START_RUN_SPEC.procedure
            ))
            .bearer_auth("fixture-operator")
            .header("content-type", "application/proto")
            .header("connect-protocol-version", "1")
            .body(
                connectrpc::codec::encode_proto(&StartRunRequest {
                    team_name: "rejected-start".into(),
                    command_id: rejected_start_id.into(),
                    formation_toml: FORMATION.into(),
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
        let body = connectrpc::codec::encode_proto(&EndRunRequest {
            run_id: run.0.clone(),
            command_id: "end-fixture".into(),
            ..Default::default()
        })
        .unwrap();
        let request = |credential: &'static str| {
            http.post(format!(
                "{origin}{}",
                FORMATION_SERVICE_END_RUN_SPEC.procedure
            ))
            .bearer_auth(credential)
            .header("content-type", "application/proto")
            .header("connect-protocol-version", "1")
            .body(body.clone())
        };

        assert_eq!(
            request("fixture-worker").send().await.unwrap().status(),
            reqwest::StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            storage.read_run_events(&run).await.unwrap().len(),
            start.sequences.len()
        );

        let seat_request_as = |request: ApplySeatingPlanRequest, bearer| {
            http.post(format!(
                "{origin}{}",
                FORMATION_SERVICE_APPLY_SEATING_PLAN_SPEC.procedure
            ))
            .bearer_auth(bearer)
            .header("content-type", "application/proto")
            .header("connect-protocol-version", "1")
            .body(connectrpc::codec::encode_proto(&request).unwrap())
        };
        let seat_request = |request| seat_request_as(request, "fixture-operator");
        let target = SeatBinding {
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
        let rejection = seat_request(reserved).send().await.unwrap();
        assert_eq!(rejection.status(), reqwest::StatusCode::BAD_REQUEST);
        assert!(
            rejection
                .text()
                .await
                .unwrap()
                .contains("reserved_member_id")
        );

        let response = seat_request(request_to_add).send().await.unwrap();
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
        // Keep the no-envelope path above and verify the supplied current intent
        // through both the mutating RPC and the picker command lookup.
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
        let rejected = seat_request(legacy_request.clone()).send().await.unwrap();
        assert_eq!(rejected.status(), reqwest::StatusCode::BAD_REQUEST);
        assert!(rejected.text().await.unwrap().contains("invalid_arguments"));
        assert_eq!(storage.read_run_events(&run).await.unwrap(), before);

        // The matching replay reaches the ledger before freshness checks.
        for _ in 0..2 {
            let response = seat_request(request_to_vacate.clone())
                .send()
                .await
                .unwrap();
            assert!(response.status().is_success(), "{response:?}");
        }
        assert_eq!(
            storage.read_run_events(&run).await.unwrap().len(),
            start.sequences.len() + 2
        );

        let lookup = |intent: Vec<u8>, bearer| {
            http.post(format!("{origin}/azami.v1.FormationService/ReadPickerView"))
                .bearer_auth(bearer)
                .header("content-type", "application/proto")
                .header("connect-protocol-version", "1")
                .body(
                    connectrpc::codec::encode_proto(&ReadPickerViewRequest {
                        run_id: Some(run.0.clone()),
                        seating_command_id: Some("seat-fixture".into()),
                        seating_intent: Some(intent),
                        ..Default::default()
                    })
                    .unwrap(),
                )
                .send()
        };
        let response = lookup(current_intent.clone(), "fixture-operator")
            .await
            .unwrap();
        assert!(response.status().is_success());
        let view: ReadPickerViewResponse =
            connectrpc::codec::decode_proto(&response.bytes().await.unwrap()).unwrap();
        assert_eq!(
            view.committed_seating_run_id.as_deref(),
            Some(run.0.as_str())
        );
        assert!(view.seating.is_set());
        assert!(
            !view
                .seating
                .seats
                .iter()
                .any(|seat| seat.role_id == "reviewer")
        );
        assert!(view.seating.role_ids.iter().any(|role| role == "reviewer"));

        let committed = storage.read_run_events(&run).await.unwrap();
        let wrong_actor = seat_request_as(request_to_vacate.clone(), "fixture-worker")
            .send()
            .await
            .unwrap();
        assert!(!wrong_actor.status().is_success());
        let rejected = seat_request(legacy_request).send().await.unwrap();
        assert_eq!(rejected.status(), reqwest::StatusCode::BAD_REQUEST);
        assert!(rejected.text().await.unwrap().contains("invalid_arguments"));
        let rejected = lookup(legacy_intent, "fixture-operator").await.unwrap();
        assert_eq!(rejected.status(), reqwest::StatusCode::BAD_REQUEST);
        assert!(rejected.text().await.unwrap().contains("invalid_arguments"));
        let conflict = seat_request(ApplySeatingPlanRequest {
            seating_intent: Some(br#"[2,[],["tester"],[]]"#.to_vec()),
            ..request_to_vacate.clone()
        })
        .send()
        .await
        .unwrap();
        assert!(
            conflict
                .text()
                .await
                .unwrap()
                .contains("ledger_command_conflict")
        );
        assert!(
            !lookup(current_intent.clone(), "fixture-worker")
                .await
                .unwrap()
                .status()
                .is_success()
        );
        let replay = lookup(current_intent, "fixture-operator").await.unwrap();
        assert!(replay.status().is_success());
        let replay: ReadPickerViewResponse =
            connectrpc::codec::decode_proto(&replay.bytes().await.unwrap()).unwrap();
        assert_eq!(
            replay.committed_seating_run_id.as_deref(),
            Some(run.0.as_str())
        );
        assert_eq!(replay.seating, view.seating);
        assert_eq!(storage.read_run_events(&run).await.unwrap(), committed);

        for _ in 0..2 {
            let response = request("fixture-operator").send().await.unwrap();
            assert!(response.status().is_success(), "{response:?}");
            let reply: EndRunResponse =
                connectrpc::codec::decode_proto(&response.bytes().await.unwrap()).unwrap();
            assert_eq!(reply.run_id, run.0);
        }
        let replay = seat_request(request_to_vacate).send().await.unwrap();
        assert!(replay.status().is_success(), "{replay:?}");
        let history = storage.read_run_events(&run).await.unwrap();
        assert_eq!(history.len(), start.sequences.len() + 3);
        assert_eq!(
            history.last().unwrap().entry.event.transition,
            RunTransition::End
        );
        server.abort();
    }
}

#[cfg(test)]
#[test]
fn seating_intent_accepts_only_the_current_seating_plan_encoding() {
    assert!(seating_intent_digest(br#"[1,[],[],[]]"#).is_err());
    let current = seating_intent_digest(br#"[2,[],[],[]]"#).unwrap();
    assert_eq!(current, seating_intent_digest(br#"[2,[],[],[]]"#).unwrap());
    assert!(seating_intent_digest(br#"[3,[],[],[]]"#).is_err());
}
