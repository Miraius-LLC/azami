//! Connect routes for authorized Formation read projections.

use std::sync::Arc;

use axum::Router;
use azami_application::{
    LoadRunError, ReadRunError, RunAuthorizationError, RunLifecycle, RunPrincipal,
};
use azami_formation::{AssignmentId, MemberId, RunId};
use azami_protocol::azami::v1::{
    AssignmentReport, DeliveryDeferralNotice, DeliveryDeferralReason, DeliveryPendingNotice,
    FORMATION_SERVICE_SERVICE_NAME, InboxEntry, InboxEntryKind, ListAssignmentReportsRequest,
    ListAssignmentReportsResponse, ReadInboxRequest, ReadInboxResponse, ReadRunStatusRequest,
    ReadRunStatusResponse, ReportKind,
};
use azami_storage::LedgerError;
use connectrpc::{ConnectError, RequestContext, Response, ServiceResult, handler_fn};

/// Registers only the three read routes. The parent server provides the
/// authenticated Run principal through the request extensions.
pub fn router(lifecycle: Arc<RunLifecycle>) -> Router {
    let status = Arc::clone(&lifecycle);
    let inbox = Arc::clone(&lifecycle);
    let service = connectrpc::Router::new()
        .route(
            FORMATION_SERVICE_SERVICE_NAME,
            "ReadRunStatus",
            handler_fn(move |ctx, request| read_status(Arc::clone(&status), ctx, request)),
        )
        .route(
            FORMATION_SERVICE_SERVICE_NAME,
            "ReadInbox",
            handler_fn(move |ctx, request| read_inbox(Arc::clone(&inbox), ctx, request)),
        )
        .route(
            FORMATION_SERVICE_SERVICE_NAME,
            "ListAssignmentReports",
            handler_fn(move |ctx, request| list_reports(Arc::clone(&lifecycle), ctx, request)),
        )
        .into_axum_service();
    Router::new()
        .route_service("/azami.v1.FormationService/ReadRunStatus", service.clone())
        .route_service("/azami.v1.FormationService/ReadInbox", service.clone())
        .route_service("/azami.v1.FormationService/ListAssignmentReports", service)
}

fn principal(ctx: &RequestContext) -> Result<&RunPrincipal, ConnectError> {
    ctx.extensions()
        .get::<RunPrincipal>()
        .ok_or_else(|| ConnectError::unauthenticated("Formation credential required"))
}

fn run_id(value: String) -> Result<RunId, ConnectError> {
    if value.trim().is_empty() {
        return Err(ConnectError::invalid_argument("Run ID is required"));
    }
    Ok(RunId(value))
}

fn sequence(value: i64) -> Result<u64, ConnectError> {
    u64::try_from(value).map_err(|_| ConnectError::internal("Invalid ledger sequence"))
}

fn read_error(error: ReadRunError) -> ConnectError {
    match error {
        ReadRunError::NotFound => ConnectError::not_found("Run not found"),
        ReadRunError::InvalidCursor => ConnectError::invalid_argument("Invalid ledger cursor"),
        ReadRunError::Load(LoadRunError::Authorization(RunAuthorizationError::Denied)) => {
            ConnectError::permission_denied("Formation read is not authorized")
        }
        ReadRunError::Load(LoadRunError::Authorization(RunAuthorizationError::RunEnded)) => {
            ConnectError::failed_precondition(LedgerError::RunEnded.code())
        }
        ReadRunError::Load(_) => ConnectError::internal("Could not read the Run ledger"),
    }
}

async fn read_status(
    lifecycle: Arc<RunLifecycle>,
    ctx: RequestContext,
    request: ReadRunStatusRequest,
) -> ServiceResult<ReadRunStatusResponse> {
    let principal = principal(&ctx)?;
    let id = run_id(request.run_id)?;
    let status = lifecycle
        .read_status(principal, &id)
        .await
        .map_err(read_error)?;
    Response::ok(ReadRunStatusResponse {
        run_id: status.run.0,
        formation_id: status.formation_id,
        ended: status.ended,
        seated_roles: status.seated_roles as u64,
        open_assignments: status.open_assignments as u64,
        ledger_sequence: sequence(status.ledger_sequence)?,
        pending_deliveries: status.pending_deliveries as u64,
        latest_pending_delivery: status.latest_pending_delivery.map(wire_pending).into(),
        deferred_deliveries: status.deferred_deliveries as u64,
        latest_delivery_deferral: status.latest_delivery_deferral.map(wire_deferral).into(),
        ..ReadRunStatusResponse::default()
    })
}

fn wire_pending(notice: azami_application::DeliveryPendingNotice) -> DeliveryPendingNotice {
    DeliveryPendingNotice {
        delivery_id: notice.delivery.0,
        assignment_id: notice.assignment.0,
        ..Default::default()
    }
}

fn wire_deferral(notice: azami_application::DeliveryDeferralNotice) -> DeliveryDeferralNotice {
    use azami_formation::DeliveryDeferralReason as Reason;
    let reason = match notice.reason {
        Reason::WorkerUnavailable => DeliveryDeferralReason::WorkerUnavailable,
        Reason::ObservationUnavailable => DeliveryDeferralReason::ObservationUnavailable,
        Reason::BindingChanged => DeliveryDeferralReason::BindingChanged,
        Reason::NoEligibleNativeRoute => DeliveryDeferralReason::NoEligibleNativeRoute,
    };
    DeliveryDeferralNotice {
        delivery_id: notice.delivery.0,
        assignment_id: notice.assignment.0,
        reason: reason.into(),
        ..Default::default()
    }
}

async fn read_inbox(
    lifecycle: Arc<RunLifecycle>,
    ctx: RequestContext,
    request: ReadInboxRequest,
) -> ServiceResult<ReadInboxResponse> {
    let principal = principal(&ctx)?;
    let id = run_id(request.run_id)?;
    let after = i64::try_from(request.after_sequence)
        .map_err(|_| ConnectError::invalid_argument("Invalid ledger cursor"))?;
    let page = lifecycle
        .read_inbox(principal, &id, &MemberId(request.member_id), after)
        .await
        .map_err(read_error)?;
    let entries = page
        .entries
        .into_iter()
        .map(|entry| {
            let kind = match entry.kind {
                azami_application::InboxKind::AssignmentIssued => InboxEntryKind::AssignmentIssued,
                azami_application::InboxKind::AssignmentHandedOver => {
                    InboxEntryKind::AssignmentHandedOver
                }
                azami_application::InboxKind::DeliveryDeferred => InboxEntryKind::DeliveryDeferred,
                azami_application::InboxKind::DeliveryPending => InboxEntryKind::DeliveryPending,
            };
            Ok(InboxEntry {
                sequence: sequence(entry.sequence)?,
                assignment_id: entry.assignment.0,
                kind: kind.into(),
                command_id: entry.command_id,
                summary: entry.summary,
                touching: entry.touching,
                acceptance: entry.acceptance,
                delivery_deferral: entry.delivery_deferral.map(wire_deferral).into(),
                pending_delivery: entry.pending_delivery.map(wire_pending).into(),
                // The Run projection can establish committed work without a Receipt.
                ..InboxEntry::default()
            })
        })
        .collect::<Result<Vec<_>, ConnectError>>()?;
    Response::ok(ReadInboxResponse {
        entries,
        next_after: page.next_after.map(sequence).transpose()?,
        ..ReadInboxResponse::default()
    })
}

async fn list_reports(
    lifecycle: Arc<RunLifecycle>,
    ctx: RequestContext,
    request: ListAssignmentReportsRequest,
) -> ServiceResult<ListAssignmentReportsResponse> {
    let principal = principal(&ctx)?;
    let id = run_id(request.run_id)?;
    let assignment = AssignmentId(request.assignment_id);
    let after = if request.page_token.is_empty() {
        0
    } else {
        request
            .page_token
            .parse()
            .map_err(|_| ConnectError::invalid_argument("Invalid report page token"))?
    };
    let page = lifecycle
        .read_assignment_reports(principal, &id, &assignment, after)
        .await
        .map_err(read_error)?;
    let limit = if request.page_size == 0 {
        page.entries.len()
    } else {
        request.page_size as usize
    };
    let has_more = page.next_after.is_some() || page.entries.len() > limit;
    let reports = page
        .entries
        .into_iter()
        .take(limit)
        .map(|entry| {
            let kind = match entry.report.kind {
                azami_formation::ReportKind::Progress => ReportKind::Progress,
                azami_formation::ReportKind::Result => ReportKind::Result,
            };
            let mut report = AssignmentReport {
                report_id: entry.report.id.0,
                assignment_id: assignment.0.clone(),
                member_id: entry.report.by.0,
                kind: kind.into(),
                body: entry.body,
                sequence: sequence(entry.sequence)?,
                ..AssignmentReport::default()
            };
            let timestamp = report.occurred_at.get_or_insert_default();
            timestamp.seconds = entry.occurred_at.div_euclid(1_000);
            timestamp.nanos = i32::try_from(entry.occurred_at.rem_euclid(1_000) * 1_000_000)
                .expect("milliseconds within one second fit in nanos");
            Ok(report)
        })
        .collect::<Result<Vec<_>, ConnectError>>()?;
    let next_page_token = if has_more {
        reports
            .last()
            .map(|report| report.sequence.to_string())
            .unwrap_or_default()
    } else {
        String::new()
    };
    Response::ok(ListAssignmentReportsResponse {
        reports,
        next_page_token,
        ..ListAssignmentReportsResponse::default()
    })
}
