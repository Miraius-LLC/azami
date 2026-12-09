//! Connect entry points for authorized Formation write operations.

use std::{
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use axum::Router;
use azami_application::{
    RunAuthorizationError, RunCommand, RunCommandError, RunLifecycle, RunPrincipal,
};
use azami_formation::{
    Assignment, AssignmentId, MemberId, ReportId, ReportKind, RoleId, RunId, SeatBinding,
    SeatingChange,
};
use azami_protocol::azami::v1::{
    ApplySeatingPlanRequest, ApplySeatingPlanResponse, CreateAssignmentRequest,
    CreateAssignmentResponse, EndRunRequest, EndRunResponse,
    FORMATION_SERVICE_APPLY_SEATING_PLAN_SPEC, FORMATION_SERVICE_CREATE_ASSIGNMENT_SPEC,
    FORMATION_SERVICE_END_RUN_SPEC, FORMATION_SERVICE_SUBMIT_REPORT_SPEC,
    ReportKind as WireReportKind, SeatTarget, SeatingChange as WireSeatingChange,
    SubmitReportRequest, SubmitReportResponse, seating_change::Action,
};
use azami_storage::LedgerError;
use connectrpc::{ConnectError, RequestContext, Response, ServiceResult, handler::FnHandler};

use crate::{WorkerConnections, config::TokenHashes};

pub(crate) fn router(
    lifecycle: Arc<RunLifecycle>,
    workers: Arc<WorkerConnections>,
    hashes: TokenHashes,
) -> Router {
    let end = FORMATION_SERVICE_END_RUN_SPEC;
    let seat = FORMATION_SERVICE_APPLY_SEATING_PLAN_SPEC;
    let assign = FORMATION_SERVICE_CREATE_ASSIGNMENT_SPEC;
    let report = FORMATION_SERVICE_SUBMIT_REPORT_SPEC;
    let service =
        connectrpc::Router::new()
            .route(
                end.service(),
                end.method(),
                FnHandler::new({
                    let lifecycle = Arc::clone(&lifecycle);
                    move |context, request| {
                        let lifecycle = Arc::clone(&lifecycle);
                        async move { end_run(&lifecycle, hashes, context, request).await }
                    }
                }),
            )
            .route(
                assign.service(),
                assign.method(),
                FnHandler::new({
                    let lifecycle = Arc::clone(&lifecycle);
                    move |context, request| {
                        let lifecycle = Arc::clone(&lifecycle);
                        async move { create_assignment(&lifecycle, hashes, context, request).await }
                    }
                }),
            )
            .route(
                report.service(),
                report.method(),
                FnHandler::new({
                    let lifecycle = Arc::clone(&lifecycle);
                    move |context, request| {
                        let lifecycle = Arc::clone(&lifecycle);
                        async move { submit_report(&lifecycle, hashes, context, request).await }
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
                        apply_seating_plan(&lifecycle, &workers, hashes, context, request).await
                    }
                }),
            )
            .into_axum_service();
    Router::new()
        .route_service(end.procedure, service.clone())
        .route_service(assign.procedure, service.clone())
        .route_service(report.procedure, service.clone())
        .route_service(seat.procedure, service)
}

async fn create_assignment(
    lifecycle: &RunLifecycle,
    hashes: TokenHashes,
    context: RequestContext,
    request: CreateAssignmentRequest,
) -> ServiceResult<CreateAssignmentResponse> {
    let principal = principal(hashes, &context).await?;
    let run = RunId(request.run_id);
    let assignment = Assignment {
        id: AssignmentId(format!("assignment:{}", request.command_id)),
        member: MemberId(request.member_id),
        summary: request.summary,
        touching: request.editable_paths,
        acceptance: request.acceptance_criteria,
    };
    if !assignment.is_well_formed() {
        return Err(ConnectError::invalid_argument("invalid_arguments"));
    }
    let id = assignment.id.0.clone();
    lifecycle
        .assign(
            &RunCommand {
                run: &run,
                command_id: &request.command_id,
                occurred_at: now()?,
            },
            &principal,
            assignment,
        )
        .await
        .map_err(command_error)?;
    Ok(Response::new(CreateAssignmentResponse {
        assignment_id: id,
        ..Default::default()
    }))
}

async fn submit_report(
    lifecycle: &RunLifecycle,
    hashes: TokenHashes,
    context: RequestContext,
    request: SubmitReportRequest,
) -> ServiceResult<SubmitReportResponse> {
    let principal = principal(hashes, &context).await?;
    let RunPrincipal::Member { run, .. } = &principal else {
        return Err(authorization_error(RunAuthorizationError::Denied));
    };
    let kind = match request.kind.as_known() {
        Some(WireReportKind::Progress) => ReportKind::Progress,
        Some(WireReportKind::Result) => ReportKind::Result,
        _ => return Err(ConnectError::invalid_argument("Invalid report kind")),
    };
    let id = ReportId(format!("report:{}", request.command_id));
    lifecycle
        .report_with_body(
            &RunCommand {
                run,
                command_id: &request.command_id,
                occurred_at: now()?,
            },
            &principal,
            &AssignmentId(request.assignment_id),
            id.clone(),
            kind,
            &request.body,
        )
        .await
        .map_err(command_error)?;
    Ok(Response::new(SubmitReportResponse {
        report_id: id.0,
        ..Default::default()
    }))
}

async fn apply_seating_plan(
    lifecycle: &RunLifecycle,
    workers: &WorkerConnections,
    hashes: TokenHashes,
    context: RequestContext,
    request: ApplySeatingPlanRequest,
) -> ServiceResult<ApplySeatingPlanResponse> {
    let principal = principal(hashes, &context).await?;
    let run = RunId(request.run_id);
    let revision = request
        .seating_plan_revision
        .split(',')
        .map(str::parse)
        .collect::<Result<Vec<usize>, _>>()
        .map_err(|_| ConnectError::invalid_argument("Invalid seating plan revision"))?;
    let plan = seating_changes(request.changes)?;
    lifecycle
        .seat(
            &RunCommand {
                run: &run,
                command_id: &request.command_id,
                occurred_at: now()?,
            },
            &principal,
            &revision,
            &plan.changes,
            |binding| {
                workers
                    .current_binding_revision(binding)
                    .is_some_and(|current| {
                        let token = current.opaque_token();
                        plan.targets
                            .iter()
                            .any(|(confirmed, expected)| confirmed == binding && expected == &token)
                    })
            },
        )
        .await
        .map_err(command_error)?;
    Ok(Response::new(ApplySeatingPlanResponse {
        run_id: run.0,
        ..Default::default()
    }))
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
                    assignments: entry.assignment_ids.into_iter().map(AssignmentId).collect(),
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
    hashes: TokenHashes,
    context: RequestContext,
    request: EndRunRequest,
) -> ServiceResult<EndRunResponse> {
    let principal = principal(hashes, &context).await?;
    let run = RunId(request.run_id);
    lifecycle
        .end(
            &RunCommand {
                run: &run,
                command_id: &request.command_id,
                occurred_at: now()?,
            },
            &principal,
        )
        .await
        .map_err(command_error)?;
    Ok(Response::new(EndRunResponse {
        run_id: run.0,
        ..Default::default()
    }))
}

async fn principal(
    hashes: TokenHashes,
    context: &RequestContext,
) -> Result<azami_application::RunPrincipal, ConnectError> {
    crate::authenticated_principal(hashes, context.headers(), context.extensions())
        .await
        .map_err(|status| {
            if status == axum::http::StatusCode::SERVICE_UNAVAILABLE {
                ConnectError::unavailable("Member authorization state unavailable")
            } else {
                ConnectError::unauthenticated("Caller credential rejected")
            }
        })
}

fn now() -> Result<i64, ConnectError> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|duration| i64::try_from(duration.as_millis()).ok())
        .ok_or_else(|| ConnectError::internal("The server clock is unavailable"))
}

fn authorization_error(error: RunAuthorizationError) -> ConnectError {
    match error {
        RunAuthorizationError::Denied => {
            ConnectError::permission_denied("The caller cannot perform this Run operation")
        }
        RunAuthorizationError::RunEnded => ledger_error(LedgerError::RunEnded),
    }
}

fn command_error(error: RunCommandError) -> ConnectError {
    match error {
        RunCommandError::Authorization(error) => authorization_error(error),
        RunCommandError::MissingRun => ConnectError::not_found("The Run does not exist"),
        RunCommandError::Ledger(error) => ledger_error(error),
        _ => ConnectError::internal("The Run operation could not be recorded"),
    }
}

pub(crate) fn seating_revision_token(revision: &[usize]) -> String {
    revision
        .iter()
        .map(usize::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

fn ledger_error(error: LedgerError) -> ConnectError {
    match error {
        LedgerError::InvalidCommand
        | LedgerError::ReportBodyTooLarge
        | LedgerError::ContainsSecret => ConnectError::invalid_argument(error.code()),
        LedgerError::InvalidSeatingPlan(_) if error.code() == "invalid_arguments" => {
            ConnectError::invalid_argument(error.code())
        }
        LedgerError::InvalidSeatingPlan(_) => ConnectError::failed_precondition(error.code()),
        LedgerError::RunActorRequired => ConnectError::permission_denied(error.code()),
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
        LedgerError::CommandConflict
        | LedgerError::RunEnded
        | LedgerError::RunHasOpenAssignments
        | LedgerError::EventKindUnavailable
        | LedgerError::SeatBindingChanged
        | LedgerError::TargetSessionIneligible => ConnectError::failed_precondition(error.code()),
        _ => ConnectError::internal("The Run operation could not be recorded"),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use axum::http::StatusCode;
    use azami_application::{InitialSeating, SeatingCommand};
    use azami_formation::{
        FormationDefinition, MemberId, RoleId, RunEvent, RunStart, RunTransition, SeatBinding,
        SeatingActor, SeatingChange,
    };
    use azami_protocol::azami::v1::{SeatAdd, SeatVacate};
    use azami_storage::{LedgerActor, MigrationMode, NewLedgerEvent, Storage};
    use sha2::{Digest as _, Sha256};

    use super::*;

    pub(crate) async fn assert_assignment_and_report_rpcs(
        storage: &Storage,
        http: &reqwest::Client,
        origin: &str,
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
            run_id: "run".into(),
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
        assert_eq!(assigned.assignment_id, already_assigned.assignment_id);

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

        let run_id = RunId("run".into());
        let events = storage.read_run_events(&run_id).await.unwrap();
        let assignments = events
            .iter()
            .filter(|row| {
                matches!(
                    row.entry.event.transition,
                    RunTransition::IssueAssignment { .. }
                )
            })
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
        assert_eq!(assignments.len(), 1);
        assert_eq!(reports.len(), 1);
        assert_eq!(
            assignments[0].entry.actor.member,
            Some(MemberId("member".into()))
        );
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

        // Settle the fixture Assignment before exercising Run end below.
        let coordinator = MemberId("member".into());
        storage
            .append_run_command(&[NewLedgerEvent {
                event_id: "close-assignment-fixture".into(),
                occurred_at: 2,
                source_at: None,
                actor: LedgerActor {
                    member: Some(coordinator.clone()),
                    role: Some(RoleId("coordinator".into())),
                    session_id: Some("session".into()),
                },
                node_id: Some("node".into()),
                command_id: Some("close-assignment-fixture".into()),
                causation_id: None,
                event: RunEvent {
                    run: run_id,
                    transition: RunTransition::CloseAssignment {
                        by: coordinator,
                        assignment: AssignmentId(assigned.assignment_id),
                    },
                },
            }])
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn run_rpcs_validate_seating_and_record_one_end_for_the_operator() {
        let storage = Arc::new(Storage::connect("sqlite://:memory:").await.unwrap());
        storage.migrate(MigrationMode::Explicit).await.unwrap();
        let _reader = storage.register_ledger_reader().await.unwrap().unwrap();
        let lifecycle = Arc::new(RunLifecycle::new(Arc::clone(&storage)));
        let run = RunId("run-fixture".into());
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
                        definition: FormationDefinition::from_toml(
                            "version = 1\nid = 'team'\ncoordinator = 'coordinator'\n[[roles]]\nid = 'coordinator'\n[[roles]]\nid = 'reviewer'\n[[roles]]\nid = 'tester'\n",
                        )
                        .unwrap(),
                        definition_digest: "fixture-digest".into(),
                        azami_version: "0.0.2".into(),
                        policy_version: "1".into(),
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
        let hashes = TokenHashes {
            client: Some(Sha256::digest("fixture-operator").into()),
            worker: Some(Sha256::digest("fixture-worker").into()),
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let connections = Arc::new(WorkerConnections::new(std::time::Duration::from_secs(5)));
        let server = tokio::spawn(async move {
            axum::serve(listener, router(lifecycle, connections, hashes))
                .await
                .unwrap()
        });
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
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
            reqwest::StatusCode::FORBIDDEN
        );
        assert_eq!(
            storage.read_run_events(&run).await.unwrap().len(),
            start.sequences.len()
        );

        let seat_request = |request: ApplySeatingPlanRequest| {
            http.post(format!(
                "{origin}{}",
                FORMATION_SERVICE_APPLY_SEATING_PLAN_SPEC.procedure
            ))
            .bearer_auth("fixture-operator")
            .header("content-type", "application/proto")
            .header("connect-protocol-version", "1")
            .body(connectrpc::codec::encode_proto(&request).unwrap())
        };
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
        let response = seat_request(ApplySeatingPlanRequest {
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
        })
        .send()
        .await
        .unwrap();
        assert_eq!(response.status(), reqwest::StatusCode::BAD_REQUEST);
        assert!(
            response
                .text()
                .await
                .unwrap()
                .contains("target_session_ineligible")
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
