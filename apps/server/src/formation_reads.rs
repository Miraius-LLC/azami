//! Connect routes for authorized Formation read projections.

use std::sync::Arc;

use axum::Router;
use azami_application::{
    DeliveryReadReceipt, LoadRunError, ReadRunError, RunAuthorizationError, RunLifecycle,
    RunPrincipal,
};
use azami_formation::{DeliveryReceiptSource, DeliveryReceiptStage, MemberId, RunId, TaskId};
use azami_protocol::azami::v1::{
    AssignmentReport, DeliveryAbandonmentNotice, DeliveryAbandonmentReason, DeliveryDeferralNotice,
    DeliveryDeferralReason, DeliveryPendingNotice, DeliveryReceipt, FORMATION_SERVICE_SERVICE_NAME,
    InboxEntry, InboxEntryKind, ListAssignmentReportsRequest, ListAssignmentReportsResponse,
    ReadInboxRequest, ReadInboxResponse, ReadRunStatusRequest, ReadRunStatusResponse,
    ReceiptSource, ReceiptStage, ReportKind,
};
use azami_storage::LedgerError;
use connectrpc::{ConnectError, RequestContext, Response, ServiceResult, handler_fn};

/// Registers the Formation read routes. The parent server provides the
/// authenticated Run principal through the request extensions.
pub fn router(lifecycle: Arc<RunLifecycle>) -> Router {
    router_with_connections(
        lifecycle,
        Arc::new(crate::workers::WorkerConnections::new(
            std::time::Duration::from_secs(30),
        )),
    )
}

pub(crate) fn router_with_connections(
    lifecycle: Arc<RunLifecycle>,
    connections: Arc<crate::workers::WorkerConnections>,
) -> Router {
    let status_connections = Arc::clone(&connections);
    let directory = Arc::clone(&lifecycle);
    let status = Arc::clone(&lifecycle);
    let inbox = Arc::clone(&lifecycle);
    let service = connectrpc::Router::new()
        .route(
            FORMATION_SERVICE_SERVICE_NAME,
            "ListActiveTeams",
            handler_fn(move |ctx, request| list_active_teams(Arc::clone(&directory), ctx, request)),
        )
        .route(
            FORMATION_SERVICE_SERVICE_NAME,
            "ReadRunStatus",
            handler_fn(move |ctx, request| {
                read_status(
                    Arc::clone(&status),
                    Arc::clone(&status_connections),
                    ctx,
                    request,
                )
            }),
        )
        .route(
            FORMATION_SERVICE_SERVICE_NAME,
            "ReadInbox",
            handler_fn(move |ctx, request| {
                read_inbox(Arc::clone(&inbox), Arc::clone(&connections), ctx, request)
            }),
        )
        .route(
            FORMATION_SERVICE_SERVICE_NAME,
            "ListAssignmentReports",
            handler_fn(move |ctx, request| list_reports(Arc::clone(&lifecycle), ctx, request)),
        )
        .into_axum_service();
    Router::new()
        .route_service(
            "/azami.v1.FormationService/ListActiveTeams",
            service.clone(),
        )
        .route_service("/azami.v1.FormationService/ReadRunStatus", service.clone())
        .route_service("/azami.v1.FormationService/ReadInbox", service.clone())
        .route_service("/azami.v1.FormationService/ListAssignmentReports", service)
}

#[derive(Clone)]
pub(crate) struct EndedMember;

fn principal_from_request_extensions(ctx: &RequestContext) -> Result<&RunPrincipal, ConnectError> {
    if ctx.extensions().get::<EndedMember>().is_some() {
        return Err(crate::workers::MemberAuthFailure::RunEnded.rpc_error());
    }
    ctx.extensions()
        .get::<RunPrincipal>()
        .ok_or_else(|| ConnectError::unauthenticated("Formation credential required"))
}

fn run_id(value: String) -> Result<RunId, ConnectError> {
    if value.trim().is_empty() {
        return Err(ConnectError::invalid_argument("Team ID is required"));
    }
    Ok(RunId(value))
}

fn sequence(value: i64) -> Result<u64, ConnectError> {
    u64::try_from(value).map_err(|_| ConnectError::internal("Invalid ledger sequence"))
}

pub(crate) fn ledger_read_diagnostic(error: &LoadRunError) -> Option<ConnectError> {
    match error {
        LoadRunError::Ledger(LedgerError::Read) => Some(ConnectError::internal("ledger_read")),
        LoadRunError::InvalidHistory(_)
        | LoadRunError::Ledger(
            LedgerError::InvalidEvent | LedgerError::UnsupportedSchemaVersion(_),
        ) => Some(ConnectError::internal("ledger_history_unreadable")),
        _ => None,
    }
}

pub(super) fn read_error(error: ReadRunError) -> ConnectError {
    match error {
        ReadRunError::NotFound => ConnectError::not_found("Team not found"),
        ReadRunError::InvalidCursor => ConnectError::invalid_argument("Invalid ledger cursor"),
        ReadRunError::Load(LoadRunError::Authorization(RunAuthorizationError::Denied)) => {
            ConnectError::permission_denied("Formation read is not authorized")
        }
        ReadRunError::Load(LoadRunError::Authorization(RunAuthorizationError::RunEnded)) => {
            ConnectError::failed_precondition(LedgerError::RunEnded.code())
        }
        ReadRunError::Load(LoadRunError::Ledger(LedgerError::WorkerCredentialRejected)) => {
            ConnectError::unauthenticated("Worker credential rejected")
        }
        ReadRunError::Load(LoadRunError::Ledger(LedgerError::SeatBindingChanged)) => {
            ConnectError::permission_denied("Member binding is no longer current")
        }
        ReadRunError::Load(LoadRunError::Ledger(
            error @ LedgerError::FormationPreparationRejected,
        )) => ConnectError::permission_denied(error.code()),
        ReadRunError::Load(LoadRunError::Ledger(LedgerError::MemberObservationUnavailable)) => {
            ConnectError::unavailable(azami_protocol::MEMBER_OBSERVATION_UNAVAILABLE)
        }
        ReadRunError::Load(error) => ledger_read_diagnostic(&error)
            .unwrap_or_else(|| ConnectError::internal("Could not read the Team ledger")),
    }
}

async fn read_status(
    lifecycle: Arc<RunLifecycle>,
    connections: Arc<crate::workers::WorkerConnections>,
    ctx: RequestContext,
    request: ReadRunStatusRequest,
) -> ServiceResult<ReadRunStatusResponse> {
    let principal = principal_from_request_extensions(&ctx)?;
    let mut response =
        read_status_with_entry(&lifecycle, &connections, principal, request, None).await?;
    crate::member_status::add_worker_display_names(
        &lifecycle,
        std::slice::from_mut(&mut response.body),
    )
    .await;
    Ok(response)
}

pub(super) async fn read_status_with_entry(
    lifecycle: &RunLifecycle,
    connections: &crate::workers::WorkerConnections,
    principal: &RunPrincipal,
    request: ReadRunStatusRequest,
    entry: Option<azami_storage::MemberReadScope<'_>>,
) -> ServiceResult<ReadRunStatusResponse> {
    if request.message_recipients_only {
        if request.team_name.is_some() {
            return Err(ConnectError::invalid_argument("invalid_arguments"));
        }
        let id = run_id(request.run_id)?;
        let seats = lifecycle
            .read_message_recipients(principal, &id, entry)
            .await
            .map_err(read_error)?;
        let member_ids = seats
            .iter()
            .map(|(member, _, _)| member.0.clone())
            .collect();
        let recipients = seats
            .into_iter()
            .map(|(member, role, binding)| {
                let observed = connections.member_observation(Some(&binding), false);
                azami_protocol::azami::v1::MessageRecipient {
                    member_id: member.0,
                    role_id: role.0,
                    window_label: observed.label.filter(|_| observed.continuity == "current"),
                    ..Default::default()
                }
            })
            .collect();
        return Response::ok(ReadRunStatusResponse {
            run_id: id.0,
            message_recipients: Some(azami_protocol::azami::v1::MessageRecipients {
                member_ids,
                recipients,
                ..Default::default()
            })
            .into(),
            ..Default::default()
        });
    }
    let status = if let Some(name) = request.team_name {
        if !request.run_id.is_empty() || entry.is_some() {
            return Err(ConnectError::invalid_argument("invalid_arguments"));
        }
        azami_formation::TeamName::parse(&name)
            .map_err(|_| ConnectError::invalid_argument("invalid_arguments"))?;
        Err(ReadRunError::Load(LoadRunError::Authorization(
            RunAuthorizationError::Denied,
        )))
    } else {
        let id = run_id(request.run_id)?;
        lifecycle
            .read_status_with_entry(principal, &id, entry)
            .await
    }
    .map_err(read_error)?;
    let member_overview = crate::member_status::wire_overview(
        status.member_overview,
        Some(connections),
        status.ended,
    )?;
    let recovery: Vec<_> = status
        .delivery_recovery
        .into_iter()
        .map(|summary| wire_recovery(summary, connections))
        .collect();
    let count = |state: &str| recovery.iter().filter(|item| item.state == state).count() as u64;
    let waiting = count("waiting") + count("confirming_input");
    let (blocked, uncertain) = (count("blocked"), count("uncertain"));
    let (recovery, more) = status_recovery_page(recovery, &member_overview);
    Response::ok(ReadRunStatusResponse {
        member_overview: Some(member_overview).into(),
        window_loss_notices: status
            .window_notices
            .into_iter()
            .map(|notice| azami_protocol::azami::v1::WindowLossNotice {
                notice_id: notice.notice_id,
                state: notice.state,
                observed_ms: notice.observed_ms,
                member_id: notice.member_id,
                task_count: notice.task_count,
                task_ids: notice.task_ids,
                ..Default::default()
            })
            .collect(),
        cancellation_notices: status
            .cancellation_notices
            .into_iter()
            .map(wire_cancellation_notice)
            .collect(),
        waiting_recoveries: waiting,
        blocked_recoveries: blocked,
        uncertain_recoveries: uncertain,
        recovery_details_in_inbox: more,
        delivery_recovery: recovery,
        run_id: status.run.0,
        team_name: status.team_name,
        communication_tag: status.communication_tag,
        close_ready: status.close_ready,
        closure_seating_revision: status.closure_seating_revision,
        close_unresolved_input: status.close_unresolved_input,
        formation_id: status.formation_id,
        ended: status.ended,
        seated_roles: status.seated_roles as u64,
        added_role_ids: status.added_role_ids,
        vacant_role_ids: status.vacant_role_ids,
        open_assignments: status.open_tasks as u64,
        ledger_sequence: sequence(status.ledger_sequence)?,
        pending_deliveries: status.pending_deliveries as u64,
        latest_pending_delivery: status.latest_pending_delivery.map(wire_pending).into(),
        deferred_deliveries: status.deferred_deliveries as u64,
        latest_delivery_deferral: status.latest_delivery_deferral.map(wire_deferral).into(),
        abandoned_deliveries: status.abandoned_deliveries as u64,
        latest_delivery_abandonment: status
            .latest_delivery_abandonment
            .map(wire_abandonment)
            .into(),
        canceled_assignments: status.canceled_tasks as u64,
        latest_assignment_cancellation: status
            .latest_task_cancellation
            .map(wire_cancellation)
            .into(),
        delivery_receipts: status
            .delivery_receipts
            .into_iter()
            .map(wire_receipt)
            .collect(),
        ..ReadRunStatusResponse::default()
    })
}

fn status_recovery_page(
    mut recovery: Vec<azami_protocol::azami::v1::DeliveryRecoverySummary>,
    overview: &azami_protocol::azami::v1::RunMemberOverview,
) -> (
    Vec<azami_protocol::azami::v1::DeliveryRecoverySummary>,
    bool,
) {
    let open: std::collections::HashSet<_> = overview
        .members
        .iter()
        .flat_map(|member| &member.open_tasks)
        .map(|task| task.task_id.as_str())
        .collect();
    recovery.sort_by_key(|row| match row.state.as_str() {
        "recovered" => true,
        "stopped" => !open.contains(row.task_id.as_str()),
        _ => false,
    });
    let more = recovery.len() > 50;
    recovery.truncate(50);
    (recovery, more)
}

fn wire_receipt(evidence: DeliveryReadReceipt) -> DeliveryReceipt {
    let receipt = evidence.receipt;
    let stage = match receipt.stage {
        DeliveryReceiptStage::Received => ReceiptStage::Received,
        DeliveryReceiptStage::TurnStarted => ReceiptStage::TurnStarted,
    };
    let source = match receipt.source {
        DeliveryReceiptSource::Worker => ReceiptSource::Worker,
        DeliveryReceiptSource::AgentHook => ReceiptSource::AgentHook,
        DeliveryReceiptSource::OwnedProvider => ReceiptSource::OwnedProvider,
    };
    let mut wire = DeliveryReceipt {
        delivery_id: evidence.delivery.0,
        stage: stage.into(),
        source: source.into(),
        event_id: receipt.event_id,
        after_run_end: receipt.after_run_end,
        ..DeliveryReceipt::default()
    };
    let recorded = wire.occurred_at.get_or_insert_default();
    (recorded.seconds, recorded.nanos) = timestamp_parts(receipt.occurred_at);
    if let Some(source_at) = receipt.source_at {
        let observed = wire.source_at.get_or_insert_default();
        (observed.seconds, observed.nanos) = timestamp_parts(source_at);
    }
    wire
}

fn timestamp_parts(millis: i64) -> (i64, i32) {
    (
        millis.div_euclid(1_000),
        i32::try_from(millis.rem_euclid(1_000) * 1_000_000)
            .expect("milliseconds within one second fit in nanos"),
    )
}

fn wire_pending(notice: azami_application::DeliveryPendingNotice) -> DeliveryPendingNotice {
    DeliveryPendingNotice {
        delivery_id: notice.delivery.0,
        assignment_id: notice.task.0,
        ..Default::default()
    }
}

fn wire_abandonment(
    notice: azami_application::DeliveryAbandonmentNotice,
) -> DeliveryAbandonmentNotice {
    DeliveryAbandonmentNotice {
        delivery_id: notice.delivery.0,
        assignment_id: notice.task.0,
        reason: match notice.source {
            azami_application::DeliveryAbandonmentSource::Unspecified => {
                DeliveryAbandonmentReason::Unspecified
            }
            azami_application::DeliveryAbandonmentSource::Operator => {
                DeliveryAbandonmentReason::OperatorReportedUnknownOutcome
            }
            azami_application::DeliveryAbandonmentSource::Coordinator => {
                DeliveryAbandonmentReason::CoordinatorReportedUnknownOutcome
            }
        }
        .into(),
        detail: notice.detail,
        ..Default::default()
    }
}

fn wire_waiting_detail(
    reason: azami_formation::DeliveryDeferralReason,
) -> azami_protocol::azami::v1::DeliveryWaitingDetail {
    use azami_formation::DeliveryDeferralReason as Reason;
    use azami_protocol::azami::v1::DeliveryWaitingDetail as Detail;
    match reason {
        Reason::WorkerOffline => Detail::WorkerOffline,
        Reason::WorkerMaintenance => Detail::WorkerMaintenance,
        Reason::WorkerIncompatible => Detail::WorkerIncompatible,
        Reason::NativeExecutableMissing => Detail::NativeExecutableMissing,
        Reason::NativeAgentUnsupported => Detail::NativeAgentUnsupported,
        Reason::NativeSocketMissing => Detail::NativeSocketMissing,
        Reason::CodexThreadMissing => Detail::CodexThreadMissing,
        _ => Detail::Unspecified,
    }
}

pub(crate) fn wire_deferral_reason(
    reason: azami_formation::DeliveryDeferralReason,
) -> DeliveryDeferralReason {
    use azami_formation::DeliveryDeferralReason as Reason;
    match reason {
        Reason::WorkerUnavailable
        | Reason::WorkerOffline
        | Reason::WorkerMaintenance
        | Reason::WorkerIncompatible => DeliveryDeferralReason::WorkerUnavailable,
        Reason::ObservationUnavailable => DeliveryDeferralReason::ObservationUnavailable,
        Reason::BindingChanged => DeliveryDeferralReason::BindingChanged,
        Reason::AwaitingFirstTurn => DeliveryDeferralReason::AwaitingFirstTurn,
        Reason::NoEligibleNativeRoute
        | Reason::NativeExecutableMissing
        | Reason::NativeAgentUnsupported
        | Reason::NativeSocketMissing
        | Reason::CodexThreadMissing => DeliveryDeferralReason::NoEligibleNativeRoute,
        Reason::WorkerAtCapacity | Reason::WorkerQueueFull => {
            DeliveryDeferralReason::WorkerAtCapacity
        }
        Reason::PayloadTooLarge => DeliveryDeferralReason::PayloadTooLarge,
        Reason::WorkerCancellationUnsupported => {
            DeliveryDeferralReason::WorkerCancellationUnsupported
        }
    }
}

fn wire_deferral(notice: azami_application::DeliveryDeferralNotice) -> DeliveryDeferralNotice {
    let non_submission = notice.non_submission.map(|details| {
        use azami_formation::{
            DeliveryNativeRoute as Route, DeliveryNonSubmissionReason as Reason,
        };
        use azami_protocol::azami::v1::{
            DeliveryNativeRoute, DeliveryNonSubmission, DeliveryNonSubmissionReason,
        };
        let route = match details.route {
            Route::SessionQueue => DeliveryNativeRoute::SessionQueue,
            Route::SessionSocket => DeliveryNativeRoute::SessionSocket,
            Route::Owned => DeliveryNativeRoute::OwnedCodex,
        };
        let reason = match details.reason {
            Reason::DeadlineExpired => DeliveryNonSubmissionReason::DeadlineExpired,
            Reason::SessionMismatch => DeliveryNonSubmissionReason::SessionMismatch,
            Reason::RejectedBeforeInput => DeliveryNonSubmissionReason::RejectedBeforeInput,
            Reason::Unavailable => DeliveryNonSubmissionReason::Unavailable,
            Reason::NoticeExpired => DeliveryNonSubmissionReason::NoticeExpired,
        };
        DeliveryNonSubmission {
            route: route.into(),
            reason: reason.into(),
            ..Default::default()
        }
    });
    DeliveryDeferralNotice {
        delivery_id: notice.delivery.0,
        assignment_id: notice.task.0,
        reason: wire_deferral_reason(notice.reason).into(),
        non_submission: non_submission.into(),
        waiting_detail: wire_waiting_detail(notice.reason).into(),
        ..Default::default()
    }
}

fn wire_cancellation(
    notice: azami_application::TaskCancellation,
) -> azami_protocol::azami::v1::AssignmentCancellation {
    azami_protocol::azami::v1::AssignmentCancellation {
        assignment_id: notice.task.0,
        reason: notice.reason,
        ..Default::default()
    }
}

async fn read_inbox(
    lifecycle: Arc<RunLifecycle>,
    connections: Arc<crate::workers::WorkerConnections>,
    ctx: RequestContext,
    request: ReadInboxRequest,
) -> ServiceResult<ReadInboxResponse> {
    let principal = principal_from_request_extensions(&ctx)?;
    read_inbox_with_entry(&lifecycle, &connections, principal, request, None).await
}

pub(super) async fn read_inbox_with_entry(
    lifecycle: &RunLifecycle,
    connections: &crate::workers::WorkerConnections,
    principal: &RunPrincipal,
    request: ReadInboxRequest,
    entry: Option<azami_storage::MemberReadScope<'_>>,
) -> ServiceResult<ReadInboxResponse> {
    let id = run_id(request.run_id)?;
    if request.after_sequence != 0 {
        return Err(ConnectError::invalid_argument("invalid_task_list_cursor"));
    }
    let mut page = lifecycle
        .read_inbox_with_entry(
            principal,
            &id,
            &MemberId(request.member_id),
            request.cursor.as_deref(),
            request.open_only,
            entry,
        )
        .await
        .map_err(|error| match error {
            ReadRunError::InvalidCursor => {
                ConnectError::invalid_argument("invalid_task_list_cursor")
            }
            error => read_error(error),
        })?;
    let entries = std::mem::take(&mut page.entries)
        .into_iter()
        .map(|entry| {
            let kind = match entry.kind {
                azami_application::InboxKind::CancellationNotice => {
                    InboxEntryKind::CancellationNotice
                }
                azami_application::InboxKind::DeliveryRecovery => InboxEntryKind::DeliveryRecovery,
                azami_application::InboxKind::TaskIssued => InboxEntryKind::AssignmentIssued,
                azami_application::InboxKind::TaskHandedOver => {
                    InboxEntryKind::AssignmentHandedOver
                }
                azami_application::InboxKind::TaskCanceled => InboxEntryKind::AssignmentCanceled,
                azami_application::InboxKind::DeliveryDeferred => InboxEntryKind::DeliveryDeferred,
                azami_application::InboxKind::DeliveryPending => InboxEntryKind::DeliveryPending,
                azami_application::InboxKind::DeliveryAbandoned => {
                    InboxEntryKind::DeliveryAbandoned
                }
            };
            let (status, assignee) = entry
                .task_details
                .map(|(status, member)| (status, member.0))
                .unwrap_or_default();
            Ok(InboxEntry {
                cancellation_notices: entry
                    .cancellation_notices
                    .into_iter()
                    .map(wire_cancellation_notice)
                    .collect(),
                delivery_recovery: entry
                    .delivery_recovery
                    .into_iter()
                    .map(|summary| wire_recovery(summary, connections))
                    .collect(),
                sequence: sequence(entry.sequence)?,
                cursor: Some(page.cursor_after(entry.sequence)),
                assignment_id: entry.task.0,
                task_status: status.into(),
                assignee_member_id: assignee,
                kind: kind.into(),
                command_id: entry.command_id,
                summary: entry.summary,
                touching: entry.touching,
                acceptance: entry.acceptance,
                delivery_deferral: entry.delivery_deferral.map(wire_deferral).into(),
                pending_delivery: entry.pending_delivery.map(wire_pending).into(),
                delivery_abandonment: entry.delivery_abandonment.map(wire_abandonment).into(),
                assignment_cancellation: entry.task_cancellation.map(wire_cancellation).into(),
                delivery_receipts: entry
                    .delivery_receipts
                    .into_iter()
                    .map(wire_receipt)
                    .collect(),
                ..InboxEntry::default()
            })
        })
        .collect::<Result<Vec<_>, ConnectError>>()?;
    Response::ok(ReadInboxResponse {
        entries,
        next_after: page.next_after.map(sequence).transpose()?,
        next_cursor: page.next_cursor(),
        scoped_cursors: true,
        ..ReadInboxResponse::default()
    })
}

async fn list_reports(
    lifecycle: Arc<RunLifecycle>,
    ctx: RequestContext,
    request: ListAssignmentReportsRequest,
) -> ServiceResult<ListAssignmentReportsResponse> {
    let principal = principal_from_request_extensions(&ctx)?;
    list_reports_with_entry(&lifecycle, principal, request, None).await
}

pub(super) async fn list_reports_with_entry(
    lifecycle: &RunLifecycle,
    principal: &RunPrincipal,
    request: ListAssignmentReportsRequest,
    entry: Option<azami_storage::MemberReadScope<'_>>,
) -> ServiceResult<ListAssignmentReportsResponse> {
    let id = run_id(request.run_id)?;
    let task = TaskId(request.assignment_id);
    let after = report_page_position(&request.page_token)?;
    if request.latest && (!request.page_token.is_empty() || request.page_size != 0) {
        return Err(ConnectError::invalid_argument(
            "invalid_task_report_page_token",
        ));
    }
    let page = if request.latest {
        lifecycle
            .read_latest_task_report(principal, &id, &task, entry)
            .await
    } else {
        lifecycle
            .read_task_reports_with_entry(
                principal,
                &id,
                &task,
                after,
                request.page_size as usize,
                entry,
            )
            .await
    }
    .map_err(|error| match error {
        ReadRunError::InvalidCursor => {
            ConnectError::invalid_argument("invalid_task_report_page_token")
        }
        error => read_error(error),
    })?;
    let mut response = report_page(task, page, request.page_size)?;
    response.latest = request.latest;
    Response::ok(response)
}

pub(super) fn report_page_position(token: &str) -> Result<i64, ConnectError> {
    if token.is_empty() {
        return Ok(0);
    }
    token
        .parse::<i64>()
        .ok()
        .filter(|position| *position >= 0)
        .ok_or_else(|| ConnectError::invalid_argument("invalid_task_report_page_token"))
}

pub(super) fn report_page(
    task: TaskId,
    page: azami_application::TaskReportPage,
    page_size: u32,
) -> Result<ListAssignmentReportsResponse, ConnectError> {
    let limit = if page_size == 0 {
        page.entries.len()
    } else {
        page_size as usize
    };
    let has_more = page.next_after.is_some() || page.entries.len() > limit;
    let reports = page
        .entries
        .into_iter()
        .take(limit)
        .map(|entry| wire_report(&task, entry))
        .collect::<Result<Vec<_>, ConnectError>>()?;
    let next_page_token = if has_more {
        reports
            .last()
            .map(|report| report.sequence.to_string())
            .unwrap_or_default()
    } else {
        String::new()
    };
    Ok(ListAssignmentReportsResponse {
        reports,
        next_page_token,
        ..ListAssignmentReportsResponse::default()
    })
}

pub(super) fn wire_report(
    task: &TaskId,
    entry: azami_application::TaskReportEntry,
) -> Result<AssignmentReport, ConnectError> {
    let kind = match entry.report.kind {
        azami_formation::ReportKind::Progress => ReportKind::Progress,
        azami_formation::ReportKind::Result => ReportKind::Result,
    };
    let mut report = AssignmentReport {
        report_id: entry.report.id.0,
        assignment_id: task.0.clone(),
        member_id: entry.report.by.0,
        kind: kind.into(),
        body: entry.body,
        sequence: sequence(entry.sequence)?,
        ..AssignmentReport::default()
    };
    let timestamp = report.occurred_at.get_or_insert_default();
    (timestamp.seconds, timestamp.nanos) = timestamp_parts(entry.occurred_at);
    Ok(report)
}

fn wire_recovery(
    mut summary: azami_formation::DeliveryRecoverySummary,
    connections: &crate::workers::WorkerConnections,
) -> azami_protocol::azami::v1::DeliveryRecoverySummary {
    if summary.state == "waiting"
        && (connections.recovery_supported(&summary.destination.node_id) == Some(false)
            || connections.recovery_is_gated(&summary.current_delivery_id))
    {
        summary.state = "blocked".into();
        summary.reason_code = "recovery_unavailable".into();
        summary.waiting_detail = None;
    } else if summary.state == "waiting"
        && summary.reason_code == "observation_unavailable"
        && connections.shared_agent_working(&summary.destination)
    {
        // The Ledger keeps one reason for both waits. Only this view tells them apart.
        summary.reason_code = "agent_working".into();
    } else if summary.state == "waiting"
        && summary.reason_code == "worker_at_capacity"
        && connections.waits_for_receiver(
            &summary.destination.node_id,
            &summary.destination.pane_id,
            true,
        )
    {
        summary.reason_code = "receiver_at_capacity".into();
    }
    azami_protocol::azami::v1::DeliveryRecoverySummary {
        next_retry_at_unix_ms: (summary.state == "waiting")
            .then(|| connections.recovery_next_retry(&summary.current_delivery_id))
            .flatten(),
        task_id: summary.task_id,
        root_delivery_id: summary.root_delivery_id,
        current_delivery_id: summary.current_delivery_id,
        attempt_count: summary.attempt_count,
        state: summary.state,
        reason_code: summary.reason_code,
        proof_kind: summary.proof_kind,
        waiting_detail: summary
            .waiting_detail
            .map(wire_waiting_detail)
            .unwrap_or_default()
            .into(),
        ..Default::default()
    }
}

#[cfg(test)]
#[test]
fn recovery_limit_keeps_unknown_input_and_open_stopped_tasks_ahead_of_history() {
    use azami_protocol::azami::v1::{
        DeliveryRecoverySummary, OpenTaskStatus, RunMemberOverview, RunMemberStatus,
    };

    let mut recovery: Vec<_> = (0..50)
        .map(|index| DeliveryRecoverySummary {
            task_id: format!("historical-{index:02}"),
            state: if index % 2 == 0 {
                "recovered"
            } else {
                "stopped"
            }
            .into(),
            ..Default::default()
        })
        .collect();
    recovery.extend([
        DeliveryRecoverySummary {
            task_id: "unknown-task".into(),
            state: "uncertain".into(),
            reason_code: "input_outcome_unknown".into(),
            ..Default::default()
        },
        DeliveryRecoverySummary {
            task_id: "open-stopped".into(),
            state: "stopped".into(),
            ..Default::default()
        },
        DeliveryRecoverySummary {
            task_id: "waiting-task".into(),
            state: "waiting".into(),
            ..Default::default()
        },
    ]);

    let overview = RunMemberOverview {
        members: vec![RunMemberStatus {
            open_tasks: vec![OpenTaskStatus {
                task_id: "open-stopped".into(),
                ..Default::default()
            }],
            ..Default::default()
        }],
        ..Default::default()
    };
    let (page, more) = status_recovery_page(recovery.clone(), &overview);
    assert!(more);
    assert_eq!(page.len(), 50);
    assert_eq!(page[..3], recovery[50..]);
    assert_eq!(page[3..], recovery[..47]);
}

#[cfg(test)]
#[test]
fn recovery_wire_retains_the_base_reason_for_older_clients() {
    use azami_formation::{DeliveryDeferralReason as DomainReason, DeliveryRecoverySummary};
    use azami_protocol::azami::v1::DeliveryWaitingDetail;

    let connections = crate::workers::WorkerConnections::new(std::time::Duration::from_secs(30));
    let summary = DeliveryRecoverySummary {
        destination: azami_formation::SeatBinding {
            node_id: "node".into(),
            pane_id: "pane".into(),
            session_id: "session".into(),
            window_id: None,
        },
        task_id: "task".into(),
        root_delivery_id: "delivery".into(),
        current_delivery_id: "delivery".into(),
        attempt_count: 1,
        state: "waiting".into(),
        reason_code: "worker_unavailable".into(),
        waiting_detail: Some(DomainReason::WorkerOffline),
        proof_kind: "before_admission".into(),
    };
    let result = wire_recovery(summary, &connections);
    assert_eq!(result.reason_code, "worker_unavailable");
    assert_eq!(
        result.waiting_detail.as_known(),
        Some(DeliveryWaitingDetail::WorkerOffline)
    );
}

pub(crate) fn wire_cancellation_notice(
    notice: azami_formation::CancellationNoticeSummary,
) -> azami_protocol::azami::v1::CancellationNotice {
    azami_protocol::azami::v1::CancellationNotice {
        task_id: notice.task_id,
        member_id: notice.member_id,
        delivery_id: notice.delivery_id,
        message_id: notice.message_id,
        state: notice.state,
        ..Default::default()
    }
}

#[derive(Debug, thiserror::Error)]
enum DirectoryInputError {
    #[error("Invalid directory page or machine selector")]
    InvalidRequest,
    #[error("Directory cursor does not match the verified contexts and filters")]
    InvalidCursor,
}

impl DirectoryInputError {
    fn rpc_error(self) -> ConnectError {
        ConnectError::invalid_argument(match self {
            Self::InvalidRequest => "invalid_arguments",
            Self::InvalidCursor => "invalid_team_directory_cursor",
        })
    }
}

#[cfg(test)]
#[test]
fn team_directory_distinguishes_an_invalid_cursor_from_an_invalid_filter() {
    let invalid_filter = DirectoryInputError::InvalidRequest.rpc_error();
    let invalid_cursor = directory_page(
        azami_application::TeamDirectory {
            context: vec![],
            entries: vec![],
        },
        &azami_protocol::azami::v1::ListActiveTeamsRequest {
            page_token: "malformed".into(),
            ..Default::default()
        },
        50,
    )
    .expect_err("reject the unrelated token");
    assert_eq!(invalid_filter.code, connectrpc::ErrorCode::InvalidArgument);
    assert_eq!(invalid_cursor.code, invalid_filter.code);
    assert_eq!(invalid_filter.message.as_deref(), Some("invalid_arguments"));
    assert_eq!(
        invalid_cursor.message.as_deref(),
        Some("invalid_team_directory_cursor")
    );
}

async fn list_active_teams(
    lifecycle: Arc<RunLifecycle>,
    ctx: RequestContext,
    request: azami_protocol::azami::v1::ListActiveTeamsRequest,
) -> ServiceResult<azami_protocol::azami::v1::ListActiveTeamsResponse> {
    let principal = principal_from_request_extensions(&ctx)?;
    let limit = team_directory_limit(&request)?;
    let directory = lifecycle
        .read_team_directory(principal, request.machine_id.as_deref())
        .await
        .map_err(|error| read_error(ReadRunError::Load(error)))?;
    Response::ok(team_directory_response(&lifecycle, directory, &request, limit).await?)
}

pub(crate) fn team_directory_limit(
    request: &azami_protocol::azami::v1::ListActiveTeamsRequest,
) -> Result<usize, ConnectError> {
    let limit = match request.page_size {
        0 => 50,
        1..=100 => request.page_size as usize,
        _ => return Err(DirectoryInputError::InvalidRequest.rpc_error()),
    };
    if request
        .machine_id
        .as_ref()
        .is_some_and(|id| id.trim().is_empty())
    {
        return Err(DirectoryInputError::InvalidRequest.rpc_error());
    }
    Ok(limit)
}

pub(crate) async fn team_directory_response(
    lifecycle: &RunLifecycle,
    directory: azami_application::TeamDirectory,
    request: &azami_protocol::azami::v1::ListActiveTeamsRequest,
    limit: usize,
) -> Result<azami_protocol::azami::v1::ListActiveTeamsResponse, ConnectError> {
    use azami_protocol::azami::v1::{ActiveTeam, ListActiveTeamsResponse};
    let (entries, next_page_token) = directory_page(directory, request, limit)?;
    let mut nodes: Vec<_> = entries
        .iter()
        .filter_map(|entry| entry.coordinator_node_id.clone())
        .collect();
    nodes.sort_unstable();
    nodes.dedup();
    let names = lifecycle
        .worker_display_names(&nodes)
        .await
        .unwrap_or_default();
    Ok(ListActiveTeamsResponse {
        teams: entries
            .into_iter()
            .map(|entry| ActiveTeam {
                team_id: entry.team_id,
                coordinator_node_name: entry
                    .coordinator_node_id
                    .as_ref()
                    .and_then(|node| names.get(node))
                    .cloned(),
                coordinator_node_id: entry.coordinator_node_id,
                team_name: entry.team_name,
                ..Default::default()
            })
            .collect(),
        next_page_token,
        ..Default::default()
    })
}

fn directory_page(
    directory: azami_application::TeamDirectory,
    request: &azami_protocol::azami::v1::ListActiveTeamsRequest,
    limit: usize,
) -> Result<(Vec<azami_application::TeamDirectoryEntry>, String), ConnectError> {
    use sha2::{Digest as _, Sha256};
    let mut digest = Sha256::new();
    for field in directory
        .context
        .iter()
        .map(String::as_str)
        .chain([request.machine_id.as_deref().unwrap_or("")])
    {
        digest.update((field.len() as u64).to_le_bytes());
        digest.update(field.as_bytes());
    }
    digest.update((limit as u64).to_le_bytes());
    let scope = hex::encode(digest.finalize());
    let invalid = || DirectoryInputError::InvalidCursor.rpc_error();
    let after = if request.page_token.is_empty() {
        String::new()
    } else {
        if request.page_token.len() > 8192 {
            return Err(invalid());
        }
        let (prefix, encoded) = request.page_token.split_once(':').ok_or_else(invalid)?;
        if prefix != scope {
            return Err(invalid());
        }
        String::from_utf8(hex::decode(encoded).map_err(|_| invalid())?).map_err(|_| invalid())?
    };
    let mut rows = directory
        .entries
        .into_iter()
        .filter(|row| row.team_id > after);
    let entries: Vec<_> = rows.by_ref().take(limit).collect();
    let token = if rows.next().is_some() {
        format!(
            "{scope}:{}",
            hex::encode(
                entries
                    .last()
                    .expect("nonzero page size")
                    .team_id
                    .as_bytes()
            )
        )
    } else {
        String::new()
    };
    Ok((entries, token))
}

#[cfg(test)]
mod directory_tests {
    use super::*;
    use azami_application::{TeamDirectory, TeamDirectoryEntry};
    use azami_protocol::azami::v1::ListActiveTeamsRequest;

    fn snapshot(context: &str) -> TeamDirectory {
        TeamDirectory {
            context: vec![context.into()],
            entries: ["a", "b", "c"]
                .into_iter()
                .map(|id| TeamDirectoryEntry {
                    team_name: None,
                    team_id: id.into(),
                    coordinator_node_id: None,
                })
                .collect(),
        }
    }

    #[test]
    fn directory_pages_bind_context_filter_and_size() {
        let mut request = ListActiveTeamsRequest {
            page_size: 2,
            ..Default::default()
        };
        let (rows, token) = directory_page(snapshot("owner-a"), &request, 2).unwrap();
        assert_eq!(rows.len(), 2);
        assert!(!token.is_empty());
        request.page_token = token;
        let (rows, last) = directory_page(snapshot("owner-a"), &request, 2).unwrap();
        assert_eq!(rows[0].team_id, "c");
        assert!(last.is_empty());
        assert!(directory_page(snapshot("owner-b"), &request, 2).is_err());
        assert!(directory_page(snapshot("owner-a"), &request, 1).is_err());
        request.machine_id = Some("different-node".into());
        assert!(directory_page(snapshot("owner-a"), &request, 2).is_err());
        request.page_token = "invalid".into();
        assert!(directory_page(snapshot("owner-a"), &request, 2).is_err());
    }
}

#[cfg(test)]
mod read_diagnostics_tests {
    use super::*;

    #[test]
    fn team_read_errors_use_public_team_terminology() {
        use connectrpc::ErrorCode;

        let missing_id = run_id(String::new()).unwrap_err();
        assert_eq!(missing_id.code, ErrorCode::InvalidArgument);
        assert_eq!(missing_id.message.as_deref(), Some("Team ID is required"));

        let missing_team = read_error(ReadRunError::NotFound);
        assert_eq!(missing_team.code, ErrorCode::NotFound);
        assert_eq!(missing_team.message.as_deref(), Some("Team not found"));
    }

    #[test]
    fn read_diagnostics_distinguish_history_io_and_verified_ended_team() {
        use connectrpc::ErrorCode;
        for (error, status, code) in [
            (
                LoadRunError::Ledger(LedgerError::Read),
                ErrorCode::Internal,
                "ledger_read",
            ),
            (
                LoadRunError::InvalidHistory(azami_formation::ReplayError::MissingStart),
                ErrorCode::Internal,
                "ledger_history_unreadable",
            ),
            (
                LoadRunError::Ledger(LedgerError::UnsupportedSchemaVersion(1234)),
                ErrorCode::Internal,
                "ledger_history_unreadable",
            ),
            (
                LoadRunError::Authorization(RunAuthorizationError::RunEnded),
                ErrorCode::FailedPrecondition,
                "run_ended",
            ),
        ] {
            let rpc = read_error(ReadRunError::Load(error));
            assert_eq!(rpc.code, status);
            assert_eq!(rpc.message.as_deref(), Some(code));
        }
        let denied = read_error(ReadRunError::Load(LoadRunError::Authorization(
            RunAuthorizationError::Denied,
        )));
        assert_eq!(denied.code, ErrorCode::PermissionDenied);
        assert_ne!(denied.message.as_deref(), Some("run_ended"));
    }
}
