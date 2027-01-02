//! Client setup and command arguments for Formation operations.

#[cfg(test)]
use crate::pane_readiness::pane_list_command;

use std::{
    hash::{BuildHasher, RandomState},
    io::{Read, Write},
    path::PathBuf,
    str::FromStr,
};

use azami_client::{
    ApplySeatingPlanRequest, AssignmentCancellation, CancelAssignmentRequest, Client, ClientError,
    CloseAssignmentRequest, CreateAssignmentRequest, CreateAssignmentResponse, Credential,
    DeliveryAbandonmentNotice, DeliveryAbandonmentReason, DeliveryDeferralNotice,
    DeliveryDeferralReason, DeliveryNativeRoute, DeliveryNonSubmissionReason,
    DeliveryPendingNotice, DeliveryReceipt, DeliveryWaitingDetail, InboxEntryKind,
    ListAssignmentReportsRequest, ListAssignmentReportsResponse, ObservationFreshness, PickerSeat,
    ReadPickerViewRequest, ReadPickerViewResponse, ReadRunStatusResponse, ReceiptSource,
    ReceiptStage, ReportKind, SeatAdd, SeatReseat, SeatTarget, SeatVacate, SeatingChange,
    StartRunRequest, SubmitReportRequest, SubmitReportResponse, TaskCompletionError,
    TaskCreateDeliveryStatus, WorkerCreateSource, start_run_id,
};
use azami_config::ResolvedSettings;

use azami_i18n::{Language, MessageValue};
use clap::{Args, Subcommand, ValueEnum};
use serde::Serialize;

use crate::{
    Failure, SuccessReport,
    catalog::cached_product_catalog,
    pane_readiness::Seating,
    quote_command_word,
    seating_target::{TargetSelectionError, observed_target, target_by_label, unseated_targets},
    write_json,
};

/// Build the shared client from a Worker exchange for the resolved server.
///
/// The executable obtains the exchange result using a Worker connection to
/// the same origin in `settings`. A missing binding requires recovery through
/// the Worker before any Run command is sent.
///
/// # Errors
///
/// Returns a Member credential failure for a missing binding, a protocol
/// failure for a different credential scope, or the shared client failure.
pub fn member_client(
    settings: &ResolvedSettings<'_>,
    exchange: Result<Option<Credential>, ClientError>,
) -> Result<Client, Failure> {
    formation_client(
        settings,
        |_| match exchange.map_err(Failure::MemberConnection)? {
            Some(credential @ Credential::Member(_)) => Ok(credential),
            None => Err(Failure::MemberConnection(
                ClientError::MemberCredentialRejected,
            )),
            Some(_) => Err(Failure::MemberConnection(ClientError::ProtocolIncompatible)),
        },
        Failure::MemberConnection,
    )
}

fn formation_client(
    settings: &ResolvedSettings<'_>,
    select_credential: impl FnOnce(&str) -> Result<Credential, Failure>,
    map_error: fn(ClientError) -> Failure,
) -> Result<Client, Failure> {
    let server = settings
        .server_url
        .as_ref()
        .ok_or(Failure::MissingFormationServerOrigin)?;
    let origin = server.value.as_str();
    let credential = select_credential(origin)?;
    Client::new(
        origin,
        settings.non_replayable_unary_deadline_ms().get(),
        credential,
    )
    .map(|client| client.with_replayable_unary_deadline(settings.unary_deadline_ms.value))
    .map_err(map_error)
}

/// End the selected Run using an already configured shared client.
///
/// The caller chooses the credential and command ID before dispatch.
/// Keep the immutable Team and command ID in Team close recovery guidance.
pub fn team_close_failure(error: ClientError, run: &str, command_id: &str) -> Failure {
    Failure::RunEnd {
        error: Box::new(error),
        command_id: command_id.into(),
        inspect_command: status_command(run),
        retry_command: format!(
            "azami team close {} --command-id={}",
            quote_command_word(run),
            quote_command_word(command_id)
        ),
    }
}

/// Use the supplied command ID for retry, or create one before dispatch.
pub fn team_close_command_id(command_id: Option<&str>) -> String {
    command_id.map_or_else(|| new_command_id("end"), str::to_owned)
}

/// Use the supplied rename Command ID or generate one before dispatch.
pub fn team_rename_command_id(command_id: Option<&str>) -> String {
    command_id.map_or_else(|| new_command_id("rename"), str::to_owned)
}

/// Explain Team rename failure without losing the original Team or command.
pub fn team_rename_failure(error: ClientError, run: &str, command_id: &str) -> Failure {
    if matches!(
        error.code(),
        "run_ended"
            | "seat_binding_changed"
            | "run_actor_required"
            | "client_member_credential_rejected"
    ) {
        return Failure::TeamRenameAuthorityLost {
            inspect: team_inspection_command(run),
        };
    }
    Failure::RunWrite {
        error,
        subcommand: "rename",
        inspect_command: Some(status_command(run)),
        command_id: Some(command_id.to_owned()),
    }
}

/// Render a recorded Team rename with its original command ID.
///
/// # Errors
/// Returns recovery guidance if the write committed but output failed.
pub fn write_team_rename_result(
    output: impl Write,
    result: azami_client::RenameTeamResponse,
    command_id: String,
    json: bool,
    language: Language,
) -> Result<RecordedWrite, Failure> {
    let recorded = RecordedWrite {
        summary_key: "cli-run-renamed",
        inspect: team_inspection_command(&result.team_id),
        recorded_id: result.team_id,
        command_id,
    };
    write_named_team_result(
        output,
        &recorded.recorded_id,
        &result.team_name,
        &recorded.command_id,
        json,
        language,
    )
    .map_err(|error| recorded.output_failure(error))?;
    Ok(recorded)
}

/// Write the successful result using the selected terminal language or JSON.
pub fn write_run_end_result(
    output: impl Write,
    run_id: &str,
    command_id: &str,
    json: bool,
    language: Language,
) -> Result<(), Failure> {
    write_run_result(output, run_id, command_id, json, language, "cli-run-ended")
}

/// Write closure and any seats whose window handoff could not be confirmed.
pub fn write_run_end_notice_result(
    mut output: impl Write,
    result: &azami_client::EndRunResponse,
    team_name: Option<&str>,
    command_id: &str,
    json: bool,
    language: Language,
) -> Result<(), Failure> {
    let roles = [
        (
            "unconfirmed_notice_roles",
            "cli-team-close-unconfirmed",
            &result.unconfirmed_notice_roles,
        ),
        (
            "notice_roles_without_window",
            "cli-team-close-no-window",
            &result.notice_roles_without_window,
        ),
        (
            "notice_roles_over_capacity",
            "cli-team-close-capacity",
            &result.notice_roles_over_capacity,
        ),
    ];
    let notice_message = match result.closure_notices_reported {
        Some(true) => None,
        Some(false) => Some(("replayed", "cli-team-close-notice-replayed")),
        None => Some(("unsupported", "cli-team-close-notice-unsupported")),
    };
    if json {
        let mut body = serde_json::json!({"command_id": command_id, "team_id": result.run_id});
        if let Some((status, _)) = notice_message {
            body["closure_notice_status"] = status.into();
        } else {
            for (field, _, roles) in roles {
                if !roles.is_empty() {
                    body[field] = serde_json::json!(roles);
                }
            }
        }
        return write_json(output, &serde_json::json!({"result": body}))
            .map_err(Failure::OutputFailed);
    }
    let reference = azami_formation::ShortReference::from_team_id(&result.run_id)
        .map_or_else(|| result.run_id.clone(), |short| short.to_string());
    let team = match team_name {
        Some(name) => format!("{name} ({reference})"),
        None => reference,
    };
    write_run_end_result(&mut output, &team, command_id, false, language)?;
    if let Some((_, key)) = notice_message
        && let Some(message) = render_run_message(language, key, &[])
    {
        return writeln!(output, "{message}").map_err(Failure::OutputFailed);
    }
    for (_, key, roles) in roles {
        if let Some(label) = render_run_message(language, key, &[]) {
            for role in roles {
                writeln!(output, "{label} {}", role.escape_debug())
                    .map_err(Failure::OutputFailed)?;
            }
        }
    }
    Ok(())
}

fn write_run_result(
    mut output: impl Write,
    run_id: &str,
    command_id: &str,
    json: bool,
    language: Language,
    message_key: &str,
) -> Result<(), Failure> {
    #[derive(Serialize)]
    struct RunResult<'a> {
        command_id: &'a str,
        #[serde(rename = "team_id")]
        run_id: &'a str,
    }
    if json {
        return write_json(
            output,
            &SuccessReport {
                result: RunResult { command_id, run_id },
            },
        )
        .map_err(Failure::OutputFailed);
    }

    let values = [
        ("run", MessageValue::Text(run_id)),
        ("command", MessageValue::Text(command_id)),
    ];
    let message = render_run_message(language, message_key, &values)
        .unwrap_or_else(|| format!("{run_id} ({command_id})"));
    writeln!(output, "{message}").map_err(Failure::OutputFailed)
}

pub(super) fn render_run_message(
    language: Language,
    key: &str,
    values: &[(&str, MessageValue<'_>)],
) -> Option<String> {
    let render = |language| cached_product_catalog(language)?.render(key, values).ok();
    render(language).or_else(|| render(Language::English))
}

/// Build a read-only Team command for the selected authority.
pub fn team_inspection_command(run: &str) -> String {
    status_command(run)
}

fn write_named_team_result(
    mut output: impl Write,
    team_id: &str,
    team_name: &str,
    command: &str,
    json: bool,
    language: Language,
) -> Result<(), Failure> {
    if json {
        return write_json(output, &serde_json::json!({"result":{"team_id":team_id,"team_name":team_name,"command_id":command}}))
            .map_err(Failure::OutputFailed);
    }
    let values = [
        ("run", MessageValue::Text(team_id)),
        ("name", MessageValue::Text(team_name)),
        ("command", MessageValue::Text(command)),
    ];
    let message = render_run_message(language, "cli-named-team-recorded", &values)
        .unwrap_or_else(|| format!("{team_name} ({team_id}) [{command}]"));
    writeln!(output, "{message}").map_err(Failure::OutputFailed)
}

fn write_created_team_result(
    mut output: impl Write,
    team_id: &str,
    team_name: &str,
    command: &str,
    json: bool,
    language: Language,
    name_only: bool,
) -> Result<(), Failure> {
    let next = name_only.then(|| {
        let add = "azami member add --new-role 'reviewer@WINDOW'";
        if json {
            format!("{add} --team {}", quote_command_word(team_id))
        } else {
            add.to_owned()
        }
    });
    if json {
        let mut value = serde_json::json!({
            "result": {"team_id": team_id, "team_name": team_name, "command_id": command}
        });
        if let Some(next) = next {
            value["next_commands"] = serde_json::json!([next]);
        }
        return write_json(output, &value).map_err(Failure::OutputFailed);
    }
    let recorded = render_run_message(
        language,
        "cli-team-created",
        &[("name", MessageValue::Text(team_name))],
    )
    .unwrap_or_else(|| team_name.to_owned());
    writeln!(output, "{recorded}").map_err(Failure::OutputFailed)?;
    if let Some(next) = next {
        let values = [("command", MessageValue::Text(&next))];
        let message =
            render_run_message(language, "cli-team-created-next", &values).unwrap_or(next);
        writeln!(output, "{message}").map_err(Failure::OutputFailed)?;
    }
    Ok(())
}

fn status_command(run: &str) -> String {
    status_command_with_format(run, "")
}

/// Commands that inspect a Receipt use the JSON status view.
pub fn team_receipt_inspection_command(run: &str) -> String {
    let short = azami_formation::ShortReference::from_team_id(run).map(|id| id.to_string());
    status_command_with_format(short.as_deref().unwrap_or(run), "--json ")
}

fn status_command_with_format(run: &str, format: &str) -> String {
    let separator = if run.starts_with('-') { "-- " } else { "" };
    format!(
        "azami team show {format}{separator}{}",
        quote_command_word(run)
    )
}

#[derive(Serialize)]
struct ReceiptTimestamp {
    seconds: i64,
    nanos: i32,
}

#[derive(Serialize)]
struct ReceiptOutput<'a> {
    delivery_id: &'a str,
    event_id: &'a str,
    stage: i32,
    source: i32,
    stage_code: &'static str,
    source_code: &'static str,
    source_at: Option<ReceiptTimestamp>,
    occurred_at: Option<ReceiptTimestamp>,
    after_run_end: bool,
}

impl<'a> From<&'a DeliveryReceipt> for ReceiptOutput<'a> {
    fn from(receipt: &'a DeliveryReceipt) -> Self {
        Self {
            delivery_id: &receipt.delivery_id,
            event_id: &receipt.event_id,
            stage: receipt.stage.to_i32(),
            source: receipt.source.to_i32(),
            stage_code: match receipt.stage.as_known() {
                Some(ReceiptStage::Sent) => "sent",
                Some(ReceiptStage::Received) => "received",
                Some(ReceiptStage::TurnStarted) => "turn_started",
                Some(ReceiptStage::Unspecified) => "unspecified",
                None => "unknown",
            },
            source_code: match receipt.source.as_known() {
                Some(ReceiptSource::Server) => "server",
                Some(ReceiptSource::Worker) => "worker",
                Some(ReceiptSource::AgentHook) => "agent_hook",
                Some(ReceiptSource::OwnedProvider) => "owned_provider",
                Some(ReceiptSource::Unspecified) => "unspecified",
                None => "unknown",
            },
            source_at: receipt.source_at.as_option().map(|at| ReceiptTimestamp {
                seconds: at.seconds,
                nanos: at.nanos,
            }),
            occurred_at: receipt.occurred_at.as_option().map(|at| ReceiptTimestamp {
                seconds: at.seconds,
                nanos: at.nanos,
            }),
            after_run_end: receipt.after_run_end,
        }
    }
}

impl ReceiptOutput<'_> {
    fn write(&self, output: &mut impl Write, language: Language) -> Result<(), Failure> {
        let values = [
            ("delivery", MessageValue::Text(self.delivery_id)),
            ("event", MessageValue::Text(self.event_id)),
            ("stage", MessageValue::Text(self.stage_code)),
            ("source", MessageValue::Text(self.source_code)),
        ];
        let key = if self.after_run_end {
            "cli-status-late-receipt"
        } else {
            "cli-delivery-receipt"
        };
        let message = render_run_message(language, key, &values).unwrap_or_else(|| {
            format!(
                "{} ({}): {} / {}",
                self.delivery_id, self.event_id, self.stage_code, self.source_code
            )
        });
        writeln!(output, "{message}").map_err(Failure::OutputFailed)
    }
}

#[derive(Serialize)]
struct NonSubmissionOutput {
    route_code: &'static str,
    reason_code: &'static str,
}

const PENDING_DELIVERY_GUIDANCE: &str = "cli-delivery-pending-guidance";

#[derive(Serialize)]
struct DeliveryNoticeOutput<'a> {
    delivery_id: &'a str,
    task_id: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<i32>,
    reason_code: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    guidance: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    next_commands: Option<[&'static str; 1]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    non_submission: Option<NonSubmissionOutput>,
    #[serde(skip)]
    message_key: &'static str,
}

#[derive(Clone, Copy)]
struct DeliveryGuidance {
    key: &'static str,
    command: Option<&'static str>,
}

const PAYLOAD_SIZE_GUIDANCE: DeliveryGuidance = DeliveryGuidance {
    key: "cli-delivery-payload-size-guidance",
    command: Some("azami task list --help"),
};

const CANCELLATION_UNSUPPORTED_GUIDANCE: DeliveryGuidance = DeliveryGuidance {
    key: "cli-cancellation-worker-unsupported",
    command: None,
};

fn deferral_specific_guidance(reason: &str) -> Option<DeliveryGuidance> {
    match reason {
        "payload_too_large" => Some(PAYLOAD_SIZE_GUIDANCE),
        "worker_cancellation_unsupported" => Some(CANCELLATION_UNSUPPORTED_GUIDANCE),
        _ => None,
    }
}

impl DeliveryGuidance {
    fn render(self, language: Language) -> Option<String> {
        let command = self.command.unwrap_or_default();
        render_run_message(
            language,
            self.key,
            &[("command", MessageValue::Text(command))],
        )
    }

    fn write(self, output: &mut impl Write, language: Language) -> Result<(), Failure> {
        if let Some(message) = self.render(language) {
            writeln!(output, "{message}").map_err(Failure::OutputFailed)?;
        }
        if self.key == PAYLOAD_SIZE_GUIDANCE.key
            && let Some(command) = self.command
        {
            let values = [("command", MessageValue::Text(command))];
            let message =
                render_run_message(language, "cli-delivery-payload-size-task-list", &values)
                    .unwrap_or_else(|| command.to_owned());
            writeln!(output, "{message}").map_err(Failure::OutputFailed)?;
        }
        Ok(())
    }

    fn next_commands(self) -> Option<[&'static str; 1]> {
        self.command.map(|command| [command])
    }
}

fn delivery_guidance(reason: &str) -> Option<DeliveryGuidance> {
    let (key, command) = match reason {
        "worker_offline" | "worker_unavailable" => {
            ("cli-delivery-check-worker", Some("azami node show"))
        }
        "worker_incompatible" => ("cli-delivery-check-compatibility", Some("azami node show")),
        "worker_maintenance" => ("cli-delivery-wait-maintenance", None),
        "worker_at_capacity" => ("cli-delivery-wait-capacity", None),
        "native_executable_missing" => ("cli-delivery-check-executable", Some("azami node show")),
        "native_agent_unsupported" | "unsupported_runtime" => {
            ("cli-delivery-check-agent", Some("azami node show"))
        }
        "native_socket_missing" => ("cli-delivery-check-socket", Some("azami node show")),
        "codex_thread_missing" => ("cli-delivery-check-codex-store", Some("azami node show")),
        "no_eligible_native_route" | "native_route_unavailable" => (
            "cli-delivery-check-native-route",
            Some("azami pane list --json"),
        ),
        "observation_unavailable" => (
            "cli-delivery-check-observation",
            Some("azami pane list --json"),
        ),
        _ => return None,
    };
    Some(DeliveryGuidance { key, command })
}

fn waiting_detail_code(base: &str, detail: Option<DeliveryWaitingDetail>) -> Option<&'static str> {
    use DeliveryWaitingDetail as Detail;
    match (base, detail?) {
        ("worker_unavailable", Detail::WorkerOffline) => Some("worker_offline"),
        ("worker_unavailable", Detail::WorkerMaintenance) => Some("worker_maintenance"),
        ("worker_unavailable", Detail::WorkerIncompatible) => Some("worker_incompatible"),
        ("checking_native_route" | "no_eligible_native_route", Detail::NativeExecutableMissing) => {
            Some("native_executable_missing")
        }
        ("checking_native_route" | "no_eligible_native_route", Detail::NativeAgentUnsupported) => {
            Some("native_agent_unsupported")
        }
        ("checking_native_route" | "no_eligible_native_route", Detail::NativeSocketMissing) => {
            Some("native_socket_missing")
        }
        ("checking_native_route" | "no_eligible_native_route", Detail::CodexThreadMissing) => {
            Some("codex_thread_missing")
        }
        _ => None,
    }
}

impl<'a> From<&'a DeliveryPendingNotice> for DeliveryNoticeOutput<'a> {
    fn from(notice: &'a DeliveryPendingNotice) -> Self {
        Self {
            delivery_id: &notice.delivery_id,
            task_id: &notice.assignment_id,
            reason: None,
            reason_code: "awaiting_handoff",
            guidance: render_run_message(Language::English, PENDING_DELIVERY_GUIDANCE, &[]),
            next_commands: None,
            detail: None,
            non_submission: None,
            message_key: "cli-delivery-pending",
        }
    }
}

/// Whether the Server delivers the waiting Task by itself once the cause clears.
fn arrives_when_ready(reason: Option<DeliveryDeferralReason>) -> bool {
    matches!(
        reason,
        Some(
            DeliveryDeferralReason::AwaitingFirstTurn
                | DeliveryDeferralReason::WorkerUnavailable
                | DeliveryDeferralReason::ObservationUnavailable
                | DeliveryDeferralReason::WorkerAtCapacity
                | DeliveryDeferralReason::ReceiverAtCapacity
        )
    )
}

fn delivery_deferral_reason_code(reason: Option<DeliveryDeferralReason>) -> &'static str {
    match reason {
        Some(DeliveryDeferralReason::AwaitingFirstTurn) => "awaiting_first_turn",
        Some(DeliveryDeferralReason::WorkerUnavailable) => "worker_unavailable",
        Some(DeliveryDeferralReason::BindingChanged) => "binding_changed",
        Some(DeliveryDeferralReason::NoEligibleNativeRoute) => "no_eligible_native_route",
        Some(DeliveryDeferralReason::ObservationUnavailable) => "observation_unavailable",
        Some(DeliveryDeferralReason::WorkerAtCapacity) => "worker_at_capacity",
        Some(DeliveryDeferralReason::ReceiverAtCapacity) => "receiver_at_capacity",
        Some(DeliveryDeferralReason::PayloadTooLarge) => "payload_too_large",
        Some(DeliveryDeferralReason::WorkerCancellationUnsupported) => {
            "worker_cancellation_unsupported"
        }
        Some(DeliveryDeferralReason::Unspecified) => "unspecified",
        None => "unknown",
    }
}

impl<'a> From<&'a DeliveryDeferralNotice> for DeliveryNoticeOutput<'a> {
    fn from(notice: &'a DeliveryDeferralNotice) -> Self {
        let base_code = delivery_deferral_reason_code(notice.reason.as_known());
        let reason_code =
            waiting_detail_code(base_code, notice.waiting_detail.as_known()).unwrap_or(base_code);
        let guidance =
            deferral_specific_guidance(reason_code).or_else(|| delivery_guidance(reason_code));
        let non_submission = notice
            .non_submission
            .as_option()
            .map(|details| NonSubmissionOutput {
                route_code: match details.route.as_known() {
                    Some(DeliveryNativeRoute::SessionQueue) => "session_queue",
                    Some(DeliveryNativeRoute::SessionSocket) => "session_socket",
                    Some(DeliveryNativeRoute::OwnedCodex) => "owned_codex",
                    Some(DeliveryNativeRoute::Unspecified) => "unspecified",
                    None => "unknown",
                },
                reason_code: match details.reason.as_known() {
                    Some(
                        DeliveryNonSubmissionReason::DeadlineExpired
                        | DeliveryNonSubmissionReason::NoticeExpired,
                    ) => "deadline_expired",
                    Some(DeliveryNonSubmissionReason::SessionMismatch) => "session_mismatch",
                    Some(DeliveryNonSubmissionReason::RejectedBeforeInput) => {
                        "rejected_before_input"
                    }
                    Some(DeliveryNonSubmissionReason::Unavailable) => "unavailable",
                    Some(DeliveryNonSubmissionReason::Unspecified) => "unspecified",
                    None => "unknown",
                },
            });
        Self {
            delivery_id: &notice.delivery_id,
            task_id: &notice.assignment_id,
            reason: Some(notice.reason.to_i32()),
            reason_code,
            guidance: guidance
                .filter(|guidance| {
                    !matches!(
                        guidance.key,
                        "cli-delivery-check-native-route" | "cli-delivery-check-observation"
                    )
                })
                .and_then(|guidance| guidance.render(Language::English)),
            next_commands: guidance.and_then(DeliveryGuidance::next_commands),
            detail: None,
            non_submission,
            message_key: "cli-delivery-deferred",
        }
    }
}

impl<'a> From<&'a DeliveryAbandonmentNotice> for DeliveryNoticeOutput<'a> {
    fn from(notice: &'a DeliveryAbandonmentNotice) -> Self {
        Self {
            delivery_id: &notice.delivery_id,
            task_id: &notice.assignment_id,
            reason: Some(notice.reason.to_i32()),
            reason_code: match notice.reason.as_known() {
                Some(DeliveryAbandonmentReason::OperatorReportedUnknownOutcome) => {
                    "operator_reported_unknown_outcome"
                }
                Some(DeliveryAbandonmentReason::CoordinatorReportedUnknownOutcome) => {
                    "coordinator_reported_unknown_outcome"
                }
                Some(DeliveryAbandonmentReason::Unspecified) => "unspecified",
                None => "unknown",
            },
            guidance: None,
            next_commands: None,
            detail: Some(&notice.detail),
            non_submission: None,
            message_key: "cli-delivery-abandoned",
        }
    }
}

impl DeliveryNoticeOutput<'_> {
    fn write_summary(
        &self,
        output: &mut impl Write,
        language: Language,
        key: &'static str,
    ) -> Result<(), Failure> {
        let display_detail = self
            .detail
            .map(|detail| escape_terminal_text(detail, false));
        let values = [
            ("delivery", MessageValue::Text(self.delivery_id)),
            ("assignment", MessageValue::Text(self.task_id)),
            ("reason", MessageValue::Text(self.reason_code)),
            (
                "detail",
                MessageValue::Text(display_detail.as_deref().unwrap_or_default()),
            ),
        ];
        let message = render_run_message(language, key, &values)
            .unwrap_or_else(|| format!("{}: {}", self.delivery_id, self.reason_code));
        writeln!(output, "{message}").map_err(Failure::OutputFailed)
    }

    fn write(&self, output: &mut impl Write, language: Language) -> Result<(), Failure> {
        self.write_summary(output, language, self.message_key)?;
        if let Some(guidance) = deferral_specific_guidance(self.reason_code)
            .or_else(|| delivery_guidance(self.reason_code))
        {
            guidance.write(output, language)?;
        } else if let Some(english) = &self.guidance {
            let guidance = render_run_message(language, PENDING_DELIVERY_GUIDANCE, &[]);
            writeln!(output, "{}", guidance.as_deref().unwrap_or(english))
                .map_err(Failure::OutputFailed)?;
        }
        if let Some(details) = &self.non_submission {
            let values = [
                ("route", MessageValue::Text(details.route_code)),
                ("reason", MessageValue::Text(details.reason_code)),
            ];
            let message = render_run_message(language, "cli-delivery-non-submission", &values)
                .unwrap_or_else(|| format!("{}: {}", details.route_code, details.reason_code));
            writeln!(output, "{message}").map_err(Failure::OutputFailed)?;
        }
        Ok(())
    }
}

#[derive(Serialize)]
struct CancellationOutput<'a> {
    task_id: &'a str,
    reason: Option<&'a str>,
}

impl<'a> From<&'a AssignmentCancellation> for CancellationOutput<'a> {
    fn from(notice: &'a AssignmentCancellation) -> Self {
        Self {
            task_id: &notice.assignment_id,
            reason: (!notice.reason.is_empty()).then_some(notice.reason.as_str()),
        }
    }
}

impl CancellationOutput<'_> {
    fn write(&self, mut output: impl Write, language: Language) -> Result<(), Failure> {
        let assignment = escape_terminal_text(&task_display_id(self.task_id), false);
        let Some(reason) = self.reason else {
            let text = render_run_message(
                language,
                "cli-task-cancellation-no-reason",
                &[("id", MessageValue::Text(&assignment))],
            )
            .unwrap_or_else(|| format!("Task {assignment} canceled. No reason recorded."));
            return writeln!(output, "{text}").map_err(Failure::OutputFailed);
        };
        let reason = escape_terminal_text(reason, false);
        let values = [
            ("id", MessageValue::Text(&assignment)),
            ("reason", MessageValue::Text(&reason)),
        ];
        let message = render_run_message(language, "cli-task-cancellation", &values)
            .unwrap_or_else(|| format!("Task {assignment} canceled. Reason: {reason}"));
        writeln!(output, "{message}").map_err(Failure::OutputFailed)
    }
}

#[derive(Serialize)]
struct RecoveryOutput<'a> {
    task_id: &'a str,
    root_delivery_id: &'a str,
    current_delivery_id: &'a str,
    attempt_count: u64,
    state: &'a str,
    reason_code: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    waiting_detail: Option<&'static str>,
    proof_kind: &'a str,
    next_retry_at_unix_ms: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    guidance: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    next_commands: Option<[&'static str; 1]>,
}

impl<'a> From<&'a azami_client::DeliveryRecoverySummary> for RecoveryOutput<'a> {
    fn from(value: &'a azami_client::DeliveryRecoverySummary) -> Self {
        let waiting_detail = (value.state == "waiting")
            .then(|| waiting_detail_code(&value.reason_code, value.waiting_detail.as_known()))
            .flatten();
        let reason = waiting_detail.unwrap_or(&value.reason_code);
        let guidance = match (value.state.as_str(), reason) {
            ("waiting", "checking_native_route") => delivery_guidance("no_eligible_native_route"),
            (_, reason) => delivery_guidance(reason),
        };
        Self {
            task_id: &value.task_id,
            root_delivery_id: &value.root_delivery_id,
            current_delivery_id: &value.current_delivery_id,
            attempt_count: value.attempt_count,
            state: &value.state,
            reason_code: &value.reason_code,
            waiting_detail,
            proof_kind: &value.proof_kind,
            next_retry_at_unix_ms: value.next_retry_at_unix_ms,
            guidance: guidance.and_then(|guidance| guidance.render(Language::English)),
            next_commands: guidance.and_then(DeliveryGuidance::next_commands),
        }
    }
}

impl RecoveryOutput<'_> {
    fn matches_deferral(&self, notice: &DeliveryNoticeOutput<'_>) -> bool {
        self.task_id == notice.task_id && self.reason_code == notice.reason_code
    }

    fn write(
        &self,
        mut output: impl Write,
        language: Language,
        detailed: bool,
    ) -> Result<(), Failure> {
        let task = escape_terminal_text(&task_display_id(self.task_id), false);
        if !detailed && self.state == "stopped" {
            let text = render_run_message(
                language,
                "cli-team-task-delivery-stopped",
                &[("task", MessageValue::Text(&task))],
            )
            .unwrap_or(task);
            return writeln!(output, "{text}").map_err(Failure::OutputFailed);
        }
        let delivery = escape_terminal_text(self.current_delivery_id, false);
        let state = escape_terminal_text(self.state, false);
        let reason_code = self.waiting_detail.unwrap_or(self.reason_code);
        let reason = escape_terminal_text(reason_code, false);
        let attempt = if detailed {
            render_run_message(
                language,
                "cli-delivery-recovery-attempt",
                &[
                    ("delivery", MessageValue::Text(&delivery)),
                    (
                        "attempt",
                        MessageValue::Text(&self.attempt_count.to_string()),
                    ),
                ],
            )
            .unwrap_or_default()
        } else {
            String::new()
        };
        let time = self
            .next_retry_at_unix_ms
            .map_or_else(|| "—".into(), |time| time.to_string());
        let next = if self.next_retry_at_unix_ms.is_none()
            && self.state == "waiting"
            && matches!(reason_code, "worker_at_capacity" | "receiver_at_capacity")
        {
            render_run_message(language, "cli-delivery-recovery-capacity", &[])
        } else {
            render_run_message(
                language,
                "cli-delivery-recovery-next",
                &[("time", MessageValue::Text(&time))],
            )
        }
        .unwrap_or(time);
        let values = [
            ("task", MessageValue::Text(&task)),
            ("attempt", MessageValue::Text(&attempt)),
            ("state", MessageValue::Text(&state)),
            ("reason", MessageValue::Text(&reason)),
            ("next", MessageValue::Text(&next)),
        ];
        let message_key = match reason_code {
            "report_recorded_input_unconfirmed" => "cli-task-list-reported-input-unconfirmed",
            "awaiting_input_confirmation" => "cli-task-input-awaiting-confirmation",
            "input_outcome_unknown" => "cli-task-input-outcome-unknown",
            _ => "cli-delivery-recovery",
        };
        let message = render_run_message(language, message_key, &values)
            .unwrap_or_else(|| format!("{task}: {}", self.state));
        writeln!(output, "{message}").map_err(Failure::OutputFailed)?;
        let guidance = match (self.state, reason_code) {
            ("waiting", "checking_native_route") => delivery_guidance("no_eligible_native_route"),
            (_, reason) => delivery_guidance(reason),
        };
        if let Some(guidance) = guidance.and_then(|guidance| guidance.render(language)) {
            writeln!(output, "{guidance}").map_err(Failure::OutputFailed)?;
        }
        Ok(())
    }
}

#[derive(Serialize)]
struct NoticeOutput<'a> {
    task_id: &'a str,
    member_id: &'a str,
    delivery_id: &'a str,
    message_id: &'a str,
    state: &'a str,
}

impl<'a> From<&'a azami_client::CancellationNotice> for NoticeOutput<'a> {
    fn from(n: &'a azami_client::CancellationNotice) -> Self {
        Self {
            task_id: &n.task_id,
            member_id: &n.member_id,
            delivery_id: &n.delivery_id,
            message_id: &n.message_id,
            state: &n.state,
        }
    }
}

impl NoticeOutput<'_> {
    fn write(
        &self,
        mut output: impl Write,
        language: Language,
        detailed: bool,
    ) -> Result<(), Failure> {
        let task = escape_terminal_text(&task_display_id(self.task_id), false);
        let delivery = escape_terminal_text(self.delivery_id, false);
        let state = escape_terminal_text(self.state, false);
        let values = [
            ("task", MessageValue::Text(&task)),
            ("delivery", MessageValue::Text(&delivery)),
            ("state", MessageValue::Text(&state)),
        ];
        let key = if detailed {
            "cli-cancellation-notice"
        } else {
            "cli-team-cancellation-undelivered"
        };
        let text = render_run_message(language, key, &values)
            .unwrap_or_else(|| format!("Cancellation notice for {task}: {state}."));
        writeln!(output, "{text}").map_err(Failure::OutputFailed)
    }
}

/// Render the authorized current Member view returned with shared admission.
pub fn write_prepared_member_status(
    origin: &str,
    actor: &MemberArgs,
    result: ReadRunStatusResponse,
    output: impl Write,
    json: bool,
    language: Language,
) -> Result<(), Failure> {
    let context = crate::run_member_status::Context {
        run: &actor.run,
        member: Some(&actor.as_member),
        origin,
    };
    render_status(result, &context, output, json, language)
}

fn render_status(
    result: azami_client::ReadRunStatusResponse,
    context: &crate::run_member_status::Context<'_>,
    mut output: impl Write,
    json: bool,
    language: Language,
) -> Result<(), Failure> {
    #[derive(Serialize)]
    struct WindowNotice<'a> {
        notice_id: &'a str,
        state: &'a str,
        observed_ms: i64,
        member_id: Option<&'a str>,
        task_count: Option<u64>,
        task_ids: &'a [String],
    }

    #[derive(Serialize)]
    struct Status<'a> {
        member_overview: serde_json::Value,
        cancellation_notices: Vec<NoticeOutput<'a>>,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        window_loss_notices: Vec<WindowNotice<'a>>,
        delivery_recovery: Vec<RecoveryOutput<'a>>,
        waiting_recoveries: u64,
        blocked_recoveries: u64,
        uncertain_recoveries: u64,
        recovery_details_in_task_list: bool,
        #[serde(rename = "team_id")]
        run_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        team_name: Option<String>,
        formation_id: String,
        ended: bool,
        seated_roles: u64,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        added_role_ids: Vec<String>,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        vacant_role_ids: Vec<String>,
        open_tasks: u64,
        canceled_tasks: u64,
        latest_task_cancellation: Option<CancellationOutput<'a>>,
        ledger_sequence: u64,
        pending_deliveries: u64,
        latest_pending_delivery: Option<DeliveryNoticeOutput<'a>>,
        deferred_deliveries: u64,
        latest_delivery_deferral: Option<DeliveryNoticeOutput<'a>>,
        abandoned_deliveries: u64,
        latest_delivery_abandonment: Option<DeliveryNoticeOutput<'a>>,
        delivery_receipts: Vec<ReceiptOutput<'a>>,
    }
    let latest_delivery_deferral = result
        .latest_delivery_deferral
        .as_option()
        .map(DeliveryNoticeOutput::from);
    let status = Status {
        member_overview: crate::run_member_status::overview(
            result.member_overview.as_option(),
            context,
        ),
        cancellation_notices: result
            .cancellation_notices
            .iter()
            .map(NoticeOutput::from)
            .collect(),
        window_loss_notices: result
            .window_loss_notices
            .iter()
            .map(|notice| WindowNotice {
                notice_id: &notice.notice_id,
                state: &notice.state,
                observed_ms: notice.observed_ms,
                member_id: notice.member_id.as_deref(),
                task_count: notice.task_count,
                task_ids: &notice.task_ids,
            })
            .collect(),
        delivery_recovery: result
            .delivery_recovery
            .iter()
            .map(|recovery| {
                let mut recovery = RecoveryOutput::from(recovery);
                // Preserve the historical JSON guidance when it already covers this Task.
                if json
                    && recovery.reason_code == "payload_too_large"
                    && !latest_delivery_deferral
                        .as_ref()
                        .is_some_and(|notice| recovery.matches_deferral(notice))
                {
                    recovery.guidance = PAYLOAD_SIZE_GUIDANCE.render(Language::English);
                    recovery.next_commands = PAYLOAD_SIZE_GUIDANCE.next_commands();
                }
                recovery
            })
            .collect(),
        waiting_recoveries: result.waiting_recoveries,
        blocked_recoveries: result.blocked_recoveries,
        uncertain_recoveries: result.uncertain_recoveries,
        recovery_details_in_task_list: result.recovery_details_in_inbox,
        run_id: result.run_id,
        team_name: result.team_name,
        formation_id: result.formation_id,
        ended: result.ended,
        seated_roles: result.seated_roles,
        added_role_ids: result.added_role_ids,
        vacant_role_ids: result.vacant_role_ids,
        open_tasks: result.open_assignments,
        canceled_tasks: result.canceled_assignments,
        latest_task_cancellation: result
            .latest_assignment_cancellation
            .as_option()
            .map(CancellationOutput::from),
        ledger_sequence: result.ledger_sequence,
        pending_deliveries: result.pending_deliveries,
        latest_pending_delivery: result
            .latest_pending_delivery
            .as_option()
            .map(DeliveryNoticeOutput::from),
        deferred_deliveries: result.deferred_deliveries,
        latest_delivery_deferral,
        abandoned_deliveries: result.abandoned_deliveries,
        latest_delivery_abandonment: result
            .latest_delivery_abandonment
            .as_option()
            .map(DeliveryNoticeOutput::from),
        delivery_receipts: result
            .delivery_receipts
            .iter()
            .map(ReceiptOutput::from)
            .collect(),
    };
    if json {
        return write_json(output, &SuccessReport { result: status })
            .map_err(Failure::OutputFailed);
    }
    let seats = status.seated_roles.to_string();
    let assignments = status.open_tasks.to_string();
    let sequence = status.ledger_sequence.to_string();
    let abbreviated = azami_formation::ShortReference::from_team_id(&status.run_id)
        .map(|reference| reference.to_string());
    let identity = status
        .team_name
        .as_deref()
        .or(abbreviated.as_deref())
        .unwrap_or(&status.run_id);
    let values = [
        ("run", MessageValue::Text(identity)),
        ("formation", MessageValue::Text(&status.formation_id)),
        ("ended", MessageValue::Boolean(status.ended)),
        ("seats", MessageValue::Text(&seats)),
        ("assignments", MessageValue::Text(&assignments)),
        ("sequence", MessageValue::Text(&sequence)),
    ];
    let message = render_run_message(language, "cli-run-status", &values)
        .unwrap_or_else(|| identity.to_owned());
    writeln!(output, "{message}").map_err(Failure::OutputFailed)?;
    if !status.added_role_ids.is_empty() {
        let roles = status
            .added_role_ids
            .iter()
            .map(|id| escape_terminal_text(id, false))
            .collect::<Vec<_>>()
            .join(", ");
        let message = render_run_message(
            language,
            "cli-team-added-roles",
            &[("roles", MessageValue::Text(&roles))],
        )
        .unwrap_or_else(|| format!("Added Roles: {roles}"));
        writeln!(output, "{message}").map_err(Failure::OutputFailed)?;
    }
    if !status.vacant_role_ids.is_empty() {
        let roles = status
            .vacant_role_ids
            .iter()
            .map(|id| escape_terminal_text(id, false))
            .collect::<Vec<_>>()
            .join(", ");
        let message = render_run_message(
            language,
            "cli-team-vacant-roles",
            &[("roles", MessageValue::Text(&roles))],
        )
        .unwrap_or_else(|| format!("Vacant Roles: {roles}"));
        writeln!(output, "{message}").map_err(Failure::OutputFailed)?;
    }
    let current_recovery = |recovery: &&RecoveryOutput<'_>| match recovery.state {
        "recovered" => false,
        "stopped" => status.member_overview["members"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|row| {
                row["open_tasks"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|task| task["task_id"] == recovery.task_id)
            }),
        _ => true,
    };
    if let Some(notice) = status.latest_pending_delivery
        && !status
            .cancellation_notices
            .iter()
            .any(|cancel| cancel.delivery_id == notice.delivery_id)
        && !status.delivery_recovery.iter().any(|recovery| {
            recovery.current_delivery_id == notice.delivery_id && current_recovery(&recovery)
        })
    {
        let task = task_display_id(notice.task_id);
        let task = escape_terminal_text(&task, false);
        let message = render_run_message(
            language,
            "cli-team-awaiting-handoff",
            &[("task", MessageValue::Text(&task))],
        )
        .unwrap_or(task);
        writeln!(output, "{message}").map_err(Failure::OutputFailed)?;
    }
    for notice in status
        .window_loss_notices
        .iter()
        .filter(|notice| !matches!(notice.state, "handed_off" | "team_ended"))
    {
        let label = render_run_message(
            language,
            "cli-window-loss-notice",
            &[("state", MessageValue::Text(notice.state))],
        );
        if let Some(label) = label {
            writeln!(output, "{label}").map_err(Failure::OutputFailed)?;
        }
        if let (Some(member), Some(count)) = (notice.member_id, notice.task_count) {
            let count = count.to_string();
            let member = member_display_id(member);
            let tasks = notice
                .task_ids
                .iter()
                .map(|id| task_display_id(id))
                .collect::<Vec<_>>()
                .join(", ");
            if let Some(detail) = render_run_message(
                language,
                "cli-window-loss-pending-work",
                &[
                    ("member", MessageValue::Text(&member)),
                    ("count", MessageValue::Text(&count)),
                    ("tasks", MessageValue::Text(&tasks)),
                ],
            ) {
                writeln!(output, "  {detail}").map_err(Failure::OutputFailed)?;
            }
        }
    }
    for notice in status.cancellation_notices.iter().filter(|notice| {
        !matches!(
            notice.state,
            "received" | "turn_started" | "run_ended_not_sent"
        )
    }) {
        notice.write(&mut output, language, false)?;
    }
    for recovery in status.delivery_recovery.iter().filter(current_recovery) {
        recovery.write(&mut output, language, false)?;
        if recovery.reason_code == "payload_too_large" {
            PAYLOAD_SIZE_GUIDANCE.write(&mut output, language)?;
        }
    }
    let history = inbox_command(identity, true);
    if status.recovery_details_in_task_list {
        let command = &history;
        let message = render_run_message(
            language,
            "cli-recovery-more-in-task-list",
            &[("command", MessageValue::Text(command))],
        )
        .unwrap_or_else(|| history.clone());
        writeln!(output, "{message}").map_err(Failure::OutputFailed)?;
    }
    let width = std::env::var("COLUMNS")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|v| *v >= 2)
        .unwrap_or(80);
    crate::run_member_status::write(&status.member_overview, None, &mut output, language, width)?;
    let receipts = status_command_with_format(identity, "--json ");
    let guidance = if status.ended {
        render_run_message(language, "cli-team-ended-receipt-history", &[])
    } else {
        render_run_message(
            language,
            "cli-team-history",
            &[
                ("tasks", MessageValue::Text(&history)),
                ("receipts", MessageValue::Text(&receipts)),
            ],
        )
    };
    if let Some(guidance) = guidance {
        writeln!(output, "{guidance}").map_err(Failure::OutputFailed)?;
    }
    Ok(())
}

/// Select the logical Member context that the Worker must verify.
#[derive(Args, Clone, Debug, Serialize)]
pub struct MemberArgs {
    /// Select the active Team by name or immutable ID.
    #[arg(
        long = "team",
        value_name = "NAME-OR-ID",
        default_value = "",
        hide_default_value = true
    )]
    pub run: String,
    /// Select a Member context verified by the local Worker.
    #[arg(skip)]
    pub as_member: String,
}

impl MemberArgs {
    fn status_command(&self) -> String {
        status_command(&self.run)
    }
}

#[derive(Args)]
// clap leaves a generated group empty when it contains flattened arguments.
// Keep the flattened actor fields represented in the argument group.
#[group(args = ["run", "member", "summary", "touching", "acceptance", "command_id"], id = "create_args")]
pub struct CreateTaskArgs {
    #[command(flatten)]
    pub actor: MemberArgs,
    /// Select a recipient by Role or Member ID. Omit this when exactly one recipient is eligible.
    #[arg(value_name = "MEMBER", default_value = "", hide_default_value = true)]
    member: String,
    /// Describe the work the receiving Member should do.
    #[arg(long, required_unless_present = "command_id")]
    summary: Option<String>,
    /// Allow edits to this repository-relative path. Repeat to add paths.
    #[arg(long)]
    touching: Vec<String>,
    /// Optionally state what must be true before accepting the Result. Repeat for each condition.
    #[arg(long)]
    acceptance: Vec<String>,
    /// Supply only this ID (and an optional Team) to look up a prior write.
    #[arg(long, short = 'c')]
    command_id: Option<String>,
}

impl CreateTaskArgs {
    /// Whether the caller supplied only the original ID, without creation inputs.
    pub fn reconcile_only(&self) -> bool {
        self.command_id.is_some()
            && self.member.is_empty()
            && self.summary.is_none()
            && self.touching.is_empty()
            && self.acceptance.is_empty()
    }

    /// Normalize a typed create request and pin its Command ID before admission.
    pub fn prepare_request(&mut self) -> CreateAssignmentRequest {
        let id = self
            .command_id
            .get_or_insert_with(|| new_command_id("assign"));
        CreateAssignmentRequest {
            command_id: id.clone(),
            run_id: self.actor.run.clone(),
            member_id: self.member.clone(),
            summary: self.summary.clone().unwrap_or_default(),
            editable_paths: self.touching.clone(),
            acceptance_criteria: self.acceptance.clone(),
            ..Default::default()
        }
    }
    pub(crate) fn validate(&self) -> Result<(), Failure> {
        if self
            .command_id
            .as_deref()
            .is_some_and(|id| !CreateAssignmentRequest::accepts_command_id(id))
        {
            return Err(Failure::InvalidTaskCommandId);
        }
        if self.reconcile_only() {
            return Ok(());
        }
        if self.summary.is_none() {
            return Err(Failure::MissingTarget {
                flag: "--summary",
                help: "azami task create --help".into(),
            });
        }
        Ok(())
    }

    /// Render the original Task input with its immutable Team and Command IDs.
    pub fn retry_command(request: &CreateAssignmentRequest) -> String {
        let mut command = format!(
            "azami task create {} --team={} --command-id={} --summary={}",
            quote_command_word(&request.member_id),
            quote_command_word(&request.run_id),
            quote_command_word(&request.command_id),
            quote_command_word(&request.summary),
        );
        for path in &request.editable_paths {
            command.push_str(&format!(" --touching={}", quote_command_word(path)));
        }
        for criterion in &request.acceptance_criteria {
            command.push_str(&format!(" --acceptance={}", quote_command_word(criterion)));
        }
        command
    }
}

/// Render the recorded Task and its separately observed Delivery outcome.
///
/// # Errors
/// Returns an error if writing the response fails.
pub fn write_task_create_result(
    mut output: impl Write,
    result: CreateAssignmentResponse,
    command_id: String,
    next: &str,
    json: bool,
    language: Language,
) -> Result<RecordedWrite, Failure> {
    let recorded = RecordedWrite {
        summary_key: "cli-assigned",
        recorded_id: result.assignment_id,
        command_id,
        inspect: next.into(),
    };
    let deferral_reason = delivery_deferral_reason_code(result.delivery_deferral_reason.as_known());
    let (status, reason, key) = match result.delivery_status.as_known() {
        Some(TaskCreateDeliveryStatus::Queued) => ("queued", None, "cli-task-create-queued"),
        Some(TaskCreateDeliveryStatus::Deferred) => (
            "deferred",
            Some(deferral_reason),
            "cli-task-create-deferred",
        ),
        Some(TaskCreateDeliveryStatus::WorkerConnectionEnded) => (
            "not_confirmed",
            Some("worker_connection_ended"),
            "cli-task-create-worker-ended",
        ),
        Some(TaskCreateDeliveryStatus::DeferralUnconfirmed) => (
            "not_confirmed",
            Some(deferral_reason),
            "cli-task-create-deferral-unconfirmed",
        ),
        Some(TaskCreateDeliveryStatus::ReofferUnconfirmed) => (
            "not_confirmed",
            Some("reoffer_unconfirmed"),
            "cli-task-create-reoffer-unconfirmed",
        ),
        Some(TaskCreateDeliveryStatus::Unspecified) | None => {
            ("not_confirmed", None, "cli-task-create-not-confirmed")
        }
    };
    // This reply cannot tell a working agent from a window Azami cannot see.
    let explained = if deferral_reason == "observation_unavailable" {
        "agent_working_or_unobserved"
    } else {
        deferral_reason
    };
    let values = [("reason", MessageValue::Text(explained))];
    let language = if json { Language::English } else { language };
    let mut message = render_run_message(language, key, &values).unwrap_or_else(|| status.into());
    let arrives_later =
        status == "deferred" && arrives_when_ready(result.delivery_deferral_reason.as_known());
    if arrives_later
        && let Some(later) = render_run_message(language, "cli-task-create-arrives-later", &[])
    {
        if language == Language::English {
            message.push(' ');
        }
        message.push_str(&later);
    }
    let guidance = if arrives_later {
        None
    } else {
        render_run_message(language, "cli-task-create-retry-guidance", &[])
    };
    if json {
        write_json(
            output,
            &SuccessReport {
                result: serde_json::json!({
                    "task_id": recorded.recorded_id,
                    "command_id": recorded.command_id,
                    "delivery": { "status": status, "reason_code": reason, "message": message },
                    "next_commands": [next],
                    "guidance": guidance,
                }),
            },
        )
        .map_err(Failure::OutputFailed)
        .map_err(|failure| recorded.output_failure(failure))?;
        return Ok(recorded);
    }
    write_recorded_command_result(
        &mut output,
        ("task_id", "cli-assigned-short"),
        &recorded.recorded_id,
        &recorded.command_id,
        false,
        language,
    )
    .and_then(|()| {
        let guidance = guidance.map(|text| format!("{text}\n")).unwrap_or_default();
        writeln!(output, "{message}\n{guidance}next: {next}").map_err(Failure::OutputFailed)
    })
    .map_err(|failure| recorded.output_failure(failure))?;
    Ok(recorded)
}

#[derive(Clone, ValueEnum)]
enum ReportType {
    Progress,
    Result,
}

#[derive(Args)]
pub struct ReportArgs {
    #[command(flatten)]
    pub actor: MemberArgs,
    /// Select the Task by full ID or eight hex digits.
    #[arg(value_name = "TASK", default_value = "", hide_default_value = true)]
    pub task: String,
    /// Select progress or result. The report text is read from standard input.
    #[arg(short = 'k', long)]
    kind: ReportType,
    /// Use this command ID for the write.
    #[arg(short = 'c', long)]
    command_id: Option<String>,
}

/// Format a Report retry for its original scope, identity, kind, and stdin.
pub fn report_retry_command(team: &str, task: &str, kind: &str, command: &str) -> String {
    report_write_command(
        "azami task write",
        team,
        report_retry_task(task),
        kind,
        Some(command),
        quote_command_word,
    )
}

/// Format the native argument string for a Windows retry that redirects saved input.
#[cfg(any(test, windows))]
pub fn windows_report_retry_arguments(team: &str, task: &str, kind: &str, command: &str) -> String {
    report_write_command(
        "task write",
        team,
        report_retry_task(task),
        kind,
        Some(command),
        crate::quote_windows_argument,
    )
}

fn report_retry_task(task: &str) -> &str {
    if task.is_empty() { "TASK_ID" } else { task }
}

fn report_write_command(
    prefix: &str,
    team: &str,
    task: &str,
    kind: &str,
    command: Option<&str>,
    quote: fn(&str) -> String,
) -> String {
    let mut text = prefix.to_owned();
    if !task.is_empty() {
        text.push_str(&format!(" {}", quote(task)));
    }
    if !team.is_empty() {
        text.push_str(&format!(" --team={}", quote(team)));
    }
    text.push_str(&format!(" -k {kind}"));
    if let Some(command) = command {
        text.push_str(&format!(" -c {}", quote(command)));
    }
    text
}

impl ReportArgs {
    pub(crate) fn validate(&self) -> Result<(), Failure> {
        if self.command_id.is_some() && self.task.is_empty() {
            return Err(Failure::ReportTaskRequired);
        }
        Ok(())
    }

    /// Read a Report before resolving the seat or submitting its Command.
    pub fn read_input(&self, input: impl Read) -> Result<String, Failure> {
        read_report_input(input, || {
            let kind = match self.kind {
                ReportType::Progress => "progress",
                ReportType::Result => "result",
            };
            report_write_command(
                "azami task write",
                &self.actor.run,
                &self.task,
                kind,
                self.command_id.as_deref(),
                quote_command_word,
            )
        })
    }

    /// Normalize Report input and pin its Command ID.
    pub fn prepare_request(&mut self, body: String) -> SubmitReportRequest {
        let id = self
            .command_id
            .get_or_insert_with(|| new_command_id("report"));
        let kind = match self.kind {
            ReportType::Progress => ReportKind::Progress,
            ReportType::Result => ReportKind::Result,
        };
        SubmitReportRequest {
            command_id: id.clone(),
            assignment_id: self.task.clone(),
            kind: kind.into(),
            body,
            ..Default::default()
        }
    }
    /// Preserve an explicitly replayable report when seat discovery fails before stdin is read.
    pub fn selection_failure(&self, failure: Failure) -> Failure {
        if let Failure::SelectedActor(error) = failure {
            return Failure::SelectedActor(Box::map(error, |error| self.selection_failure(error)));
        }
        let error = match &failure {
            Failure::MemberPreparationTimedOut { .. } => ClientError::MemberBinding(
                azami_client::MemberBindingFailure::VerificationTimedOut(None),
            ),
            Failure::MemberConnection(error) if error.retry_safe() => *error,
            _ => return failure,
        };
        let Some(id) = self
            .command_id
            .as_deref()
            .filter(|id| !id.trim().is_empty())
        else {
            return failure;
        };
        if self.actor.run.is_empty()
            || self.task.is_empty()
            || azami_formation::ShortReference::parse(&self.task).is_some()
        {
            return failure;
        }
        let kind = match self.kind {
            ReportType::Progress => "progress",
            ReportType::Result => "result",
        };
        Failure::ReportRetry {
            error,
            retry_command: report_retry_command(&self.actor.run, &self.task, kind, id),
        }
    }
}

/// Render an acknowledged Report and retain its inspection context.
pub fn write_task_report_result(
    mut output: impl Write,
    result: SubmitReportResponse,
    kind: ReportKind,
    command_id: String,
    team: &str,
    task: &str,
    (json, language): (bool, Language),
) -> Result<RecordedWrite, Failure> {
    let recorded = RecordedWrite {
        summary_key: "cli-reported",
        recorded_id: result.report_id,
        command_id,
        inspect: format!(
            "azami task read {} --team={} --history",
            quote_command_word(task),
            quote_command_word(team)
        ),
    };
    let outcome = if kind != ReportKind::Result {
        write_recorded_command_result(
            &mut output,
            ("report_id", "cli-reported-short"),
            &recorded.recorded_id,
            &recorded.command_id,
            json,
            language,
        )
    } else {
        let (stage, label) = match result.notification_waiting {
            Some(true) => ("waiting", "cli-report-notification-waiting"),
            Some(false) => ("not_registered", "cli-report-notification-not-registered"),
            None => ("not_confirmed", "cli-report-notification-not-confirmed"),
        };
        let inspect = result.notification_waiting.is_none();
        if json {
            let mut result = serde_json::json!({
                "report_id": recorded.recorded_id,
                "command_id": recorded.command_id,
                "delivery_stage": stage,
            });
            if inspect {
                result["next_commands"] = serde_json::json!([recorded.inspect]);
            }
            write_json(&mut output, &SuccessReport { result }).map_err(Failure::OutputFailed)
        } else {
            write_recorded_command_result(
                &mut output,
                ("report_id", "cli-reported-short"),
                &recorded.recorded_id,
                &recorded.command_id,
                false,
                language,
            )
            .and_then(|()| {
                let label =
                    render_run_message(language, label, &[]).unwrap_or_else(|| stage.into());
                writeln!(output, "{label}").map_err(Failure::OutputFailed)?;
                if inspect {
                    writeln!(output, "next: {}", recorded.inspect)
                        .map_err(Failure::OutputFailed)?;
                }
                Ok(())
            })
        }
    };
    outcome.map_err(|failure| recorded.output_failure(failure))?;
    Ok(recorded)
}

/// Accept a recorded result as the current coordinator.
#[derive(Args)]
pub struct CloseArgs {
    #[command(flatten)]
    pub actor: MemberArgs,
    /// Select the Task by full ID or eight-digit reference, or omit it when exactly one open Task has a current Result.
    #[arg(value_name = "TASK", default_value = "", hide_default_value = true)]
    task: String,
    /// Use a caller-chosen command ID. Use the original ID to repeat the same closure.
    #[arg(
        long = "command-id",
        id = "close_command_id",
        value_name = "COMMAND_ID"
    )]
    command_id: Option<String>,
}

impl CloseArgs {
    pub fn reconcile_only(&self) -> bool {
        self.command_id.is_some() && self.task.is_empty()
    }

    pub fn prepare_request(&self) -> CloseAssignmentRequest {
        CloseAssignmentRequest {
            command_id: self
                .command_id
                .clone()
                .unwrap_or_else(|| new_command_id("close")),
            run_id: self.actor.run.clone(),
            assignment_id: self.task.clone(),
            ..Default::default()
        }
    }

    /// Render a committed closure.
    /// # Errors
    /// Returns a typed failure if the result cannot be written.
    pub fn write_result(
        output: impl Write,
        result: azami_client::CloseAssignmentResponse,
        id: String,
        inspect: String,
        json: bool,
        language: Language,
    ) -> Result<RecordedWrite, Failure> {
        let recorded = RecordedWrite {
            summary_key: "cli-task-closed",
            recorded_id: result.assignment_id,
            command_id: id,
            inspect,
        };
        write_recorded_command_result(
            output,
            ("task_id", "cli-task-closed-short"),
            &recorded.recorded_id,
            &recorded.command_id,
            json,
            language,
        )
        .map_err(|failure| recorded.output_failure(failure))?;
        Ok(recorded)
    }
}

pub fn task_completion_failure(
    error: TaskCompletionError,
    subcommand: &'static str,
    command_id: &str,
    inspect_command: String,
) -> Failure {
    match error {
        TaskCompletionError::UnresolvedInput {
            delivery_id,
            abandon_after_unix_ms,
            member_has_open_tasks,
        } => {
            let closing = subcommand == "close";
            Failure::TaskInputUnresolved {
                delivery_id,
                inspect_command,
                closing,
                abandon_after_unix_ms,
                member_has_open_tasks,
            }
        }
        TaskCompletionError::SeatingWindowOccupied { member, team } => {
            let delete_command = format!(
                "azami member delete {} --team {}",
                crate::quote_command_word(&member),
                crate::quote_command_word(&team),
            );
            Failure::SeatingWindowOccupied {
                move_command: format!(
                    "azami member move {} WINDOW --team {}",
                    crate::quote_command_word(&member),
                    crate::quote_command_word(&team),
                ),
                member,
                delete_command,
            }
        }
        TaskCompletionError::Client(error) => Failure::RunWrite {
            error,
            subcommand,
            command_id: Some(command_id.to_owned()),
            inspect_command: Some(inspect_command),
        },
    }
}

/// Cancel open work as the current coordinator.
#[derive(Args)]
pub struct CancelArgs {
    /// Select the Task by name or eight-digit reference.
    #[arg(value_name = "TASK")]
    task: String,
    /// Select the active Team by name or immutable ID.
    #[arg(
        long = "team",
        value_name = "NAME-OR-ID",
        default_value = "",
        hide_default_value = true
    )]
    run: String,
    /// Act through the verified coordinator seat.
    #[arg(skip)]
    as_member: String,
    /// Optionally record why the Task is canceled.
    #[arg(long = "reason", id = "cancel_reason", value_name = "REASON", value_parser = nonblank_reason)]
    reason: Option<String>,
    /// Use a caller-chosen command ID. Reuse it for the same cancellation.
    #[arg(
        long = "command-id",
        id = "cancel_command_id",
        value_name = "COMMAND_ID"
    )]
    command_id: Option<String>,
}

impl CancelArgs {
    pub fn member_actor(&self) -> MemberArgs {
        MemberArgs {
            run: self.run.clone(),
            as_member: self.as_member.clone(),
        }
    }

    pub fn prepare_request(&self) -> CancelAssignmentRequest {
        CancelAssignmentRequest {
            command_id: self
                .command_id
                .clone()
                .unwrap_or_else(|| new_command_id("cancel")),
            run_id: self.run.clone(),
            assignment_id: self.task.clone(),
            reason: self.reason.clone().unwrap_or_default(),
            ..Default::default()
        }
    }

    /// Render a committed cancellation and its notice state.
    /// # Errors
    /// Returns a typed failure if the result cannot be written.
    pub fn write_result(
        mut output: impl Write,
        result: azami_client::CancelAssignmentResponse,
        id: String,
        inspect: String,
        json: bool,
        language: Language,
    ) -> Result<RecordedWrite, Failure> {
        let recorded = RecordedWrite {
            summary_key: "cli-task-canceled",
            recorded_id: result.assignment_id,
            command_id: id,
            inspect,
        };
        if json {
            write_json(
                output,
                &SuccessReport {
                    result: serde_json::json!({
                        "task_id": recorded.recorded_id, "command_id": recorded.command_id,
                        "notice": result.notice.as_option().map(NoticeOutput::from)
                    }),
                },
            )
            .map_err(Failure::OutputFailed)
            .map_err(|failure| recorded.output_failure(failure))?;
            return Ok(recorded);
        }
        write_recorded_command_result(
            &mut output,
            ("task_id", "cli-task-canceled-short"),
            &recorded.recorded_id,
            &recorded.command_id,
            false,
            language,
        )
        .and_then(|()| {
            if let Some(notice) = result.notice.as_option() {
                NoticeOutput::from(notice).write(&mut output, language, true)?;
            }
            Ok(())
        })
        .map_err(|failure| recorded.output_failure(failure))?;
        Ok(recorded)
    }
}

/// Read the reports on a Task visible to the current Member.
#[derive(Args)]
pub struct TaskReportsArgs {
    #[command(flatten)]
    pub actor: MemberArgs,
    /// Select the Task by its ID.
    #[arg(value_name = "TASK", default_value = "", hide_default_value = true)]
    pub task: String,
    /// Read Report history in Ledger order.
    #[arg(long)]
    history: bool,
    /// Continue Report history with the token from the previous page.
    #[arg(long)]
    page_token: Option<String>,
}

impl TaskReportsArgs {
    /// Build the same request used for an ordinary authorized Report page.
    pub fn prepare_request(&self) -> ListAssignmentReportsRequest {
        ListAssignmentReportsRequest {
            assignment_id: self.task.clone(),
            run_id: self.actor.run.clone(),
            page_token: self.page_token.clone().unwrap_or_default(),
            latest: !self.history && self.page_token.is_none(),
            ..Default::default()
        }
    }
    pub fn first_page_command(request: &ListAssignmentReportsRequest) -> String {
        let mut command = "azami task read".to_owned();
        if !request.assignment_id.is_empty() {
            command.push(' ');
            command.push_str(&quote_command_word(&request.assignment_id));
        }
        if !request.run_id.is_empty() {
            command.push_str(" --team=");
            command.push_str(&quote_command_word(&request.run_id));
        }
        if !request.latest {
            command.push_str(" --history");
        }
        command
    }

    /// Decode the position accepted by the report read.
    ///
    /// # Errors
    /// Returns first-page guidance if a supplied token cannot be used.
    pub fn page_position(request: &ListAssignmentReportsRequest) -> Result<i64, Failure> {
        if request.page_token.is_empty() {
            return Ok(0);
        }
        request
            .page_token
            .parse::<i64>()
            .ok()
            .filter(|position| *position >= 0)
            .ok_or_else(|| Failure::InvalidTaskReportPageToken {
                restart: Self::first_page_command(request),
            })
    }

    pub fn read_failure(request: &ListAssignmentReportsRequest, error: ClientError) -> Failure {
        if error.code() == "invalid_task_report_page_token" {
            return Failure::InvalidTaskReportPageToken {
                restart: Self::first_page_command(request),
            };
        }
        let mut command = Self::first_page_command(request);
        if !error.explicitly_requires_team_actor() && !request.page_token.is_empty() {
            command.push_str(" --page-token=");
            command.push_str(&quote_command_word(&request.page_token));
        }
        Failure::TaskReportsRead { error, command }
    }

    /// Render a page of the authorized Task's recorded reports.
    ///
    /// # Errors
    ///
    /// Returns a shared CLI diagnostic if the read or output fails.
    pub async fn execute(
        self,
        client: &Client,
        output: impl Write,
        json: bool,
        language: Language,
    ) -> Result<(), Failure> {
        let request = self.prepare_request();
        let page = client
            .list_task_reports(request.clone())
            .await
            .map_err(|error| Self::read_failure(&request, error))?;
        Self::check_reply(&request, &page)?;
        write_task_reports(output, page, json, language)
    }

    /// Confirm that the server used the selected report mode.
    ///
    /// # Errors
    /// Returns a protocol incompatibility if the reply disagrees with the mode.
    pub fn check_reply(
        request: &ListAssignmentReportsRequest,
        page: &ListAssignmentReportsResponse,
    ) -> Result<(), Failure> {
        if request.latest != page.latest
            || request.latest && (page.reports.len() > 1 || !page.next_page_token.is_empty())
        {
            return Err(Self::read_failure(
                request,
                ClientError::ProtocolIncompatible,
            ));
        }
        Ok(())
    }
}

pub fn write_task_reports(
    mut output: impl Write,
    page: ListAssignmentReportsResponse,
    json: bool,
    language: Language,
) -> Result<(), Failure> {
    let next_page_token = (!page.next_page_token.is_empty()).then_some(page.next_page_token);
    if json {
        let reports = page
            .reports
            .iter()
            .map(|report| {
                serde_json::json!({
                    "task_id": report.assignment_id,
                    "report_id": report.report_id,
                    "member_id": report.member_id,
                    "kind": report_kind_name(report.kind.as_known()),
                    "sequence": report.sequence,
                    "occurred_at": report.occurred_at.as_option().map(|at| {
                        serde_json::json!({ "seconds": at.seconds, "nanos": at.nanos })
                    }),
                    "body": report.body,
                })
            })
            .collect::<Vec<_>>();
        return write_json(output, &SuccessReport {
            result: serde_json::json!({ "reports": reports, "next_page_token": next_page_token }),
        }).map_err(Failure::OutputFailed);
    }
    if page.reports.is_empty() {
        let message = render_run_message(language, "cli-task-reports-empty", &[])
            .unwrap_or_else(|| "No reports recorded.".to_owned());
        writeln!(output, "{message}").map_err(Failure::OutputFailed)?;
    }
    for report in page.reports {
        let kind = report_kind_name(report.kind.as_known());
        let key = format!("cli-task-report-kind-{kind}");
        let label = render_run_message(language, &key, &[]).unwrap_or_else(|| kind.to_owned());
        writeln!(
            output,
            "{} {} ({label})",
            escape_terminal_text(&report.report_id, false),
            escape_terminal_text(&member_display_id(&report.member_id), false)
        )
        .map_err(Failure::OutputFailed)?;
        match report.body {
            Some(body) => {
                write!(output, "{}", escape_terminal_text(&body, true))
                    .map_err(Failure::OutputFailed)?;
                if !body.ends_with('\n') {
                    writeln!(output).map_err(Failure::OutputFailed)?;
                }
            }
            None => {
                let message = render_run_message(language, "cli-task-report-no-body", &[])
                    .unwrap_or_else(|| "Report body is unavailable.".to_owned());
                writeln!(output, "{message}").map_err(Failure::OutputFailed)?;
            }
        }
    }
    if let Some(token) = next_page_token {
        let token = quote_command_word(&token);
        let message = render_run_message(
            language,
            "cli-task-reports-more",
            &[("token", MessageValue::Text(&token))],
        )
        .unwrap_or_else(|| format!("--page-token={token}"));
        writeln!(output, "{message}").map_err(Failure::OutputFailed)?;
    }
    Ok(())
}

/// Escape terminal controls while preserving printable text and shell quotes.
#[must_use]
pub fn escape_terminal_text(text: &str, preserve_layout: bool) -> String {
    let mut escaped = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if preserve_layout && ch == '\r' && chars.peek() == Some(&'\n') {
            continue;
        }
        let bidi_control = matches!(
            ch,
            '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
        );
        if bidi_control || (ch.is_control() && !(preserve_layout && matches!(ch, '\n' | '\t'))) {
            escaped.extend(ch.escape_default());
        } else {
            escaped.push(ch);
        }
    }
    escaped
}

fn report_kind_name(kind: Option<ReportKind>) -> &'static str {
    match kind {
        Some(ReportKind::Progress) => "progress",
        Some(ReportKind::Result) => "result",
        _ => "unknown",
    }
}

/// Acknowledged Formation write retained until the executable publishes its result.
#[derive(Debug)]
pub struct RecordedWrite {
    summary_key: &'static str,
    recorded_id: String,
    command_id: String,
    inspect: String,
}

impl RecordedWrite {
    pub fn output_failure(&self, failure: Failure) -> Failure {
        match failure {
            Failure::OutputFailed(error) => Failure::RecordedOutput {
                summary_key: self.summary_key,
                recorded_id: self.recorded_id.clone(),
                command_id: self.command_id.clone(),
                inspect: self.inspect.clone(),
                error,
            },
            failure => failure,
        }
    }
}

pub(crate) fn task_display_id(id: &str) -> std::borrow::Cow<'_, str> {
    azami_formation::ShortReference::from_task_id(id)
        .map_or_else(|| id.into(), |reference| reference.to_string().into())
}
pub(crate) fn member_display_id(id: &str) -> std::borrow::Cow<'_, str> {
    azami_formation::ShortReference::from_member_id(id)
        .map_or_else(|| id.into(), |reference| reference.to_string().into())
}
fn write_recorded_command_result(
    mut output: impl Write,
    (field, message_key): (&str, &str),
    recorded_id: &str,
    command_id: &str,
    json: bool,
    language: Language,
) -> Result<(), Failure> {
    if json {
        return write_json(
            output,
            &SuccessReport {
                result: std::collections::BTreeMap::from([
                    (field, recorded_id),
                    ("command_id", command_id),
                ]),
            },
        )
        .map_err(Failure::OutputFailed);
    }
    let text_id = if field == "task_id" {
        task_display_id(recorded_id)
    } else {
        recorded_id.into()
    };
    let values = [
        ("id", MessageValue::Text(&text_id)),
        ("command", MessageValue::Text(command_id)),
    ];
    let message = render_run_message(language, message_key, &values)
        .unwrap_or_else(|| format!("{recorded_id} ({command_id})"));
    writeln!(output, "{message}").map_err(Failure::OutputFailed)
}

#[derive(Clone, Args)]
pub struct InboxArgs {
    #[command(flatten)]
    pub actor: MemberArgs,
    /// Continue with a cursor returned by the previous page for the same seat.
    #[arg(long)]
    after: Option<String>,
    /// Include closed and canceled Tasks and their history.
    #[arg(long)]
    pub all: bool,
}

fn valid_task_list_cursor_format(cursor: &str) -> bool {
    cursor
        .strip_prefix("v1:")
        .and_then(|cursor| cursor.split_once(':'))
        .is_some_and(|(scope, sequence)| {
            scope.len() == 64
                && scope
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
                && sequence.len() <= 19
                && sequence.bytes().all(|byte| byte.is_ascii_digit())
                && sequence.parse::<i64>().is_ok_and(|sequence| sequence > 0)
        })
}

fn inbox_command(team: &str, all: bool) -> String {
    let mut command = "azami task list".to_owned();
    if !team.is_empty() {
        command.push_str(&format!(" --team={}", quote_command_word(team)));
    }
    if all {
        command.push_str(" --all");
    }
    command
}

impl InboxArgs {
    /// The opaque cursor from the previous page for this seat.
    pub fn cursor(&self) -> Option<&str> {
        self.after.as_deref()
    }

    pub fn start_command(&self) -> String {
        self.team_command(&self.actor.run)
    }

    /// Preserve the selected view when continuing a resolved Team context.
    pub fn team_command(&self, team: &str) -> String {
        inbox_command(team, self.all)
    }

    /// Check the cursor format and Team selection before opening a connection.
    /// The server checks whether the cursor belongs to the active seat.
    pub fn validate_continuation(&self) -> Result<(), Failure> {
        if let Some(cursor) = &self.after
            && (self.actor.run.is_empty() || !valid_task_list_cursor_format(cursor))
        {
            return Err(Failure::InvalidTaskListCursor {
                restart: self.start_command(),
            });
        }
        Ok(())
    }

    /// Render the same inbox representation regardless of the entry route.
    pub fn render_page(
        page: azami_client::ReadInboxResponse,
        restart: &str,
        all: bool,
        continuing: bool,
        mut output: impl Write,
        json: bool,
        language: Language,
    ) -> Result<(), Failure> {
        if json {
            let entries = page.entries.iter().map(|entry| {
                let receipts = entry
                    .delivery_receipts
                    .iter()
                    .map(ReceiptOutput::from)
                    .collect::<Vec<_>>();
                serde_json::json!({
                    "sequence": entry.sequence,
                    "cursor": entry.cursor,
                    "task_id": entry.assignment_id,
                    "kind": entry.kind.to_i32(),
                    "command_id": entry.command_id,
                    "summary": entry.summary,
                    "status": entry.task_status,
                    "assignee_member_id": entry.assignee_member_id,
                    "touching": entry.touching,
                    "acceptance": entry.acceptance,
                    "delivery_receipts": receipts,
                    "cancellation_notices": entry.cancellation_notices.iter().map(NoticeOutput::from).collect::<Vec<_>>(),
                    "delivery_recovery": entry.delivery_recovery.iter().map(RecoveryOutput::from).collect::<Vec<_>>(),
                    "delivery_deferral": entry.delivery_deferral.as_option().map(DeliveryNoticeOutput::from),
                    "pending_delivery": entry.pending_delivery.as_option().map(DeliveryNoticeOutput::from),
                    "delivery_abandonment": entry.delivery_abandonment.as_option().map(DeliveryNoticeOutput::from),
                    "task_cancellation": entry.assignment_cancellation.as_option().map(CancellationOutput::from),
                })
            }).collect::<Vec<_>>();
            return write_json(output, &SuccessReport {
                result: serde_json::json!({ "entries": entries, "next_after": page.next_cursor }),
            }).map_err(Failure::OutputFailed);
        }
        let heading = |key, fallback: &str| {
            render_run_message(language, key, &[]).unwrap_or_else(|| fallback.to_owned())
        };
        if !all && page.entries.is_empty() {
            let empty = if continuing {
                heading(
                    "cli-task-list-continuation-empty",
                    "No open Tasks after this cursor. Remove --after to start from the beginning.",
                )
            } else {
                heading("cli-task-list-empty", "No open Tasks.")
            };
            writeln!(output, "{empty}").map_err(Failure::OutputFailed)?;
        }
        for entry in page.entries {
            let label = match entry.task_status.as_str() {
                "open" => Some(("cli-task-list-open", "Open")),
                "result_submitted" => Some(("cli-task-list-result", "Result submitted")),
                "closed" => Some(("cli-task-list-closed", "Closed")),
                "canceled" => Some(("cli-task-list-canceled", "Canceled")),
                _ => None,
            }
            .filter(|_| !entry.summary.is_empty());
            if let Some((key, fallback)) = label {
                let status = heading(key, fallback);
                writeln!(
                    output,
                    "{} {} [{status}] {} {}",
                    entry.sequence,
                    escape_terminal_text(&task_display_id(&entry.assignment_id), false),
                    escape_terminal_text(&member_display_id(&entry.assignee_member_id), false),
                    escape_terminal_text(&entry.summary, false),
                )
                .map_err(Failure::OutputFailed)?;
                if !all {
                    for recovery in &entry.delivery_recovery {
                        if recovery.state != "recovered" {
                            RecoveryOutput::from(recovery).write(&mut output, language, true)?;
                        }
                    }
                    continue;
                }
            }
            for notice in &entry.cancellation_notices {
                NoticeOutput::from(notice).write(&mut output, language, true)?;
            }
            for recovery in &entry.delivery_recovery {
                RecoveryOutput::from(recovery).write(&mut output, language, true)?;
            }
            let cancellation = entry.assignment_cancellation.as_option();
            if entry.kind.as_known() == Some(InboxEntryKind::AssignmentCanceled)
                && cancellation.is_some()
            {
                write!(output, "{} ", entry.sequence).map_err(Failure::OutputFailed)?;
            } else if label.is_none() {
                writeln!(
                    output,
                    "{} {}: {}",
                    entry.sequence, entry.assignment_id, entry.summary
                )
                .map_err(Failure::OutputFailed)?;
            }
            if let Some(cancellation) = cancellation {
                CancellationOutput::from(cancellation).write(&mut output, language)?;
            }
            write_inbox_conditions(&mut output, language, &entry.touching, &entry.acceptance)?;
            for notice in [
                entry
                    .pending_delivery
                    .as_option()
                    .map(DeliveryNoticeOutput::from),
                entry
                    .delivery_deferral
                    .as_option()
                    .map(DeliveryNoticeOutput::from),
                entry
                    .delivery_abandonment
                    .as_option()
                    .map(DeliveryNoticeOutput::from),
            ]
            .into_iter()
            .flatten()
            {
                notice.write(&mut output, language)?;
            }
            for receipt in &entry.delivery_receipts {
                ReceiptOutput::from(receipt).write(&mut output, language)?;
            }
        }
        if let Some(after) = page.next_cursor {
            let command = format!("{restart} --after={}", quote_command_word(&after));
            let message = render_run_message(
                language,
                "cli-inbox-more",
                &[("command", MessageValue::Text(&command))],
            )
            .unwrap_or(command);
            writeln!(output, "{message}").map_err(Failure::OutputFailed)?;
        }
        if !all {
            let history = heading(
                "cli-task-list-history",
                "Use --all to include closed and canceled Tasks.",
            );
            writeln!(output, "{history}").map_err(Failure::OutputFailed)?;
        }
        Ok(())
    }
}

fn write_inbox_conditions(
    mut output: impl Write,
    language: Language,
    touching: &[String],
    acceptance: &[String],
) -> Result<(), Failure> {
    for (conditions, key, fallback) in [
        (touching, "cli-inbox-allowed-paths", "Allowed paths:"),
        (acceptance, "cli-inbox-acceptance", "Acceptance criteria:"),
    ] {
        if conditions.is_empty() {
            continue;
        }
        let heading = render_run_message(language, key, &[]).unwrap_or_else(|| fallback.into());
        writeln!(output, "  {heading}").map_err(Failure::OutputFailed)?;
        for condition in conditions {
            // Do not let control characters interrupt the terminal's item layout.
            let escaped;
            let condition = if condition.chars().any(char::is_control) {
                escaped = condition.escape_debug().to_string();
                &escaped
            } else {
                condition
            };
            writeln!(output, "    - {condition}").map_err(Failure::OutputFailed)?;
        }
    }
    Ok(())
}

/// An add-only Role selection with an optional exact window label.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MemberAddition {
    role: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    target: Option<(String, String, String, Option<String>)>,
    #[serde(skip)]
    creates_role: bool,
}

impl FromStr for MemberAddition {
    type Err = &'static str;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let (role, label) = match value.split_once('@') {
            Some((role, label)) if !label.trim().is_empty() => (role, label),
            Some(_) => return Err("Expected a window label after @"),
            None => (value, ""),
        };
        if role.trim().is_empty() {
            return Err("Expected a nonempty Role");
        }
        Ok(Self {
            role: role.into(),
            label: label.into(),
            target: None,
            creates_role: false,
        })
    }
}

impl MemberAddition {
    /// Bind a Picker addition to its confirmed target, independent of its label.
    pub fn for_confirmed_target(role: String, target: &SeatTarget) -> Self {
        Self {
            role,
            label: String::new(),
            target: Some((
                target.node_id.clone(),
                target.pane_id.clone(),
                target.session_id.clone(),
                target.window_id.clone(),
            )),
            creates_role: false,
        }
    }

    /// Select a Role to create as part of the add-only command.
    #[must_use]
    pub fn new_role(mut self) -> Self {
        self.creates_role = true;
        self
    }
}

/// Add-only operation using the Stage 1 intent and ID contract.
struct MemberAddArgs {
    actor: MemberArgs,
    additions: Vec<MemberAddition>,
    command_id: Option<String>,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
struct AddedMember {
    role_id: String,
    member_id: String,
    node_id: String,
    pane_id: String,
    #[serde(skip)]
    awaiting_conversation: bool,
}

/// Derive the allocation ID used by the add-only seating protocol.
pub fn added_member_id(command: &str, index: usize, role: &str) -> String {
    use sha2::{Digest, Sha256};
    let input = serde_json::json!(["member-add-v2", command, index, role]).to_string();
    format!("member-{}", hex::encode(Sha256::digest(input.as_bytes())))
}

/// Encode an add-only intent for existing Roles.
pub fn member_add_intent(actor: &MemberArgs, additions: &[MemberAddition]) -> Vec<u8> {
    use azami_client::SeatingIntentVersion;

    let intent = if additions.first().is_some_and(|item| item.creates_role) {
        serde_json::json!([
            SeatingIntentVersion::NewRoles as u8,
            "member-add",
            actor.run,
            additions
        ])
    } else {
        serde_json::json!([
            SeatingIntentVersion::ExistingRoles as u8,
            "member-add",
            actor.run,
            "member",
            &actor.as_member,
            additions
        ])
    };
    intent.to_string().into_bytes()
}

/// Assemble an add-only write after every target has been resolved.
pub fn member_add_request(
    actor: &MemberArgs,
    command: String,
    revision: String,
    intent: Vec<u8>,
    seats: Vec<SeatAdd>,
) -> ApplySeatingPlanRequest {
    ApplySeatingPlanRequest {
        run_id: actor.run.clone(),
        command_id: command,
        changes: seats
            .into_iter()
            .map(|seat| SeatingChange {
                action: seat.into(),
                ..Default::default()
            })
            .collect(),
        seating_plan_revision: revision,
        seating_intent: Some(intent),
        ..Default::default()
    }
}

/// The original authority and inputs used to look up an add-only seating command.
pub struct MemberAddRecovery<'a> {
    pub actor: &'a MemberArgs,
    pub additions: &'a [MemberAddition],
    pub command_id: &'a str,
}

impl MemberAddRecovery<'_> {
    fn retry_command(&self) -> String {
        let mut command = format!(
            "azami member add --team={} --command-id={}",
            quote_command_word(&self.actor.run),
            quote_command_word(self.command_id),
        );
        for item in self.additions {
            let pair = if item.label.is_empty() {
                quote_command_word(&item.role)
            } else {
                quote_command_word(&format!("{}@{}", item.role, item.label))
            };
            if item.creates_role {
                command.push_str(&format!(" --new-role={pair}"));
            } else {
                command.push_str(&format!(" {pair}"));
            }
        }
        command
    }

    /// Inspect an unknown result before resolving any explicitly selected window again.
    pub fn failure(&self, error: ClientError) -> Failure {
        let failure = run_write_failure(error, "member-add", self.command_id, &self.actor.run);
        if self
            .additions
            .iter()
            .any(|item| item.target.is_some() || !item.label.is_empty())
        {
            failure
        } else {
            failure.with_same_command_retry(self.retry_command(), false)
        }
    }

    /// Look up the original command without resolving current panes or writing seats.
    pub fn confirmed(&self, view: &ReadPickerViewResponse) -> Result<bool, Failure> {
        if view.committed_seating_run_id.is_none() {
            return Ok(false);
        }
        self.recorded_additions(view)
            .map(|_| true)
            .ok_or_else(|| self.failure(ClientError::OutcomeUnknown))
    }

    fn additions_from_seats(&self, seats: &[azami_client::PickerSeat]) -> Option<Vec<AddedMember>> {
        self.additions
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let member_id = added_member_id(self.command_id, index, &item.role);
                let seat = seats
                    .iter()
                    .find(|seat| seat.member_id == member_id && seat.role_id == item.role)?;
                Some(AddedMember {
                    role_id: item.role.clone(),
                    member_id,
                    node_id: seat.node_id.clone(),
                    pane_id: seat.pane_id.clone(),
                    awaiting_conversation: seat.session_id.is_empty(),
                })
            })
            .collect()
    }

    fn recorded_additions(&self, view: &ReadPickerViewResponse) -> Option<Vec<AddedMember>> {
        if view.committed_seating_run_id.as_deref() != Some(self.actor.run.as_str()) {
            return None;
        }
        self.additions_from_seats(&view.seating.as_option()?.seats)
    }
}

impl MemberAddArgs {
    fn intent(&self) -> Result<Vec<u8>, Failure> {
        let invalid = || Failure::InvalidSeatingSelection {
            subcommand: "member-add",
        };
        if self.additions.is_empty() {
            return Err(invalid());
        }
        let mut roles = std::collections::BTreeSet::new();
        let mut labels = std::collections::BTreeSet::new();
        if self
            .additions
            .iter()
            .any(|item| !roles.insert(&item.role) || !labels.insert(&item.label))
        {
            return Err(invalid());
        }
        // Stage 1 deliberately uses a new intent version. Actor identity is
        // verified before this envelope is constructed, never selected by argv.
        let intent = member_add_intent(&self.actor, &self.additions);
        if intent.len() > 64 * 1024 {
            return Err(invalid());
        }
        Ok(intent)
    }

    fn recovery<'a>(&'a self, id: &'a str) -> MemberAddRecovery<'a> {
        MemberAddRecovery {
            actor: &self.actor,
            additions: &self.additions,
            command_id: id,
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "shared seating input and rendering"
    )]
    async fn execute_in_view(
        self,
        entry: azami_client::formation_entry::PreparedFormationEntry,
        view: ReadPickerViewResponse,
        id: String,
        intent: Vec<u8>,
        output: impl Write,
        json: bool,
        language: Language,
    ) -> Result<(), Failure> {
        let seating = view
            .seating
            .as_option()
            .ok_or(Failure::MemberConnection(ClientError::ProtocolIncompatible))?;
        let creates_role = self.additions[0].creates_role;
        let recovery = self.recovery(&id);
        let unknown = || recovery.failure(ClientError::OutcomeUnknown);
        let added = if view.committed_seating_run_id.is_some() {
            recovery.recorded_additions(&view).ok_or_else(unknown)?
        } else {
            if self.command_id.is_some() && self.additions.iter().any(|item| item.label.is_empty())
            {
                return Err(unknown());
            }
            let selections = self.additions.iter().enumerate().map(|(index, item)| {
                let known = seating.role_ids.contains(&item.role);
                if creates_role {
                    if known {
                        return Err(Failure::MemberAddRoleExists);
                    }
                } else {
                    let inspect = || self.actor.status_command();
                    if !known {
                        return Err(Failure::MemberAddRoleUnknown { inspect: inspect() });
                    }
                    if seating.seats.iter().any(|seat| seat.role_id == item.role) {
                        return Err(Failure::MemberAddRoleOccupied { inspect: inspect() });
                    }
                }
                Ok(SeatSelection {
                    role: item.role.clone(),
                    member: added_member_id(&id, index, &item.role),
                    label: item.label.clone(),
                })
            });
            let additions = resolve_seat_batch(selections, &view, "member-add", None)?;
            let result = apply_prepared_seating(
                entry,
                member_add_request(
                    &self.actor,
                    id.clone(),
                    seating.seating_plan_revision.clone(),
                    intent,
                    additions,
                ),
            )
            .await
            .map_err(|error| match error {
                TaskCompletionError::Client(error) => recovery.failure(error),
                error => {
                    task_completion_failure(error, "member-add", &id, self.actor.status_command())
                }
            })?;
            if result.run_id != self.actor.run {
                return Err(Failure::MemberConnection(ClientError::ProtocolIncompatible));
            }
            if result.added_seats.len() != self.additions.len() {
                return Err(unknown());
            }
            recovery
                .additions_from_seats(&result.added_seats)
                .ok_or_else(unknown)?
        };
        if json {
            return write_json(output, &SuccessReport { result: serde_json::json!({"team_id":self.actor.run,"command_id":id,"added":added}) }).map_err(Failure::OutputFailed);
        }
        write_added_members(output, language, &self.actor.run, &id, &added)
    }
}

fn write_added_members(
    mut output: impl Write,
    language: Language,
    run: &str,
    id: &str,
    added: &[AddedMember],
) -> Result<(), Failure> {
    let message = render_run_message(
        language,
        "cli-member-added",
        &[("count", MessageValue::Text(&added.len().to_string()))],
    )
    .unwrap_or_else(|| format!("Added {} Members", added.len()));
    writeln!(
        output,
        "{message}\nTeam: {}\nCommand: {}\nrole_id\tmember_id\tnode_id\tpane_id",
        run.escape_debug(),
        id.escape_debug()
    )
    .map_err(Failure::OutputFailed)?;
    for seat in added {
        writeln!(
            output,
            "{}\t{}\t{}\t{}",
            seat.role_id.escape_debug(),
            seat.member_id,
            seat.node_id.escape_debug(),
            seat.pane_id.escape_debug()
        )
        .map_err(Failure::OutputFailed)?;
    }
    let waiting = added
        .iter()
        .filter(|seat| seat.awaiting_conversation)
        .map(|seat| seat.role_id.escape_debug().to_string())
        .collect::<Vec<_>>()
        .join(", ");
    if !waiting.is_empty()
        && let Some(message) = render_run_message(
            language,
            "cli-member-added-awaiting-conversation",
            &[("roles", MessageValue::Text(&waiting))],
        )
    {
        writeln!(output, "{message}").map_err(Failure::OutputFailed)?;
    }
    Ok(())
}

/// A desired seat identified by a Role, Member, and exact observed pane label.
#[derive(Debug, Clone)]
pub struct SeatSelection {
    role: String,
    member: String,
    label: String,
}

#[derive(Debug, thiserror::Error)]
pub enum SeatSelectionError {
    #[error("Expected ROLE=MEMBER@LABEL")]
    Invalid,
    #[error("Member ID self or coordinator is reserved; choose another Member ID")]
    ReservedMember,
}

impl FromStr for SeatSelection {
    type Err = SeatSelectionError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let (role, selection) = value.split_once('=').ok_or(SeatSelectionError::Invalid)?;
        let (member, label) = selection
            .split_once('@')
            .ok_or(SeatSelectionError::Invalid)?;
        if [role, member, label]
            .iter()
            .any(|part| part.trim().is_empty())
        {
            return Err(SeatSelectionError::Invalid);
        }
        if azami_formation::is_reserved_member_id(member) {
            return Err(SeatSelectionError::ReservedMember);
        }
        Ok(Self {
            role: role.into(),
            member: member.into(),
            label: label.into(),
        })
    }
}

impl SeatSelection {
    fn resolve(
        self,
        view: &ReadPickerViewResponse,
        subcommand: &'static str,
        allow_window_only: bool,
    ) -> Result<SeatAdd, Failure> {
        let target = if self.label.is_empty() {
            let mut candidates = unseated_targets(view);
            let Some((first, target)) = candidates.next() else {
                return Err(Failure::MemberAddNoEligibleWindow);
            };
            if let Some((second, _)) = candidates.next() {
                let candidates = [first, second]
                    .into_iter()
                    .chain(candidates.map(|(pane, _)| pane))
                    .map(|entry| {
                        format!(
                            "{} | {} | {}",
                            entry.node_id.escape_debug(),
                            entry.pane.pane_id.escape_debug(),
                            entry
                                .pane
                                .label
                                .as_deref()
                                .unwrap_or_default()
                                .escape_debug(),
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                return Err(Failure::MemberAddAmbiguousWindow { candidates });
            }
            target
        } else {
            target_by_label(view, &self.label, allow_window_only).map_err(|error| match error {
                TargetSelectionError::Invalid => Failure::InvalidSeatingSelection { subcommand },
                TargetSelectionError::IdentityPending => Failure::SeatingIdentityPending {
                    subcommand,
                    seats: format!(
                        "“{}” @ “{}”",
                        escape_terminal_text(&self.role, false),
                        escape_terminal_text(&self.label, false)
                    ),
                },
                TargetSelectionError::Stale => Failure::SeatingObservationStale { subcommand },
                TargetSelectionError::SharedServerDisconnected => {
                    Failure::SeatingSharedServerDisconnected
                }
            })?
        };
        let session_id = target.session_id.unwrap_or_default();
        let binding_revision = target
            .binding_revision
            .ok_or(Failure::InvalidSeatingSelection { subcommand })?;
        Ok(SeatAdd {
            role_id: self.role,
            member_id: self.member,
            target: SeatTarget {
                node_id: target.node_id,
                pane_id: target.pane_id,
                session_id,
                window_id: target.window_id,
                binding_revision,
                ..Default::default()
            }
            .into(),
            ..Default::default()
        })
    }
}

fn resolve_seat_batch(
    seats: impl IntoIterator<Item = Result<SeatSelection, Failure>>,
    view: &ReadPickerViewResponse,
    subcommand: &'static str,
    coordinator: Option<&str>,
) -> Result<Vec<SeatAdd>, Failure> {
    use std::collections::BTreeSet;

    let invalid = || Failure::InvalidSeatingSelection { subcommand };
    let mut ready = Vec::new();
    let mut pending = Vec::new();
    let mut first_error = None;
    let mut labels = BTreeSet::new();
    let mut panes = BTreeSet::new();
    for selection in seats {
        let seat = selection.and_then(|seat| {
            if !labels.insert(seat.label.clone()) {
                return Err(invalid());
            }
            let allow_window_only = coordinator != Some(seat.role.as_str());
            let seat = seat.resolve(view, subcommand, allow_window_only)?;
            if !panes.insert((seat.target.node_id.clone(), seat.target.pane_id.clone())) {
                return Err(invalid());
            }
            Ok(seat)
        });
        match seat {
            Ok(seat) => ready.push(seat),
            Err(Failure::SeatingIdentityPending { seats, .. }) => pending.push(seats),
            Err(error) => {
                first_error.get_or_insert(error);
            }
        }
    }
    if let Some(error) = first_error {
        return Err(error);
    }
    if !pending.is_empty() {
        return Err(Failure::SeatingIdentityPending {
            subcommand,
            seats: pending.join(", "),
        });
    }
    Ok(ready)
}

/// A move that preserves the current Member and session of the source Role.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReseatSelection {
    source: String,
    destination: String,
}

impl FromStr for ReseatSelection {
    type Err = &'static str;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let invalid = "Expected ROLE=MEMBER";
        let (destination, source) = value.split_once('=').ok_or(invalid)?;
        if source.trim().is_empty() || destination.trim().is_empty() {
            return Err(invalid);
        }
        Ok(Self {
            source: source.into(),
            destination: destination.into(),
        })
    }
}

impl ReseatSelection {
    pub(crate) fn member_to_role(source: String, destination: String) -> Self {
        Self {
            source,
            destination,
        }
    }

    fn resolve(
        self,
        view: &ReadPickerViewResponse,
        seat: &PickerSeat,
        subcommand: &'static str,
    ) -> Result<SeatReseat, Failure> {
        // Resolve the existing binding by identity, even if its display label changed.
        let binding_revision = view
            .panes
            .iter()
            .find_map(|observation| {
                let pane = observation.pane.as_option()?;
                let session = pane.session.as_option()?;
                if observation.node_id != seat.node_id
                    || pane.pane_id != seat.pane_id
                    || session.session_id != seat.session_id
                {
                    return None;
                }
                observed_target(observation)?.binding_revision
            })
            .ok_or(Failure::InvalidSeatingSelection { subcommand })?;
        Ok(SeatReseat {
            source_role_id: seat.role_id.clone(),
            destination_role_id: self.destination,
            member_id: seat.member_id.clone(),
            target: SeatTarget {
                node_id: seat.node_id.clone(),
                pane_id: seat.pane_id.clone(),
                session_id: seat.session_id.clone(),
                window_id: None,
                binding_revision,
                ..Default::default()
            }
            .into(),
            ..Default::default()
        })
    }
}

#[derive(Debug, Subcommand)]
pub enum RunSubcommand {
    /// List active Teams visible to the current window.
    List(crate::team_directory::ListArgs),
    /// Inspect the current state of a Team.
    #[command(name = "show")]
    Status {
        /// Select the active Team by name or immutable ID.
        #[arg(value_name = "NAME-OR-ID")]
        run: Option<String>,
        /// Select a Member context verified by the local Worker.
        #[arg(skip)]
        as_member: Option<String>,
    },
    /// Create a Team with its initial seating.
    #[command(name = "create")]
    Start {
        /// An active Team name.
        #[arg(value_name = "NAME")]
        name: String,
        /// Select the source Team by name or ID for a Member follow-on.
        #[arg(long = "team", value_name = "NAME-OR-ID")]
        run: Option<String>,
        /// Act as a verified Member; omit the value to discover the seat.
        #[arg(skip)]
        as_member: Option<String>,
        /// Read the Formation definition from this TOML file.
        #[arg(long, value_name = "FILE")]
        formation: Option<PathBuf>,
        /// Seat a Member in a Role at a unique current pane label. Repeat for each initial seat.
        #[arg(long = "seat", value_name = "ROLE=MEMBER@LABEL")]
        seats: Vec<SeatSelection>,
        /// Use a caller-chosen command ID.
        #[arg(long)]
        command_id: Option<String>,
    },
    /// Rename a Team.
    Rename {
        /// Select a Team by name, eight-digit reference, or ID.
        #[arg(value_name = "NAME-OR-ID")]
        run: Option<String>,
        #[arg(skip)]
        as_member: Option<String>,
        /// The new Team name.
        #[arg(long, value_name = "NAME")]
        name: String,
        /// Keep this Command ID for recovery.
        #[arg(long)]
        command_id: Option<String>,
    },
    /// Internal atomic membership operation; exposed through Member verbs.
    #[command(skip)]
    Seat {
        run: Option<String>,
        as_member: Option<String>,
        seats: Vec<SeatSelection>,
        add: Vec<MemberAddition>,
        vacate: Vec<String>,
        reseat: Vec<ReseatSelection>,
        command_id: Option<String>,
    },
    /// Close a Team that satisfies the lifecycle's closure conditions.
    #[command(name = "close")]
    End {
        /// Select a Team by name, eight-digit reference, or ID.
        #[arg(value_name = "NAME-OR-ID", required = true)]
        run: Option<String>,
        /// Act as a verified Member; omit the value to discover the seat.
        #[arg(skip)]
        as_member: Option<String>,
        /// Reuse the original command ID when retrying the same operation.
        #[arg(long)]
        command_id: Option<String>,
    },
}

/// Render the restricted Member inventory.
pub fn write_member_panes(
    view: &azami_client::ListMemberPanesResponse,
    mut output: impl Write,
    node: Option<&str>,
    json: bool,
    language: Language,
) -> Result<(), Failure> {
    #[derive(Serialize)]
    struct Pane<'a> {
        node_id: &'a str,
        pane_id: &'a str,
        label: Option<&'a str>,
        freshness: &'static str,
        eligible: bool,
        seating: Seating,
    }
    let panes: Vec<_> = view
        .panes
        .iter()
        .filter(|pane| node.is_none_or(|node| pane.node_id == node))
        .map(|pane| {
            let seating =
                Seating::from_member(pane, if json { Language::English } else { language });
            Pane {
                node_id: &pane.node_id,
                pane_id: &pane.pane_id,
                label: pane.label.as_deref(),
                eligible: pane.eligible,
                freshness: match pane.freshness.as_known() {
                    Some(ObservationFreshness::Current) => "current",
                    Some(ObservationFreshness::Stale) => "stale",
                    _ => "unavailable",
                },
                seating,
            }
        })
        .collect();
    if json {
        return write_json(
            output,
            &SuccessReport {
                result: serde_json::json!({"panes": panes}),
            },
        )
        .map_err(Failure::OutputFailed);
    }
    writeln!(
        output,
        "node_id\tpane_id\tlabel\tfreshness\tseating\tguidance\tnext_commands"
    )
    .map_err(Failure::OutputFailed)?;
    for pane in panes {
        writeln!(
            output,
            "{}\t{}\t{}\t{}\t{}\t{}\t{}",
            pane.node_id.escape_debug(),
            pane.pane_id.escape_debug(),
            pane.label.unwrap_or_default().escape_debug(),
            pane.freshness,
            pane.seating.status.code(),
            pane.seating.guidance.as_deref().unwrap_or_default(),
            pane.seating.next_commands.join("; ")
        )
        .map_err(Failure::OutputFailed)?;
    }
    Ok(())
}

impl RunSubcommand {
    /// Convert explicit authority mode into internal execution context.
    pub(crate) fn normalize_authority(&mut self) -> Result<(), Failure> {
        match self {
            Self::Rename {
                run: None,
                command_id: Some(_),
                ..
            } => Err(Failure::InvalidArguments),
            Self::Status { as_member, .. }
            | Self::Start { as_member, .. }
            | Self::End { as_member, .. }
            | Self::Rename { as_member, .. }
            | Self::Seat { as_member, .. } => {
                *as_member = Some(String::new());
                Ok(())
            }
            Self::List(_) => Ok(()),
        }
    }

    /// Resolve actor intent before looking up any credentials.
    pub fn member_actor(&self) -> Option<MemberArgs> {
        match self {
            Self::Status { run, as_member, .. }
            | Self::Start { run, as_member, .. }
            | Self::Seat { run, as_member, .. }
            | Self::End { run, as_member, .. }
            | Self::Rename { run, as_member, .. } => as_member.as_ref().map(|member| MemberArgs {
                run: run.clone().unwrap_or_default(),
                as_member: member.clone(),
            }),
            Self::List(_) => None,
        }
    }
    /// Store verified omitted selectors, keeping the selected mode unchanged.
    pub fn set_member_actor(&mut self, actor: &MemberArgs) {
        match self {
            Self::Status { run, as_member, .. }
            | Self::Start { run, as_member, .. }
            | Self::Seat { run, as_member, .. }
            | Self::End { run, as_member, .. }
            | Self::Rename { run, as_member, .. } => {
                *run = Some(actor.run.clone());
                *as_member = Some(actor.as_member.clone());
            }
            Self::List(_) => {}
        }
    }
    /// Validate a proposed Team name before opening a connection.
    pub fn validate_proposed_name(&self) -> Result<(), Failure> {
        let (name, subcommand) = match self {
            Self::Start {
                name,
                formation,
                seats,
                ..
            } => {
                if formation.is_none() && !seats.is_empty() {
                    return Err(Failure::TeamCreateSeatsWithoutFormation);
                }
                (name, "start")
            }
            Self::Rename { name, .. } => (name, "rename"),
            _ => return Ok(()),
        };
        azami_formation::TeamName::parse(name)
            .map(|_| ())
            .map_err(|_| Failure::TeamNameInvalid { subcommand })
    }

    /// Execute an enrolled create, or inspect an explicit prior command before selecting authority.
    ///
    /// # Errors
    /// Returns invalid input, observation, authentication, ledger or output errors.
    pub async fn execute_enrolled_create(
        &self,
        client: &Client,
        binding: (&str, &str),
        reconcile_only: bool,
        output: impl Write,
        json: bool,
        language: Language,
    ) -> Result<Option<RecordedWrite>, Failure> {
        let Self::Start {
            run: None,
            name,
            formation,
            seats,
            command_id,
            ..
        } = self
        else {
            return Ok(None);
        };
        if reconcile_only && command_id.is_none() {
            return Ok(None);
        }
        self.validate_proposed_name()?;
        let formation_toml = initial_formation(name, formation.as_deref())?;
        let definition = azami_formation::FormationDefinition::from_toml(&formation_toml)
            .map_err(Failure::InvalidFormation)?;
        let canonical_seats = seats
            .iter()
            .map(|seat| (&seat.role, &seat.member, &seat.label))
            .collect::<Vec<_>>();
        let id = command_id.clone().unwrap_or_else(enrolled_create_id);
        let run = start_run_id(&id);
        let failure = |error| run_write_failure(error, "start", &id, &run);
        let source = enrolled_create_source(binding, &(name, &formation_toml, canonical_seats))?;
        let result = if reconcile_only {
            let Some(result) = lookup_enrolled_create(client, &source, &id)
                .await
                .map_err(failure)?
            else {
                return Ok(None);
            };
            result
        } else {
            let view = read_enrolled_panes(client, &source)
                .await
                .map_err(|error| match error {
                    ClientError::MemberBinding(
                        azami_client::MemberBindingFailure::ObservationUnavailable(_),
                    ) => Failure::MemberConnection(error),
                    _ => failure(error),
                })?;
            let initial_seats = resolve_initial_seats(
                seats.clone(),
                &definition,
                &view,
                Some((None, binding.0, binding.1)),
            )?;
            let communication = crate::formation_communication_tag(None, language);
            submit_enrolled_create(
                client,
                source,
                &id,
                name,
                formation_toml,
                initial_seats,
                &communication,
            )
            .await
            .map_err(failure)?
        };
        let recorded = RecordedWrite {
            summary_key: "cli-run-started",
            recorded_id: result.run_id,
            command_id: id,
            inspect: status_command(&run),
        };
        write_created_team_result(
            output,
            &recorded.recorded_id,
            &result.team_name,
            &recorded.command_id,
            json,
            language,
            formation.is_none(),
        )
        .map_err(|error| recorded.output_failure(error))?;
        Ok(Some(recorded))
    }

    /// Start a follow-on Team through its verified coordinator.
    pub async fn execute(
        self,
        client: &Client,
        output: impl Write,
        json: bool,
        language: Language,
    ) -> Result<Option<RecordedWrite>, Failure> {
        match self {
            Self::Start {
                run,
                name,
                as_member,
                formation,
                seats,
                command_id,
                ..
            } => {
                let id = command_id.unwrap_or_else(|| new_command_id("start"));
                let toml = initial_formation(&name, formation.as_deref())?;
                let communication = crate::formation_communication_tag(None, language);
                let result = start_run(
                    client,
                    &id,
                    toml,
                    seats,
                    (run, as_member),
                    name,
                    &communication,
                )
                .await?;
                let recorded = RecordedWrite {
                    summary_key: "cli-run-started",
                    inspect: status_command(&result.run_id),
                    recorded_id: result.run_id,
                    command_id: id,
                };
                write_created_team_result(
                    output,
                    &recorded.recorded_id,
                    &result.team_name,
                    &recorded.command_id,
                    json,
                    language,
                    false,
                )
                .map_err(|error| recorded.output_failure(error))?;
                Ok(Some(recorded))
            }
            _ => Err(Failure::MemberConnection(ClientError::ProtocolIncompatible)),
        }
    }
}

#[cfg(test)]
fn write_observed_panes(
    mut output: impl Write,
    view: &ReadPickerViewResponse,
    json: bool,
    language: Language,
) -> Result<(), Failure> {
    #[derive(Serialize)]
    struct Pane<'a> {
        node_id: &'a str,
        pane_id: &'a str,
        label: Option<&'a str>,
        freshness: &'static str,
        binding_revision: Option<&'a str>,
        seating: Seating,
    }

    let panes = view
        .panes
        .iter()
        .map(|observation| {
            let pane = observation
                .pane
                .as_option()
                .ok_or(Failure::OperatorConnection(
                    ClientError::ProtocolIncompatible,
                ))?;
            let freshness = match observation.freshness.as_known() {
                Some(ObservationFreshness::Current) => "current",
                Some(ObservationFreshness::Stale) => "stale",
                _ => "unavailable",
            };
            let seating = Seating::from_observation(
                observation,
                if json { Language::English } else { language },
            );
            Ok(Pane {
                node_id: &observation.node_id,
                pane_id: &pane.pane_id,
                label: pane.label.as_deref(),
                freshness,
                binding_revision: observation.binding_revision.as_deref(),
                seating,
            })
        })
        .collect::<Result<Vec<_>, Failure>>()?;

    if json {
        #[derive(Serialize)]
        struct PaneList<'a> {
            panes: Vec<Pane<'a>>,
        }

        return write_json(
            output,
            &SuccessReport {
                result: PaneList { panes },
            },
        )
        .map_err(Failure::OutputFailed);
    }

    writeln!(
        output,
        "node_id\tpane_id\tlabel\tfreshness\tbinding_revision\tseating\tguidance\tnext_commands"
    )
    .map_err(Failure::OutputFailed)?;
    for pane in panes {
        writeln!(
            output,
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            pane.node_id.escape_debug(),
            pane.pane_id.escape_debug(),
            pane.label.unwrap_or_default().escape_debug(),
            pane.freshness,
            pane.binding_revision.unwrap_or_default().escape_debug(),
            pane.seating.status.code(),
            pane.seating.guidance.as_deref().unwrap_or_default(),
            pane.seating.next_commands.join("; "),
        )
        .map_err(Failure::OutputFailed)?;
    }
    Ok(())
}

fn nonblank_reason(value: &str) -> Result<String, &'static str> {
    if value.trim().is_empty() {
        return Err("Provide a non-blank reason.");
    }
    Ok(value.to_owned())
}

pub(crate) fn new_command_id(operation: &str) -> String {
    let generator = RandomState::new();
    format!(
        "{operation}-{:016x}{:016x}",
        generator.hash_one((0_u8, std::process::id())),
        generator.hash_one((1_u8, std::time::SystemTime::now()))
    )
}

/// Generate a Command ID for enrolled Team creation.
pub fn enrolled_create_id() -> String {
    new_command_id("start")
}

/// Bind an enrolled create intent to the invoking pane and session.
///
/// # Errors
/// Returns invalid arguments if the intent cannot be encoded.
pub fn enrolled_create_source(
    binding: (&str, &str),
    intent: &impl Serialize,
) -> Result<WorkerCreateSource, Failure> {
    use sha2::{Digest, Sha256};

    let bytes = serde_json::to_vec(intent).map_err(|_| Failure::InvalidArguments)?;
    Ok(WorkerCreateSource {
        pane_id: binding.0.to_owned(),
        session_id: binding.1.to_owned(),
        intent_digest: Sha256::digest(bytes).to_vec(),
        ..Default::default()
    })
}

/// Fetch the server's creation-scoped vacant panes for the invoking session.
///
/// # Errors
/// Returns a classified connection or authority failure.
pub async fn read_enrolled_panes(
    client: &Client,
    source: &WorkerCreateSource,
) -> Result<ReadPickerViewResponse, ClientError> {
    client
        .read_picker_view(ReadPickerViewRequest {
            worker_create: Some(source.clone()).into(),
            ..Default::default()
        })
        .await
}

/// Look up a recorded create under the original enrolled authority and intent.
///
/// # Errors
/// Returns a classified connection, authorization or identity failure.
pub async fn lookup_enrolled_create(
    client: &Client,
    source: &WorkerCreateSource,
    command_id: &str,
) -> Result<Option<azami_client::StartRunResponse>, ClientError> {
    let view = client
        .read_picker_view(ReadPickerViewRequest {
            worker_create: Some(source.clone()).into(),
            worker_create_command_id: Some(command_id.to_owned()),
            ..Default::default()
        })
        .await?;
    let result = view.committed_worker_create.into_option();
    if result
        .as_ref()
        .is_some_and(|result| result.run_id != start_run_id(command_id))
    {
        return Err(ClientError::ProtocolIncompatible);
    }
    Ok(result)
}

/// Send the confirmed Team and exact initial seat bindings to the shared create path.
///
/// # Errors
/// Returns a classified create or outcome failure.
pub async fn submit_enrolled_create(
    client: &Client,
    source: WorkerCreateSource,
    command_id: &str,
    name: &str,
    formation_toml: String,
    initial_seats: Vec<SeatAdd>,
    communication: &str,
) -> Result<azami_client::StartRunResponse, ClientError> {
    let result = client
        .start_run(StartRunRequest {
            command_id: command_id.to_owned(),
            team_name: name.to_owned(),
            formation_toml,
            initial_seats,
            formation_notice_language: Some(communication.into()),
            worker_create: Some(source).into(),
            ..Default::default()
        })
        .await?;
    if result.run_id != start_run_id(command_id) || result.team_name != name {
        return Err(ClientError::OutcomeUnknown);
    }
    Ok(result)
}

fn initial_formation(name: &str, file: Option<&std::path::Path>) -> Result<String, Failure> {
    let name = azami_formation::TeamName::parse(name).map_err(|_| Failure::TeamNameInvalid {
        subcommand: "start",
    })?;
    match file {
        Some(file) => std::fs::read_to_string(file).map_err(Failure::FormationFile),
        None => Ok(default_team_formation(&name)),
    }
}

/// The single-Role Formation used by CLI and Picker Team creation.
pub fn default_team_formation(name: &azami_formation::TeamName) -> String {
    format!(
        "version = 1\nid = '{}'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n",
        name.as_str()
    )
}

fn resolve_initial_seats(
    seats: Vec<SeatSelection>,
    definition: &azami_formation::FormationDefinition,
    view: &ReadPickerViewResponse,
    caller: Option<(Option<&str>, &str, &str)>,
) -> Result<Vec<SeatAdd>, Failure> {
    let mut seats = resolve_seat_batch(
        seats.into_iter().map(Ok),
        view,
        "start",
        Some(&definition.coordinator.0),
    )?;
    if let Some((node, pane, session)) = caller
        && !seats
            .iter()
            .any(|seat| seat.role_id == definition.coordinator.0)
    {
        let invalid = || Failure::InvalidSeatingSelection {
            subcommand: "start",
        };
        let mut targets = view
            .panes
            .iter()
            .filter_map(observed_target)
            .filter(|target| {
                node.is_none_or(|node| target.node_id == node)
                    && target.pane_id == pane
                    && target.session_id.as_deref() == Some(session)
                    && target.binding_revision.is_some()
            });
        let target = targets.next().ok_or_else(invalid)?;
        if targets.next().is_some()
            || seats.iter().any(|seat| {
                seat.target.node_id == target.node_id && seat.target.pane_id == target.pane_id
            })
        {
            return Err(invalid());
        }
        seats.push(SeatAdd {
            role_id: definition.coordinator.0.clone(),
            member_id: "lead".into(),
            target: SeatTarget {
                node_id: target.node_id,
                pane_id: target.pane_id,
                session_id: session.into(),
                window_id: target.window_id,
                binding_revision: target.binding_revision.ok_or_else(invalid)?,
                ..Default::default()
            }
            .into(),
            ..Default::default()
        });
    }
    Ok(seats)
}

async fn start_run(
    client: &Client,
    command_id: &str,
    formation_toml: String,
    seats: Vec<SeatSelection>,
    (source_run_id, member): (Option<String>, Option<String>),
    team_name: String,
    communication: &str,
) -> Result<azami_client::StartRunResponse, Failure> {
    let definition = azami_formation::FormationDefinition::from_toml(&formation_toml)
        .map_err(Failure::InvalidFormation)?;
    let subcommand = "start";
    let view = client
        .read_picker_view(ReadPickerViewRequest {
            run_id: source_run_id.clone(),
            ..Default::default()
        })
        .await
        .map_err(|error| Failure::RunWrite {
            error,
            subcommand,
            command_id: None,
            inspect_command: None,
        })?;
    let caller = member
        .as_ref()
        .and_then(|member| {
            view.seating
                .as_option()?
                .seats
                .iter()
                .find(|seat| &seat.member_id == member)
        })
        .map(|seat| {
            (
                Some(seat.node_id.as_str()),
                seat.pane_id.as_str(),
                seat.session_id.as_str(),
            )
        });
    let initial_seats = resolve_initial_seats(seats, &definition, &view, caller)?;
    client
        .start_run(StartRunRequest {
            command_id: command_id.into(),
            team_name,

            formation_toml,
            source_run_id: source_run_id.clone(),
            initial_seats,
            formation_notice_language: Some(communication.into()),
            ..Default::default()
        })
        .await
        .map_err(|error| {
            if matches!(
                error.code(),
                "target_seat_unavailable" | "target_observation_stale" | "target_selection_changed"
            ) {
                let inspect = source_run_id
                    .as_deref()
                    .map_or_else(|| "azami pane list".to_owned(), status_command);
                return Failure::RunWrite {
                    error,
                    subcommand,
                    command_id: Some(command_id.to_owned()),
                    inspect_command: Some(inspect),
                };
            }
            let new_run = start_run_id(command_id);
            let inspect_run = match (error.code(), source_run_id.as_deref()) {
                ("source_formation_mismatch", Some(source)) => source,
                _ => &new_run,
            };
            run_write_failure(error, subcommand, command_id, inspect_run)
        })
}

async fn apply_prepared_seating(
    entry: azami_client::formation_entry::PreparedFormationEntry,
    request: ApplySeatingPlanRequest,
) -> Result<azami_client::ApplySeatingPlanResponse, TaskCompletionError> {
    use azami_client::formation_entry::execute_formation_entry_response::Result as WireResult;
    match entry.execute_task_completion(request.into()).await? {
        WireResult::AppliedSeating(result) => Ok(*result),
        _ => Err(ClientError::OutcomeUnknown.into()),
    }
}

/// The CLI selections that will be resolved after the verified seating preview.
#[derive(Clone)]
pub struct MemberSeating {
    pub command_id: String,
    pub intent: Vec<u8>,
    pub lookup: bool,
    add: Vec<MemberAddition>,
    seats: Vec<SeatSelection>,
    vacate: Vec<String>,
    reseat: Vec<ReseatSelection>,
}

impl RunSubcommand {
    /// Collect the original input before seat and label resolution.
    pub fn member_seating(&self, actor: &MemberArgs) -> Result<Option<MemberSeating>, Failure> {
        let Self::Seat {
            add,
            seats,
            vacate,
            reseat,
            command_id,
            ..
        } = self
        else {
            return Ok(None);
        };
        let intent = if add.is_empty() {
            seating_intent(seats, vacate, reseat)
        } else {
            MemberAddArgs {
                actor: actor.clone(),
                additions: add.clone(),
                command_id: command_id.clone(),
            }
            .intent()?
        };
        let lookup = command_id.is_some();
        let command_id = command_id.clone().unwrap_or_else(|| new_command_id("seat"));
        if command_id.trim().is_empty() || command_id.chars().any(char::is_control) {
            return Err(Failure::InvalidArguments);
        }
        Ok(Some(MemberSeating {
            command_id,
            intent,
            lookup,
            add: add.clone(),
            seats: seats.clone(),
            vacate: vacate.clone(),
            reseat: reseat.clone(),
        }))
    }
}

impl MemberSeating {
    /// Whether the caller left the Role to verified Team context.
    pub fn needs_role(&self) -> bool {
        self.add.is_empty()
            && self.seats.is_empty()
            && self.vacate.is_empty()
            && self.reseat.is_empty()
    }

    /// Pin the only vacant Role before preparing the write.
    pub fn infer_addition(&mut self, actor: &MemberArgs, vacant: &[String]) -> Result<(), Failure> {
        let [role] = vacant else {
            return Err(if vacant.is_empty() {
                Failure::MemberAddMissingTarget
            } else {
                Failure::MemberAddAmbiguousRole {
                    candidates: vacant
                        .iter()
                        .map(|role| role.escape_debug().to_string())
                        .collect::<Vec<_>>()
                        .join(", "),
                }
            });
        };
        self.add.push(MemberAddition {
            role: role.clone(),
            label: String::new(),
            target: None,
            creates_role: false,
        });
        self.intent = member_add_intent(actor, &self.add);
        Ok(())
    }

    /// Additions can look up a committed result after the response is lost.
    pub fn can_reconcile(&self) -> bool {
        !self.add.is_empty()
    }

    /// Resolve the original selections and apply seating through the verified entry.
    pub async fn execute(
        self,
        actor: MemberArgs,
        entry: azami_client::formation_entry::PreparedFormationEntry,
        output: impl Write,
        json: bool,
        language: Language,
    ) -> Result<(), Failure> {
        let view = entry
            .scope
            .seating_view
            .as_option()
            .cloned()
            .ok_or(Failure::MemberConnection(ClientError::ProtocolIncompatible))?;
        if !self.add.is_empty() {
            return MemberAddArgs {
                actor,
                additions: self.add,
                command_id: self.lookup.then(|| self.command_id.clone()),
            }
            .execute_in_view(
                entry,
                view,
                self.command_id,
                self.intent,
                output,
                json,
                language,
            )
            .await;
        }
        let run = seat_run_in_view(
            entry,
            &self.command_id,
            actor.run,
            (self.seats, self.vacate, self.reseat),
            view,
            self.intent,
        )
        .await?;
        write_run_result(
            output,
            &run,
            &self.command_id,
            json,
            language,
            "cli-run-seated",
        )
    }
}

async fn seat_run_in_view(
    entry: azami_client::formation_entry::PreparedFormationEntry,
    command_id: &str,
    run: String,
    (seats, vacate, reseat): (Vec<SeatSelection>, Vec<String>, Vec<ReseatSelection>),
    view: ReadPickerViewResponse,
    intent: Vec<u8>,
) -> Result<String, Failure> {
    let deleting = !vacate.is_empty() && seats.is_empty() && reseat.is_empty();
    let subcommand = if deleting { "member-delete" } else { "seat" };
    let failure = |error, run: &str| run_write_failure(error, subcommand, command_id, run);
    let seating = view
        .seating
        .as_option()
        .ok_or_else(|| failure(ClientError::ProtocolIncompatible, &run))?;
    if let Some(committed_run) = view.committed_seating_run_id.as_deref() {
        if committed_run != run {
            return Err(Failure::MemberConnection(ClientError::ProtocolIncompatible));
        }
        return Ok(run);
    }
    let not_seated = |target| Failure::SeatedMemberNotFound {
        target,
        inspect: status_command(&run),
    };
    let mut changes = Vec::with_capacity(seats.len() + vacate.len() + reseat.len());
    for target in vacate {
        let Some(member) = select_seated_member(&target, &seating.seats) else {
            return Err(not_seated(target));
        };
        changes.push(SeatingChange {
            action: SeatVacate {
                role_id: member.role_id.clone(),
                member_id: member.member_id.clone(),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        });
    }
    for seat in seats {
        changes.push(SeatingChange {
            action: seat.resolve(&view, subcommand, false)?.into(),
            ..Default::default()
        });
    }
    for selection in reseat {
        let source = select_seated_member(&selection.source, &seating.seats)
            .ok_or_else(|| not_seated(selection.source.clone()))?;
        changes.push(SeatingChange {
            action: selection.resolve(&view, source, subcommand)?.into(),
            ..Default::default()
        });
    }
    apply_prepared_seating(
        entry,
        ApplySeatingPlanRequest {
            command_id: command_id.into(),
            run_id: run.clone(),
            changes,
            seating_plan_revision: seating.seating_plan_revision.clone(),
            seating_intent: Some(intent),
            ..Default::default()
        },
    )
    .await
    .map(|reply| reply.run_id)
    .map_err(|error| match error {
        TaskCompletionError::Client(error) => failure(error, &run),
        error => task_completion_failure(error, subcommand, command_id, status_command(&run)),
    })
}

fn select_seated_member<'a>(
    target: &str,
    seats: &'a [azami_client::PickerSeat],
) -> Option<&'a azami_client::PickerSeat> {
    let (selector, exact) = azami_formation::split_member_selector(target);
    if exact {
        seats.iter().find(|seat| seat.member_id == selector)
    } else {
        azami_formation::select_member(
            selector,
            seats
                .iter()
                .map(|seat| (seat.member_id.as_str(), seat.role_id.as_str(), seat)),
        )
    }
}

fn seating_intent(
    seats: &[SeatSelection],
    vacate: &[String],
    reseat: &[ReseatSelection],
) -> Vec<u8> {
    // Keep this encoding stable across CLI releases. The server records its digest.
    let mut adds: Vec<_> = seats
        .iter()
        .map(|seat| (&seat.role, &seat.member, &seat.label))
        .collect();
    let mut moves: Vec<_> = reseat
        .iter()
        .map(|seat| (&seat.source, &seat.destination))
        .collect();
    let mut removals: Vec<_> = vacate.iter().collect();
    adds.sort_unstable();
    moves.sort_unstable();
    removals.sort_unstable();
    serde_json::json!([2, adds, removals, moves])
        .to_string()
        .into_bytes()
}

fn run_write_failure(
    error: ClientError,
    subcommand: &'static str,
    command_id: &str,
    run: &str,
) -> Failure {
    Failure::RunWrite {
        error,
        subcommand,
        command_id: Some(command_id.to_owned()),
        inspect_command: Some(status_command(run)),
    }
}

/// Read and classify Report input before dispatch.
///
/// # Errors
/// Returns the diagnostic for oversized, unreadable, invalid UTF-8, or blank input.
fn read_report_input(input: impl Read, retry: impl FnOnce() -> String) -> Result<String, Failure> {
    use azami_formation::REPORT_BODY_LIMIT;

    let mut bytes = Vec::new();
    input
        .take((REPORT_BODY_LIMIT + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| Failure::ReportInputUnreadable)?;
    if bytes.len() > REPORT_BODY_LIMIT {
        return Err(Failure::ReportTooLarge {
            bytes: None,
            retry_command: retry(),
        });
    }
    let body = String::from_utf8(bytes).map_err(|_| Failure::ReportInputEncoding)?;
    if body.trim().is_empty() {
        return Err(Failure::ReportInput);
    }
    Ok(body)
}

#[cfg(test)]
mod tests {
    #[test]
    fn unselected_report_retry_keeps_the_command_and_marks_the_missing_task() {
        assert_eq!(
            super::report_retry_command("run:example", "", "result", "report-id"),
            "azami task write 'TASK_ID' --team='run:example' -k result -c 'report-id'"
        );
        assert_eq!(
            super::windows_report_retry_arguments("run:example", "", "result", "report-id"),
            r#"task write "TASK_ID" --team="run:example" -k result -c "report-id""#
        );
    }

    #[test]
    fn report_input_does_not_read_past_the_first_excess_byte() {
        use super::read_report_input;
        use std::io::{self, Cursor, Read as _};

        let limit = 64 * 1024;
        let acceptable = vec![b'x'; limit];
        assert_eq!(
            read_report_input(&acceptable[..], String::new)
                .unwrap()
                .len(),
            limit
        );
        let beyond_limit = vec![b'x'; limit + 2];
        let mut input = Cursor::new(beyond_limit).chain(io::repeat(b'x').take(1));
        let retry = "azami task write task -k result -c report";
        let error = read_report_input(&mut input, || retry.into()).unwrap_err();
        let diagnostic = error.report();
        assert_eq!(diagnostic.code, "report_body_too_large");
        assert_eq!(diagnostic.next_commands, [retry]);
        assert!(diagnostic.message.contains("64 KiB"));
        assert_eq!(input.into_inner().0.position(), (limit + 1) as u64);
    }

    #[test]
    fn result_without_notification_registration_reports_not_registered() {
        use super::{Language, ReportKind, SubmitReportResponse, write_task_report_result};

        let mut output = Vec::new();
        write_task_report_result(
            &mut output,
            SubmitReportResponse {
                report_id: "report:fixture".into(),
                notification_waiting: Some(false),
                ..Default::default()
            },
            ReportKind::Result,
            "fixture".into(),
            "run:fixture",
            "task:fixture",
            (true, Language::English),
        )
        .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&output).unwrap();
        assert_eq!(json["result"]["report_id"], "report:fixture");
        assert_eq!(json["result"]["delivery_stage"], "not_registered");
        assert!(json["result"].get("next_commands").is_none());
    }

    #[test]
    fn task_list_distinguishes_confirmation_from_expired_input() {
        use super::Language;

        for (language, confirming, unknown) in [
            (
                Language::English,
                "Awaiting input confirmation",
                "Input unconfirmed",
            ),
            (Language::Japanese, "入力の確認待ち", "入力は未確認です。"),
        ] {
            for (state, reason, expected, absent) in [
                (
                    "confirming_input",
                    "awaiting_input_confirmation",
                    confirming,
                    unknown,
                ),
                ("uncertain", "input_outcome_unknown", unknown, confirming),
            ] {
                let summary = azami_client::DeliveryRecoverySummary {
                    task_id: "task:fixture".into(),
                    state: state.into(),
                    reason_code: reason.into(),
                    ..Default::default()
                };
                let mut output = Vec::new();
                super::RecoveryOutput::from(&summary)
                    .write(&mut output, language, true)
                    .unwrap();
                let text = String::from_utf8(output).unwrap();
                assert!(text.contains(expected), "{text}");
                assert!(!text.contains(absent), "{text}");
                if state == "uncertain" {
                    for phrase in match language {
                        Language::English => {
                            ["busy agent", "reading is confirmed", "No need to resend"]
                        }
                        Language::Japanese => [
                            "エージェントが作業中なら",
                            "読み始めたと確認できれば",
                            "再送は不要",
                        ],
                    } {
                        assert!(text.contains(phrase), "{text}");
                    }
                }
            }
        }
    }

    #[test]
    fn task_list_shows_recorded_report_before_unconfirmed_input() {
        use super::{InboxArgs, Language};

        let page = azami_client::ReadInboxResponse {
            entries: vec![azami_client::InboxEntry {
                assignment_id: "task:reported".into(),
                task_status: "open".into(),
                summary: "Check the fixture".into(),
                delivery_recovery: vec![azami_client::DeliveryRecoverySummary {
                    task_id: "task:reported".into(),
                    current_delivery_id: "delivery:reported".into(),
                    state: "uncertain".into(),
                    reason_code: "report_recorded_input_unconfirmed".into(),
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        };
        for all in [false, true] {
            for (language, expected, replaced) in [
                (
                    Language::English,
                    "Report recorded (automatic input unconfirmed). Do not resend or enter the Task again.",
                    "Input unconfirmed.",
                ),
                (
                    Language::Japanese,
                    "Report あり（自動入力は未確認）。再送や手動での再入力はしないでください。",
                    "入力は未確認です。",
                ),
            ] {
                let mut text = Vec::new();
                InboxArgs::render_page(
                    page.clone(),
                    "azami task list",
                    all,
                    false,
                    &mut text,
                    false,
                    language,
                )
                .unwrap();
                let text = String::from_utf8(text).unwrap();
                assert!(text.contains(expected), "{text}");
                assert!(!text.contains(replaced), "{text}");
            }
        }
        let mut json = Vec::new();
        InboxArgs::render_page(
            page,
            "azami task list",
            false,
            false,
            &mut json,
            true,
            Language::English,
        )
        .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&json).unwrap();
        let recovery = &json["result"]["entries"][0]["delivery_recovery"][0];
        assert_eq!(recovery["state"], "uncertain");
        assert_eq!(recovery["reason_code"], "report_recorded_input_unconfirmed");
    }

    #[test]
    fn open_task_list_shows_the_current_delivery_failure() {
        use super::{InboxArgs, Language};

        let page = azami_client::ReadInboxResponse {
            entries: vec![azami_client::InboxEntry {
                assignment_id: "task:still-waiting".into(),
                assignee_member_id: "reviewer".into(),
                task_status: "open".into(),
                summary: "Read the fixture".into(),
                sequence: 1,
                delivery_recovery: vec![azami_client::DeliveryRecoverySummary {
                    task_id: "task:still-waiting".into(),
                    current_delivery_id: "delivery:still-waiting".into(),
                    state: "blocked".into(),
                    reason_code: "binding_changed".into(),
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut text = Vec::new();
        InboxArgs::render_page(
            page,
            "azami task list",
            false,
            false,
            &mut text,
            false,
            Language::English,
        )
        .unwrap();
        let text = String::from_utf8(text).unwrap();
        assert!(text.contains("Read the fixture"));
        assert!(text.contains("binding_changed"));
    }

    #[test]
    fn recorded_task_output_failure_points_to_team_status() {
        use super::*;

        struct BrokenOutput;
        impl Write for BrokenOutput {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                Err(std::io::ErrorKind::BrokenPipe.into())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let inspect = "azami team show 'run:fixture'";
        for json in [false, true] {
            let error = write_task_create_result(
                BrokenOutput,
                CreateAssignmentResponse {
                    assignment_id: "task:recorded".into(),
                    ..Default::default()
                },
                "create-1".into(),
                inspect,
                json,
                Language::English,
            )
            .unwrap_err();
            let report = error.report();
            assert_eq!(
                (report.code, report.exit_code, report.retry_safe),
                ("output_failed", 74, false)
            );
            assert_eq!(report.next_commands, [inspect]);
            assert!(report.message.contains("Recorded Task"));
            assert!(report.message.contains("task:recorded"));
            assert!(report.message.contains("create-1"));
        }
    }

    #[test]
    fn task_create_separates_recorded_work_from_delivery_evidence() {
        use super::*;

        let next = "azami team show 'run:fixture'";
        for (delivery_status, deferral_reason, expected, english, japanese) in [
            (
                TaskCreateDeliveryStatus::Queued,
                DeliveryDeferralReason::Unspecified,
                "queued",
                "queued for the Worker",
                "キュー",
            ),
            (
                TaskCreateDeliveryStatus::Deferred,
                DeliveryDeferralReason::BindingChanged,
                "deferred",
                "the agent conversation assigned to the seat changed",
                "席に割り当てたエージェントの会話が変わりました",
            ),
            (
                TaskCreateDeliveryStatus::Deferred,
                DeliveryDeferralReason::AwaitingFirstTurn,
                "deferred",
                "its conversation has not started",
                "席あり・会話の開始待ち",
            ),
            (
                TaskCreateDeliveryStatus::Deferred,
                DeliveryDeferralReason::ObservationUnavailable,
                "deferred",
                "the agent is working or its window is not visible yet",
                "担当者が作業中か、窓の状態をまだ確認できません",
            ),
            (
                TaskCreateDeliveryStatus::WorkerConnectionEnded,
                DeliveryDeferralReason::Unspecified,
                "not_confirmed",
                "connection ended",
                "接続が終了",
            ),
            (
                TaskCreateDeliveryStatus::DeferralUnconfirmed,
                DeliveryDeferralReason::BindingChanged,
                "not_confirmed",
                "could not confirm recording",
                "延期の記録を確認できません",
            ),
            (
                TaskCreateDeliveryStatus::Unspecified,
                DeliveryDeferralReason::Unspecified,
                "not_confirmed",
                "does not confirm Delivery",
                "この応答では配送を確認できません",
            ),
            (
                TaskCreateDeliveryStatus::ReofferUnconfirmed,
                DeliveryDeferralReason::Unspecified,
                "not_confirmed",
                "could not confirm a new reservation",
                "再提示予約を確認できません",
            ),
        ] {
            let response = CreateAssignmentResponse {
                assignment_id: "task:fixture".into(),
                delivery_status: delivery_status.into(),
                delivery_deferral_reason: deferral_reason.into(),
                ..Default::default()
            };
            let mut json = Vec::new();
            write_task_create_result(
                &mut json,
                response.clone(),
                "fixture".into(),
                next,
                true,
                Language::Japanese,
            )
            .unwrap();
            let value: serde_json::Value = serde_json::from_slice(&json).unwrap();
            assert_eq!(value["result"]["task_id"], "task:fixture");
            assert_eq!(value["result"]["command_id"], "fixture");
            assert_eq!(value["result"]["delivery"]["status"], expected);
            assert_eq!(value["result"]["next_commands"][0], next);
            assert!(
                value["result"]["delivery"]["message"]
                    .as_str()
                    .unwrap()
                    .contains(english),
                "{value}"
            );
            let mut terminal = Vec::new();
            write_task_create_result(
                &mut terminal,
                response,
                "fixture".into(),
                next,
                false,
                Language::Japanese,
            )
            .unwrap();
            let terminal = String::from_utf8(terminal).unwrap();
            assert!(terminal.contains("Task task:fixture を記録"), "{terminal}");
            assert!(
                terminal.contains(japanese) && terminal.contains(next),
                "{terminal}"
            );
            let arrives = expected == "deferred" && arrives_when_ready(Some(deferral_reason));
            assert_eq!(
                terminal.contains("自動で届きます。送り直さないでください"),
                arrives,
                "{terminal}"
            );
            assert_eq!(terminal.contains("再試行の前に"), !arrives, "{terminal}");
            assert!(!terminal.contains("\n\n"), "{terminal}");
            assert_eq!(value["result"]["guidance"].is_null(), arrives, "{value}");
        }
    }

    #[test]
    fn only_temporary_deferrals_promise_automatic_arrival() {
        for (reason, arrives) in [
            (DeliveryDeferralReason::AwaitingFirstTurn, true),
            (DeliveryDeferralReason::ObservationUnavailable, true),
            (DeliveryDeferralReason::WorkerUnavailable, true),
            (DeliveryDeferralReason::WorkerAtCapacity, true),
            (DeliveryDeferralReason::ReceiverAtCapacity, true),
            (DeliveryDeferralReason::PayloadTooLarge, false),
            (DeliveryDeferralReason::Unspecified, false),
        ] {
            assert_eq!(arrives_when_ready(Some(reason)), arrives, "{reason:?}");
        }
        assert!(!arrives_when_ready(None));
    }

    #[test]
    fn added_members_name_only_roles_whose_conversation_has_not_started() {
        let seat = |role: &str, awaiting_conversation| AddedMember {
            role_id: role.into(),
            member_id: format!("member-{role}"),
            node_id: "node".into(),
            pane_id: format!("pane-{role}"),
            awaiting_conversation,
        };
        let render = |added: &[AddedMember]| {
            let mut output = Vec::new();
            write_added_members(&mut output, Language::Japanese, "team", "command", added).unwrap();
            String::from_utf8(output).unwrap()
        };
        let mixed = render(&[seat("started", false), seat("fresh", true)]);
        assert!(
            mixed.ends_with(
                "次の役の窓では、会話がまだ始まっていません：fresh。その窓で最初の一言を送ると、Task とメッセージが自動で届きます。\n"
            ),
            "{mixed}"
        );
        assert!(!render(&[seat("started", false)]).contains("最初の一言"));
        let json = serde_json::to_value(seat("fresh", true)).unwrap();
        assert_eq!(json.as_object().unwrap().len(), 4, "{json}");
    }

    #[test]
    fn report_input_distinguishes_empty_unreadable_and_invalid_utf8() {
        struct Unreadable;

        impl Read for Unreadable {
            fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("private reader detail"))
            }
        }

        for (input, expected) in [
            (Box::new(&b""[..]) as Box<dyn Read>, Failure::ReportInput),
            (Box::new(&b" \n\t"[..]), Failure::ReportInput),
            (
                Box::new(&b"private report body\xff"[..]),
                Failure::ReportInputEncoding,
            ),
            (Box::new(Unreadable), Failure::ReportInputUnreadable),
        ] {
            let failure = read_report_input(input, String::new).unwrap_err();
            assert_eq!(failure.report().message, expected.report().message);
            assert!(!failure.report().message.contains("private"));
        }
        assert_eq!(
            read_report_input(&b" hello\r\n\n"[..], String::new).unwrap(),
            " hello\r\n\n"
        );
    }

    #[test]
    fn recovery_output_retains_identity_and_localizes_state_without_claiming_a_turn() {
        let notice = azami_client::DeliveryRecoverySummary {
            task_id: "task:example".into(),
            root_delivery_id: "delivery:original".into(),
            current_delivery_id: "delivery:successor".into(),
            attempt_count: 2,
            state: "retrying".into(),
            reason_code: "awaiting_handoff".into(),
            proof_kind: "before_admission".into(),
            next_retry_at_unix_ms: None,
            ..Default::default()
        };
        for language in [Language::English, Language::Japanese] {
            let mut text = Vec::new();
            RecoveryOutput::from(&notice)
                .write(&mut text, language, true)
                .unwrap();
            let text = String::from_utf8(text).unwrap();
            assert!(text.contains("task:example"));
            assert!(text.contains("delivery:successor"));
            assert!(text.contains(if language == Language::English {
                "unconfirmed"
            } else {
                "確認できていません"
            }));
        }
        let json = serde_json::to_value(RecoveryOutput::from(&notice)).unwrap();
        assert_eq!(json["root_delivery_id"], "delivery:original");
        assert_eq!(json["state"], "retrying");
        assert_eq!(json["attempt_count"], 2);
    }

    #[test]
    fn capacity_without_a_timestamp_shows_automatic_recovery_in_both_languages() {
        let mut summary = azami_client::DeliveryRecoverySummary {
            state: "waiting".into(),
            reason_code: "worker_at_capacity".into(),
            ..Default::default()
        };
        for (language, queued) in [
            (Language::English, "Queued for automatic recovery"),
            (
                Language::Japanese,
                "順番待ちです。元の配送を自動で再確認します",
            ),
        ] {
            let render = |summary: &azami_client::DeliveryRecoverySummary| {
                let mut text = Vec::new();
                RecoveryOutput::from(summary)
                    .write(&mut text, language, true)
                    .unwrap();
                String::from_utf8(text).unwrap()
            };
            assert!(render(&summary).contains(queued));
            summary.next_retry_at_unix_ms = Some(123_456);
            assert!(render(&summary).contains("123456"));
            assert!(!render(&summary).contains(queued));
            summary.next_retry_at_unix_ms = None;
        }
        let json = serde_json::to_value(RecoveryOutput::from(&summary)).unwrap();
        assert!(json["next_retry_at_unix_ms"].is_null());
        assert_eq!(json["reason_code"], "worker_at_capacity");
    }

    #[test]
    fn a_task_waiting_for_a_working_agent_does_not_ask_to_check_the_worker() {
        let mut summary = azami_client::DeliveryRecoverySummary {
            state: "waiting".into(),
            reason_code: "agent_working".into(),
            ..Default::default()
        };
        for (language, working, missing) in [
            (
                Language::English,
                "the agent is working; the Task arrives automatically when it is free",
                "the pane observation is unavailable",
            ),
            (
                Language::Japanese,
                "担当者が作業中です。手が空くと自動で届きます",
                "ペインの観測を取得できません",
            ),
        ] {
            let render = |summary: &azami_client::DeliveryRecoverySummary| {
                let mut text = Vec::new();
                RecoveryOutput::from(summary)
                    .write(&mut text, language, true)
                    .unwrap();
                String::from_utf8(text).unwrap()
            };
            let text = render(&summary);
            assert!(text.contains(working), "{text}");
            assert!(!text.contains("azami pane list"), "{text}");
            summary.reason_code = "observation_unavailable".into();
            let text = render(&summary);
            assert!(text.contains(missing), "{text}");
            assert!(text.contains("azami pane list"), "{text}");
            summary.reason_code = "agent_working".into();
        }
        let json = serde_json::to_value(RecoveryOutput::from(&summary)).unwrap();
        assert!(json.get("guidance").is_none() && json.get("next_commands").is_none());
    }

    #[test]
    fn a_task_waiting_for_a_full_window_names_the_window() {
        let summary = azami_client::DeliveryRecoverySummary {
            state: "waiting".into(),
            reason_code: "receiver_at_capacity".into(),
            ..Default::default()
        };
        for (language, reason, next) in [
            (
                Language::English,
                "waiting its turn because the recipient's window has many unread messages",
                "Queued for automatic recovery.",
            ),
            (
                Language::Japanese,
                "受け手の窓に未読が多いため、順番を待っています",
                "順番待ちです。元の配送を自動で再確認します。",
            ),
        ] {
            let mut text = Vec::new();
            RecoveryOutput::from(&summary)
                .write(&mut text, language, true)
                .unwrap();
            write_task_create_result(
                &mut text,
                CreateAssignmentResponse {
                    delivery_status: TaskCreateDeliveryStatus::Deferred.into(),
                    delivery_deferral_reason: DeliveryDeferralReason::ReceiverAtCapacity.into(),
                    ..Default::default()
                },
                "command".into(),
                "azami task list",
                false,
                language,
            )
            .unwrap();
            let text = String::from_utf8(text).unwrap();
            assert!(text.contains(next), "{text}");
            assert_eq!(text.matches(reason).count(), 2, "{text}");
        }
    }

    #[test]
    fn recovery_output_keeps_the_base_reason_with_and_without_wire_detail() {
        let mut summary = azami_client::DeliveryRecoverySummary {
            state: "waiting".into(),
            reason_code: "checking_native_route".into(),
            ..Default::default()
        };
        let without_detail = serde_json::to_value(RecoveryOutput::from(&summary)).unwrap();
        assert_eq!(without_detail["reason_code"], "checking_native_route");
        assert!(without_detail.get("waiting_detail").is_none());

        summary.waiting_detail = DeliveryWaitingDetail::NativeAgentUnsupported.into();
        let detailed = RecoveryOutput::from(&summary);
        let json = serde_json::to_value(&detailed).unwrap();
        assert_eq!(json["reason_code"], "checking_native_route");
        assert_eq!(json["waiting_detail"], "native_agent_unsupported");
        assert_eq!(
            json["next_commands"],
            serde_json::json!(["azami node show"])
        );
        for (language, reason) in [
            (
                Language::English,
                "Azami does not support direct input to the destination agent",
            ),
            (
                Language::Japanese,
                "届け先のエージェントは直接入力に対応していません",
            ),
        ] {
            let mut text = Vec::new();
            detailed.write(&mut text, language, true).unwrap();
            assert!(String::from_utf8(text).unwrap().contains(reason));
        }
    }

    #[test]
    fn public_team_json_preserves_opaque_ids() {
        let mut bytes = Vec::new();
        super::write_run_result(
            &mut bytes,
            "run:unchanged",
            "cmd",
            true,
            azami_i18n::Language::English,
            "cli-run-started",
        )
        .unwrap();
        let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["result"]["team_id"], "run:unchanged");
        assert!(value["result"].get("run_id").is_none());
    }

    #[test]
    fn member_add_intent_is_ordered_scoped_and_add_only() {
        let make = |items: &[&str]| super::MemberAddArgs {
            actor: super::MemberArgs {
                run: "run:a".into(),
                as_member: "lead".into(),
            },
            additions: items.iter().map(|item| item.parse().unwrap()).collect(),
            command_id: None,
        };
        let original = make(&["one@pane-a", "two@pane-b"]);
        assert_eq!(
            original.intent().unwrap(),
            make(&["one@pane-a", "two@pane-b"]).intent().unwrap()
        );
        assert_ne!(
            original.intent().unwrap(),
            make(&["two@pane-b", "one@pane-a"]).intent().unwrap()
        );
        let mut other = make(&["one@pane-a", "two@pane-b"]);
        other.actor.run = "run:b".into();
        assert_ne!(original.intent().unwrap(), other.intent().unwrap());
        other = make(&["one@pane-a", "two@pane-b"]);
        other.actor.as_member = "other-lead".into();
        assert_ne!(original.intent().unwrap(), other.intent().unwrap());
        for items in [
            vec![],
            vec!["one@pane", "one@another"],
            vec!["one@pane", "two@pane"],
        ] {
            assert!(make(&items).intent().is_err());
        }
        let label: super::MemberAddition = "review@work@home".parse().unwrap();
        assert_eq!(label.label, "work@home");
        assert_eq!(
            super::added_member_id("batch", 0, "one"),
            super::added_member_id("batch", 0, "one")
        );
        assert_ne!(
            super::added_member_id("batch", 0, "one"),
            super::added_member_id("batch", 1, "one")
        );
    }

    use azami_config::{Environment, Invocation, ResolveInputs, SecretString, resolve};

    use super::*;

    #[test]
    fn status_guidance_quotes_the_whole_run_id() {
        assert_eq!(
            status_command("-run's\nname"),
            if cfg!(windows) {
                "azami team show -- '-run''s
name'"
            } else {
                "azami team show -- '-run'\\''s\nname'"
            },
        );
    }

    #[test]
    fn unsupported_cancellation_guidance_is_distinct_from_native_route_failure() {
        let notice = DeliveryDeferralNotice {
            delivery_id: "notice".into(),
            assignment_id: "task".into(),
            reason: DeliveryDeferralReason::WorkerCancellationUnsupported.into(),
            ..Default::default()
        };
        let output = DeliveryNoticeOutput::from(&notice);
        let json = serde_json::to_value(&output).unwrap();
        assert_eq!(json["reason_code"], "worker_cancellation_unsupported");
        assert!(
            json["guidance"]
                .as_str()
                .unwrap()
                .contains("Update the Worker")
        );
        for (language, update, no_retry) in [
            (
                Language::English,
                "Update the Worker",
                "will not be resent automatically",
            ),
            (Language::Japanese, "Worker の更新", "自動再送されません"),
        ] {
            let mut text = Vec::new();
            output.write(&mut text, language).unwrap();
            let text = String::from_utf8(text).unwrap();
            assert!(text.contains(update) && text.contains(no_retry), "{text}");
            assert!(!text.contains("azami pane list"), "{text}");
        }
        let route = DeliveryDeferralNotice {
            reason: DeliveryDeferralReason::NoEligibleNativeRoute.into(),
            ..notice
        };
        assert_eq!(
            DeliveryNoticeOutput::from(&route).reason_code,
            "no_eligible_native_route"
        );
    }

    #[test]
    fn waiting_details_explain_the_cause_and_next_step_in_both_languages() {
        for (base, detail, reason, command, english, japanese) in [
            (
                DeliveryDeferralReason::WorkerUnavailable,
                DeliveryWaitingDetail::WorkerOffline,
                "worker_offline",
                Some("azami node show"),
                "destination machine",
                "届け先の機械",
            ),
            (
                DeliveryDeferralReason::WorkerUnavailable,
                DeliveryWaitingDetail::WorkerMaintenance,
                "worker_maintenance",
                None,
                "maintenance to finish",
                "メンテナンスが終わったら",
            ),
            (
                DeliveryDeferralReason::WorkerUnavailable,
                DeliveryWaitingDetail::WorkerIncompatible,
                "worker_incompatible",
                Some("azami node show"),
                "compare the Worker and server versions",
                "サーバーのバージョン",
            ),
            (
                DeliveryDeferralReason::WorkerAtCapacity,
                DeliveryWaitingDetail::Unspecified,
                "worker_at_capacity",
                None,
                "capacity returns",
                "空きができ",
            ),
            (
                DeliveryDeferralReason::NoEligibleNativeRoute,
                DeliveryWaitingDetail::NativeExecutableMissing,
                "native_executable_missing",
                Some("azami node show"),
                "saved PATH",
                "保存済みの PATH",
            ),
            (
                DeliveryDeferralReason::NoEligibleNativeRoute,
                DeliveryWaitingDetail::NativeAgentUnsupported,
                "native_agent_unsupported",
                Some("azami node show"),
                "Check the agent directly in the destination pane",
                "届け先のペインで動いているエージェントを直接確認",
            ),
            (
                DeliveryDeferralReason::NoEligibleNativeRoute,
                DeliveryWaitingDetail::NativeSocketMissing,
                "native_socket_missing",
                Some("azami node show"),
                "opened its native socket",
                "ネイティブソケットを開いている",
            ),
        ] {
            let notice = DeliveryDeferralNotice {
                reason: base.into(),
                waiting_detail: detail.into(),
                ..Default::default()
            };
            let output = DeliveryNoticeOutput::from(&notice);
            let json = serde_json::to_value(&output).unwrap();
            assert_eq!(json["reason_code"], reason);
            assert!(json["guidance"].as_str().unwrap().contains(english));
            assert_eq!(output.next_commands, command.map(|command| [command]));
            let mut text = Vec::new();
            output.write(&mut text, Language::Japanese).unwrap();
            assert!(String::from_utf8(text).unwrap().contains(japanese));
        }
    }

    #[test]
    fn deferral_notice_reports_the_native_route_and_non_submission_reason() {
        let notice = DeliveryDeferralNotice {
            delivery_id: "delivery-1".into(),
            assignment_id: "assignment-1".into(),
            reason: DeliveryDeferralReason::WorkerUnavailable.into(),
            non_submission: azami_client::DeliveryNonSubmission {
                route: DeliveryNativeRoute::SessionSocket.into(),
                reason: DeliveryNonSubmissionReason::DeadlineExpired.into(),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        };
        let notice = DeliveryNoticeOutput::from(&notice);
        let json = serde_json::to_value(&notice).unwrap();
        assert_eq!(json["reason_code"], "worker_unavailable");
        assert_eq!(json["non_submission"]["route_code"], "session_socket");
        assert_eq!(json["non_submission"]["reason_code"], "deadline_expired");

        for (language, route, reason) in [
            (
                Language::English,
                "session socket",
                "input deadline expired",
            ),
            (
                Language::Japanese,
                "セッションソケット",
                "入力期限が切れました",
            ),
        ] {
            let mut output = Vec::new();
            notice.write(&mut output, language).unwrap();
            let output = String::from_utf8(output).unwrap();
            assert!(output.contains(route), "{output}");
            assert!(output.contains(reason), "{output}");
        }
    }

    #[test]
    fn uncertain_start_and_seating_offer_the_exact_run_for_read_only_recovery() {
        let start_id = start_run_id("start-fixture");
        for (subcommand, run, command) in [
            (
                "start",
                start_id.as_str(),
                "azami team show 'run:start-fixture'",
            ),
            (
                "seat",
                "existing'run",
                if cfg!(windows) {
                    "azami team show 'existing''run'"
                } else {
                    "azami team show 'existing'\\''run'"
                },
            ),
        ] {
            for error in [
                ClientError::OutcomeUnknown,
                ClientError::DeadlineExceeded,
                ClientError::Unavailable,
            ] {
                let failure = run_write_failure(error, subcommand, "fixture", run);
                let canonical = failure.report();
                assert_eq!(canonical.code, error.code());
                assert_eq!(canonical.exit_code, error.exit_code());
                assert!(!canonical.retry_safe);
                assert!(canonical.message.contains("fixture"));
                let expected = if subcommand == "start" && error == ClientError::OutcomeUnknown {
                    vec![command, "azami team list"]
                } else {
                    vec![command]
                };
                assert_eq!(canonical.next_commands, expected);
                let localized = failure.terminal_report(Language::Japanese);
                assert_eq!(localized.next_commands, expected);
                assert!(!localized.retry_safe);
            }
        }
    }

    #[test]
    fn start_and_seat_explain_a_unique_current_pane_with_pending_identity() {
        use azami_client::{
            ObservationFreshness, ObservedPane, PickerPaneObservation, SeatingIssue,
            SeatingIssueReason, SeatingRecoveryAction,
        };

        let observation = PickerPaneObservation {
            node_id: "node".into(),
            pane: ObservedPane {
                pane_id: "pane".into(),
                label: Some("Codex".into()),
                ..Default::default()
            }
            .into(),
            freshness: ObservationFreshness::Current.into(),
            seating_issue: SeatingIssue {
                reason: SeatingIssueReason::IdentityPending.into(),
                recovery_action: SeatingRecoveryAction::InteractWithAgent.into(),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        };
        let mut view = ReadPickerViewResponse {
            panes: vec![observation.clone()],
            ..Default::default()
        };
        for (subcommand, next) in [
            ("start", "azami team create --help"),
            ("seat", "azami member add --help"),
        ] {
            let selection: SeatSelection = "reviewer=member@Codex".parse().unwrap();
            let failure = selection.resolve(&view, subcommand, true).unwrap_err();
            let report = failure.report();
            assert_eq!(report.code, "seat_identity_pending");
            assert_eq!(report.exit_code, 5);
            assert!(!report.retry_safe);
            assert_eq!(report.next_commands, [next]);
            assert_eq!(report.recovery_action, None);
            assert!(report.message.contains("“reviewer” @ “Codex”"));
            assert!(report.message.contains("azami pane list"));
            let localized = failure.terminal_report(Language::Japanese).message;
            assert!(localized.contains("窓を確認できません"));
            assert!(localized.contains("azami pane list"));
        }

        view.panes[0].pane = ObservedPane {
            window_id: Some("window-lifetime".into()),
            ..view.panes[0].pane.as_option().unwrap().clone()
        }
        .into();
        view.panes[0].binding_revision = Some("revision".into());
        view.panes[0].seating_issue = Default::default();
        let definition = azami_formation::FormationDefinition::from_toml(
            "version = 1\nid = 'sample'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'reviewer'\n",
        ).unwrap();
        let selected = super::resolve_initial_seats(
            vec!["reviewer=member@Codex".parse().unwrap()],
            &definition,
            &view,
            None,
        )
        .unwrap();
        assert_eq!(
            selected[0].target.window_id.as_deref(),
            Some("window-lifetime")
        );
        assert!(selected[0].target.session_id.is_empty());
        let coordinator = super::resolve_initial_seats(
            vec!["lead=lead@Codex".parse().unwrap()],
            &definition,
            &view,
            None,
        );
        assert!(matches!(
            coordinator,
            Err(Failure::SeatingIdentityPending { .. })
        ));

        view.panes[0].freshness = ObservationFreshness::Stale.into();
        let selection: SeatSelection = "reviewer=member@Codex".parse().unwrap();
        assert!(matches!(
            selection.clone().resolve(&view, "seat", true),
            Err(Failure::SeatingObservationStale { .. })
        ));
        view.panes.push(observation);
        assert!(matches!(
            selection.resolve(&view, "seat", true),
            Err(Failure::InvalidSeatingSelection { .. })
        ));
    }

    #[test]
    fn member_add_counts_a_cold_window_with_a_ready_window() {
        use azami_client::{
            ObservationFreshness, ObservedPane, ObservedSession, PickerPaneObservation,
        };

        let pane = |name: &str, session: Option<&str>| PickerPaneObservation {
            node_id: "node".into(),
            pane: ObservedPane {
                pane_id: name.into(),
                label: Some(name.into()),
                window_id: Some(format!("window-{name}")),
                session: session
                    .map(|id| ObservedSession {
                        session_id: id.into(),
                        ..Default::default()
                    })
                    .into(),
                ..Default::default()
            }
            .into(),
            freshness: ObservationFreshness::Current.into(),
            binding_revision: Some(format!("revision-{name}")),
            ..Default::default()
        };
        let mut view = ReadPickerViewResponse {
            panes: vec![pane("warm", Some("session")), pane("cold", None)],
            ..Default::default()
        };
        let omitted = SeatSelection {
            role: "reviewer".into(),
            member: "member".into(),
            label: String::new(),
        };
        let explicit: SeatSelection = "reviewer=member@cold".parse().unwrap();
        assert_eq!(
            explicit
                .clone()
                .resolve(&view, "member-add", true)
                .unwrap()
                .target
                .window_id
                .as_deref(),
            Some("window-cold")
        );
        assert!(matches!(
            omitted.clone().resolve(&view, "member-add", true),
            Err(Failure::MemberAddAmbiguousWindow { candidates })
                if candidates.contains("cold") && candidates.contains("warm")
        ));
        view.panes.remove(0);
        assert_eq!(
            omitted
                .resolve(&view, "member-add", true)
                .unwrap()
                .target
                .window_id
                .as_deref(),
            Some("window-cold")
        );
        view.panes[0].binding_revision = None;
        assert!(explicit.resolve(&view, "member-add", true).is_err());
    }

    #[test]
    fn select_seated_member_accepts_references_and_rejects_ambiguous_or_absent_targets() {
        let seat = |role: &str, member: &str| PickerSeat {
            role_id: role.into(),
            member_id: member.into(),
            ..Default::default()
        };
        let first = format!("member-deadbeef{}1", "0".repeat(55));
        let second = format!("member-deadbeef{}2", "0".repeat(55));
        let unique = format!("member-12345678{}", "0".repeat(56));
        let seats = vec![
            seat("review", &unique),
            seat("docs", &first),
            seat("audit", &second),
        ];

        assert_eq!(
            super::select_seated_member("12345678", &seats).map(|row| row.role_id.as_str()),
            Some("review")
        );
        assert_eq!(
            super::select_seated_member("review", &seats).map(|row| row.member_id.as_str()),
            Some(unique.as_str())
        );
        assert_eq!(
            super::select_seated_member(&format!("id={first}"), &seats)
                .map(|row| row.role_id.as_str()),
            Some("docs")
        );
        for rejected in ["deadbeef", "missing", "id=review", "id=12345678"] {
            assert!(
                super::select_seated_member(rejected, &seats).is_none(),
                "{rejected}"
            );
        }
    }

    #[test]
    fn initial_seating_without_a_matching_pane_points_to_pane_inventory() {
        let selection: SeatSelection = "lead=lead@Example".parse().unwrap();
        let failure = selection
            .resolve(&ReadPickerViewResponse::default(), "start", false)
            .unwrap_err();
        let en = failure.report();
        let ja = failure.terminal_report(Language::Japanese);
        for report in [&en, &ja] {
            assert_eq!(report.code, "invalid_arguments");
            assert_eq!(report.exit_code, 2);
            assert!(!report.retry_safe);
            assert_eq!(report.next_commands, ["azami pane list --help"]);
            assert!(report.message.contains("azami pane list"));
        }
        assert!(en.message.contains("each initial seat"));
        assert!(ja.message.contains("初回の配席"));
    }

    #[test]
    fn task_json_names_do_not_rewrite_old_ids_bodies_or_wire_numbers() {
        let opaque = "Assignment assignment_id assignment_not_found --assignment";
        let id = "assignment:old-id";
        let page = ListAssignmentReportsResponse {
            reports: vec![azami_client::AssignmentReport {
                assignment_id: id.into(),
                report_id: "report:old-id".into(),
                kind: 987.into(),
                sequence: 42,
                body: Some(opaque.into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut output = Vec::new();
        write_task_reports(&mut output, page, true, Language::English).unwrap();
        let value: serde_json::Value = serde_json::from_slice(&output).unwrap();
        let report = &value["result"]["reports"][0];
        assert_eq!(report["task_id"], id);
        assert!(report.get("assignment_id").is_none());
        assert_eq!(report["body"], opaque);
        assert_eq!(report["sequence"], 42);
        assert_eq!(report["kind"], "unknown");
        let cancellation = AssignmentCancellation {
            assignment_id: id.into(),
            reason: opaque.into(),
            ..Default::default()
        };
        let value = serde_json::to_value(CancellationOutput::from(&cancellation)).unwrap();
        assert_eq!(value["task_id"], id);
        assert_eq!(value["reason"], opaque);
        assert!(value.get("assignment_id").is_none());
    }

    #[test]
    fn report_display_escapes_controls_and_keeps_json_text() {
        use azami_client::AssignmentReport;

        let report_id = "report\r1";
        let member_id = "member\x07";
        let body = "日本語\r\n\tindent\rtext\u{0085}\u{202e}\u{2069}\u{200d}";
        let page = ListAssignmentReportsResponse {
            reports: vec![AssignmentReport {
                report_id: report_id.into(),
                member_id: member_id.into(),
                body: Some(body.into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut output = Vec::new();
        write_task_reports(&mut output, page.clone(), true, Language::English).unwrap();
        let json: serde_json::Value = serde_json::from_slice(&output).unwrap();
        assert_eq!(json["result"]["reports"][0]["report_id"], report_id);
        assert_eq!(json["result"]["reports"][0]["member_id"], member_id);
        assert_eq!(json["result"]["reports"][0]["body"], body);

        output.clear();
        write_task_reports(&mut output, page, false, Language::English).unwrap();
        let text = String::from_utf8(output).unwrap();
        assert!(text.contains("report\\r1 member\\u{7}"), "{text:?}");
        assert!(
            text.contains("日本語\n\tindent\\rtext\\u{85}\\u{202e}\\u{2069}\u{200d}\n"),
            "{text:?}"
        );
        assert!(
            text.chars()
                .all(|ch| !ch.is_control() || matches!(ch, '\n' | '\t'))
        );
    }

    #[test]
    fn picker_view_shows_observation_evidence_in_json_and_escapes_terminal_fields() {
        use azami_client::{ObservedPane, PickerPaneObservation};

        let view = ReadPickerViewResponse {
            panes: vec![
                PickerPaneObservation {
                    node_id: "node".into(),
                    pane: ObservedPane {
                        pane_id: "pane".into(),
                        label: Some("editor\n\x1b".into()),
                        ..Default::default()
                    }
                    .into(),
                    freshness: ObservationFreshness::Current.into(),
                    binding_revision: Some("opaque-revision".into()),
                    ..Default::default()
                },
                PickerPaneObservation {
                    node_id: "node".into(),
                    pane: ObservedPane {
                        pane_id: "stale-pane".into(),
                        ..Default::default()
                    }
                    .into(),
                    freshness: ObservationFreshness::Stale.into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let mut output = Vec::new();
        write_observed_panes(&mut output, &view, true, Language::English).unwrap();
        let mut json = serde_json::from_slice::<serde_json::Value>(&output).unwrap();
        for pane in json["result"]["panes"].as_array_mut().unwrap() {
            assert!(pane.as_object_mut().unwrap().remove("seating").is_some());
        }
        assert_eq!(
            json,
            serde_json::json!({"result": {"panes": [
                {
                    "node_id": "node", "pane_id": "pane", "label": "editor\n\x1b",
                    "freshness": "current", "binding_revision": "opaque-revision",
                },
                {
                    "node_id": "node", "pane_id": "stale-pane", "label": null,
                    "freshness": "stale", "binding_revision": null,
                }
            ]}})
        );

        output.clear();
        write_observed_panes(&mut output, &view, false, Language::English).unwrap();
        let text = String::from_utf8(output).unwrap();
        assert_eq!(text.lines().count(), 3);
        assert!(text.contains("node\tpane\teditor\\n\\u{1b}\tcurrent\topaque-revision"));
        assert!(!text.contains('\x1b'));
    }

    #[test]
    fn pane_list_renders_mixed_rows_in_both_languages_without_changing_evidence() {
        use azami_client::{
            ObservedPane, ObservedSession, PickerPaneObservation, SeatingIssue, SeatingIssueReason,
            SeatingRecoveryAction,
        };
        let ready = PickerPaneObservation {
            node_id: "node".into(),
            pane: ObservedPane {
                pane_id: "ready".into(),
                session: ObservedSession {
                    session_id: "session".into(),
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            }
            .into(),
            freshness: ObservationFreshness::Current.into(),
            binding_revision: Some("revision".into()),
            ..Default::default()
        };
        let mut pending = ready.clone();
        pending.pane.as_option_mut().unwrap().pane_id = "pending".into();
        pending.pane.as_option_mut().unwrap().session = Default::default();
        pending.binding_revision = None;
        pending.seating_issue = SeatingIssue {
            reason: SeatingIssueReason::IdentityPending.into(),
            recovery_action: SeatingRecoveryAction::InteractWithAgent.into(),
            ..Default::default()
        }
        .into();
        let mut stale = pending.clone();
        stale.freshness = ObservationFreshness::Stale.into();
        let mut unknown = ready.clone();
        unknown.binding_revision = None;
        let view = ReadPickerViewResponse {
            panes: vec![ready, pending, stale, unknown],
            ..Default::default()
        };
        let original = view.clone();
        let mut canonical = Vec::new();
        write_observed_panes(&mut canonical, &view, true, Language::English).unwrap();
        let json: serde_json::Value = serde_json::from_slice(&canonical).unwrap();
        let rows = json["result"]["panes"].as_array().unwrap();
        for (row, status) in rows
            .iter()
            .zip(["ready", "identity_pending", "stale", "unknown"])
        {
            assert_eq!(row["seating"]["status"], status);
            assert_eq!(
                row["seating"]["next_commands"],
                if status == "ready" {
                    serde_json::json!([])
                } else {
                    serde_json::json!([pane_list_command(false, false)])
                }
            );
        }
        assert!(rows[0]["seating"]["guidance"].is_null());
        assert_eq!(
            rows[1]["seating"]["guidance"],
            render_run_message(Language::English, "cli-error-seat-identity-pending", &[]).unwrap()
        );
        for (language, unverified) in [
            (Language::English, "could not verify the window"),
            (Language::Japanese, "窓を確認できません"),
        ] {
            let mut output = Vec::new();
            write_observed_panes(&mut output, &view, true, language).unwrap();
            assert_eq!(output, canonical);
            output.clear();
            write_observed_panes(&mut output, &view, false, language).unwrap();
            let text = String::from_utf8(output).unwrap();
            assert!(text.contains(unverified), "{text}");
            assert_eq!(text.matches(&pane_list_command(false, false)).count(), 3);
            assert_eq!(text.lines().count(), 5);
        }
        assert_eq!(view, original);
    }

    #[test]
    fn pane_list_preserves_empty_views_and_rejects_missing_body_without_partial_output() {
        use azami_client::PickerPaneObservation;
        let mut output = Vec::new();
        write_observed_panes(
            &mut output,
            &ReadPickerViewResponse::default(),
            true,
            Language::English,
        )
        .unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&output).unwrap(),
            serde_json::json!({"result":{"panes":[]}})
        );
        for json in [false, true] {
            output.clear();
            let view = ReadPickerViewResponse {
                panes: vec![PickerPaneObservation::default()],
                ..Default::default()
            };
            assert!(matches!(
                write_observed_panes(&mut output, &view, json, Language::English),
                Err(Failure::OperatorConnection(
                    ClientError::ProtocolIncompatible
                ))
            ));
            assert!(output.is_empty());
        }
    }

    #[test]
    fn accepts_a_member_credential_at_the_resolved_server() {
        let environment = Environment::default();
        let invocation = Invocation {
            server_url: Some("https://formation.example.test".into()),
            ..Invocation::default()
        };
        let settings = resolve(ResolveInputs::default(), &environment, &invocation).unwrap();

        let credential = Credential::Member(SecretString::from("fixture-member"));
        assert!(member_client(&settings, Ok(Some(credential))).is_ok());
    }

    #[test]
    fn rejects_cleartext_remote_origin_for_a_member_credential() {
        let environment = Environment::default();
        let invocation = Invocation {
            server_url: Some("https://formation.example.test".into()),
            ..Invocation::default()
        };
        let mut settings = resolve(ResolveInputs::default(), &environment, &invocation).unwrap();
        // Resolution rejects this origin too. Exercise the transport boundary
        // with settings assembled by a caller.
        settings
            .server_url
            .as_mut()
            .unwrap()
            .value
            .set_scheme("http")
            .unwrap();
        let credential = Credential::Member(SecretString::from("fixture-member"));

        let failure = member_client(&settings, Ok(Some(credential)))
            .err()
            .unwrap();
        let report = failure.report();
        assert_eq!(report.code, "client_endpoint_rejected");
        assert!(!report.retry_safe);
        assert!(!report.message.contains("fixture-member"));
    }

    #[test]
    fn preserves_member_rejection_without_changing_the_credential_scope() {
        let environment = Environment::default();
        let invocation = Invocation {
            server_url: Some("https://formation.example.test".into()),
            ..Invocation::default()
        };
        let settings = resolve(ResolveInputs::default(), &environment, &invocation).unwrap();
        let failure = member_client(&settings, Err(ClientError::MemberCredentialRejected))
            .err()
            .unwrap();

        let report = failure.report();
        assert_eq!(report.code, "client_member_credential_rejected");
        assert_eq!(report.next_commands, ["azami worker --help"]);
        assert!(!report.retry_safe);
    }

    #[test]
    fn rejects_a_missing_binding_and_an_unexpected_credential_scope() {
        let environment = Environment::default();
        let invocation = Invocation {
            server_url: Some("https://formation.example.test".into()),
            ..Invocation::default()
        };
        let settings = resolve(ResolveInputs::default(), &environment, &invocation).unwrap();

        for (result, code, next) in [
            (
                Ok(None),
                "client_member_credential_rejected",
                "azami worker --help",
            ),
            (
                Ok(Some(Credential::Client(SecretString::from(
                    "fixture-client",
                )))),
                "client_protocol_incompatible",
                "azami --version",
            ),
            (
                Ok(Some(Credential::Worker(SecretString::from(
                    "fixture-worker",
                )))),
                "client_protocol_incompatible",
                "azami --version",
            ),
        ] {
            let failure = member_client(&settings, result).err().unwrap();
            let report = failure.report();
            assert_eq!(report.code, code);
            assert_eq!(report.next_commands, [next]);
            assert!(!report.retry_safe);
            assert!(!report.message.contains("fixture-"));
        }
    }
    #[test]
    fn a_rejected_worker_credential_guides_the_caller_to_worker_enrollment() {
        let environment = Environment::default();
        let invocation = Invocation {
            server_url: Some("https://formation.example.test".into()),
            ..Invocation::default()
        };
        let settings = resolve(ResolveInputs::default(), &environment, &invocation).unwrap();
        let failure = member_client(&settings, Err(ClientError::AuthenticationFailed))
            .err()
            .unwrap();

        let report = failure.report();
        assert_eq!(report.code, "client_authentication_failed");
        assert_eq!(report.next_commands, ["azami setup --help"]);
        assert!(!report.retry_safe);
    }
}

#[cfg(test)]
mod team_status_rendering {
    use super::*;

    /// Rewrite the fixture's POSIX commands to the form shown on Windows.
    fn expect_powershell_origin(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::String(text) => {
                if let Some(command) =
                    text.strip_prefix("AZAMI_SERVER_URL='http://127.0.0.1:9999' ")
                {
                    *text = format!(
                        "& {{ $previousAzamiOrigin = $env:AZAMI_SERVER_URL; $env:AZAMI_SERVER_URL = 'http://127.0.0.1:9999'; try {{ {command} }} finally {{ $env:AZAMI_SERVER_URL = $previousAzamiOrigin }} }}"
                    );
                }
            }
            serde_json::Value::Array(values) => {
                values.iter_mut().for_each(expect_powershell_origin);
            }
            serde_json::Value::Object(fields) => {
                fields.values_mut().for_each(expect_powershell_origin);
            }
            _ => {}
        }
    }

    #[test]
    fn team_show_keeps_current_issues_and_hides_completed_history() {
        let response = azami_client::ReadRunStatusResponse {
            run_id: "run:fixture".into(),
            member_overview: Some(azami_client::RunMemberOverview {
                scope: "run".into(),
                members: vec![azami_client::RunMemberStatus {
                    member_id: "member-fixture".into(),
                    open_tasks: vec![azami_client::OpenTaskStatus {
                        task_id: "open-stopped".into(),
                        ..Default::default()
                    }],
                    ..Default::default()
                }],
                ..Default::default()
            })
            .into(),
            delivery_recovery: [
                ("retired-delivery", "recovered", "receipt_recorded"),
                ("open-stopped", "stopped", "task_or_destination_changed"),
                ("closed-stopped", "stopped", "task_or_destination_changed"),
                ("deferred-delivery", "waiting", "worker_at_capacity"),
                (
                    "confirming-delivery",
                    "confirming_input",
                    "awaiting_input_confirmation",
                ),
                ("uncertain-delivery", "uncertain", "input_outcome_unknown"),
            ]
            .into_iter()
            .map(
                |(task, state, reason)| azami_client::DeliveryRecoverySummary {
                    task_id: task.into(),
                    current_delivery_id: format!("delivery:{task}"),
                    state: state.into(),
                    reason_code: reason.into(),
                    ..Default::default()
                },
            )
            .collect(),
            cancellation_notices: [
                ("deferred-cancel", "deferred"),
                ("confirmed-cancel", "turn_started"),
            ]
            .into_iter()
            .map(|(task, state)| azami_client::CancellationNotice {
                task_id: task.into(),
                delivery_id: format!("delivery:{task}"),
                state: state.into(),
                ..Default::default()
            })
            .collect(),
            delivery_receipts: vec![DeliveryReceipt {
                event_id: "event:receipt".into(),
                delivery_id: "delivery:retired-delivery".into(),
                stage: ReceiptStage::Received.into(),
                source: ReceiptSource::Worker.into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let context = crate::run_member_status::Context {
            run: "run:fixture",
            member: Some("member-fixture"),
            origin: "http://127.0.0.1:7420",
        };
        for (language, wait, unknown) in [
            (
                Language::English,
                "Awaiting input confirmation",
                "Input unconfirmed",
            ),
            (Language::Japanese, "入力の確認待ち", "入力は未確認です。"),
        ] {
            let mut output = Vec::new();
            render_status(response.clone(), &context, &mut output, false, language).unwrap();
            let output = String::from_utf8(output).unwrap();
            assert!(output.contains("member-fixture"), "{output}");
            let stopped = match language {
                Language::English => "Task open-stopped: Automatic delivery stopped.",
                Language::Japanese => "Task open-stopped: 自動配送を停止しました。",
            };
            assert!(output.lines().any(|line| line == stopped), "{output}");
            assert!(
                output
                    .lines()
                    .any(|line| line.contains("confirming-delivery") && line.contains(wait)),
                "{output}"
            );
            assert!(
                output
                    .lines()
                    .any(|line| line.contains("uncertain-delivery") && line.contains(unknown)),
                "{output}"
            );
            for current in [
                "deferred-delivery",
                "worker_at_capacity",
                "deferred-cancel",
                "deferred",
            ] {
                assert!(output.contains(current), "{output}");
            }
            for history in [
                "retired-delivery",
                "confirmed-cancel",
                "event:receipt",
                "closed-stopped",
                "delivery:deferred-delivery",
            ] {
                assert!(!output.contains(history), "{output}");
            }
        }

        let mut json = Vec::new();
        render_status(response, &context, &mut json, true, Language::English).unwrap();
        let report: serde_json::Value = serde_json::from_slice(&json).unwrap();
        assert_eq!(
            report["result"]["delivery_recovery"][0]["state"],
            "recovered"
        );
        assert_eq!(
            report["result"]["cancellation_notices"][1]["state"],
            "turn_started"
        );
        assert_eq!(
            report["result"]["delivery_receipts"][0]["event_id"],
            "event:receipt"
        );
    }

    #[test]
    fn preserves_pre_change_json_fields() {
        let fixtures: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../tests/fixtures/team-status.json")).unwrap();
        for name in [
            "operator",
            "coordinator",
            "member",
            "cancellation",
            "delivery",
            "ended",
            "old-server",
            "populated-delivery",
            "ended-receipt",
            "ended-coordinator",
        ] {
            let more_recovery_details = name == "populated-delivery";
            let mut response = azami_client::ReadRunStatusResponse {
                run_id: "run:legacy".into(),
                formation_id: "team".into(),
                seated_roles: 8,
                open_assignments: 5,
                ledger_sequence: 42,
                ended: matches!(name, "ended" | "ended-receipt" | "ended-coordinator"),
                recovery_details_in_inbox: more_recovery_details,
                ..Default::default()
            };
            if name == "cancellation" || name == "member" {
                response.canceled_assignments = 1;
                response.latest_assignment_cancellation = Some(AssignmentCancellation {
                    assignment_id: "assignment:legacy-task".into(),
                    reason: "Replaced scope".into(),
                    ..Default::default()
                })
                .into();
            }
            if name == "delivery" {
                response.pending_deliveries = 1;
                response.latest_pending_delivery = Some(DeliveryPendingNotice {
                    assignment_id: "assignment:legacy-task".into(),
                    delivery_id: "delivery:pending".into(),
                    ..Default::default()
                })
                .into();
                response.delivery_receipts.push(DeliveryReceipt {
                    delivery_id: "delivery:received".into(),
                    event_id: "event:receipt".into(),
                    stage: ReceiptStage::Received.into(),
                    source: ReceiptSource::Worker.into(),
                    ..Default::default()
                });
            }
            if matches!(name, "populated-delivery" | "ended-receipt") {
                response.deferred_deliveries = 3;
                response.abandoned_deliveries = 2;
                let mut deferral = DeliveryDeferralNotice {
                    delivery_id: "delivery:deferred".into(),
                    assignment_id: "assignment:deferred-task".into(),
                    reason: DeliveryDeferralReason::ObservationUnavailable.into(),
                    ..Default::default()
                };
                deferral.non_submission = Some(Default::default()).into();
                let details = deferral.non_submission.as_option_mut().unwrap();
                details.route = DeliveryNativeRoute::SessionSocket.into();
                details.reason = DeliveryNonSubmissionReason::SessionMismatch.into();
                response.latest_delivery_deferral = Some(deferral).into();
                response.latest_delivery_abandonment = Some(DeliveryAbandonmentNotice {
                    delivery_id: "delivery:abandoned".into(),
                    assignment_id: "assignment:abandoned-task".into(),
                    reason: DeliveryAbandonmentReason::OperatorReportedUnknownOutcome.into(),
                    detail: "Input outcome could not be confirmed.".into(),
                    ..Default::default()
                })
                .into();
            }
            if matches!(
                name,
                "populated-delivery" | "ended-receipt" | "ended-coordinator"
            ) {
                let mut receipt = DeliveryReceipt {
                    delivery_id: "delivery:late".into(),
                    event_id: "event:late-receipt".into(),
                    stage: ReceiptStage::TurnStarted.into(),
                    source: ReceiptSource::AgentHook.into(),
                    after_run_end: name != "populated-delivery",
                    ..Default::default()
                };
                receipt.source_at = Some(Default::default()).into();
                receipt.source_at.as_option_mut().unwrap().seconds = 1_700_000_001;
                receipt.source_at.as_option_mut().unwrap().nanos = 123_456_789;
                receipt.occurred_at = Some(Default::default()).into();
                receipt.occurred_at.as_option_mut().unwrap().seconds = 1_700_000_003;
                receipt.occurred_at.as_option_mut().unwrap().nanos = 987_654_321;
                response.delivery_receipts.push(receipt);
            }
            if name != "old-server" {
                let (scope, members): (&str, &[&str]) = match name {
                    "coordinator" => ("run", &["member-fixture", "member-other"]),
                    "member" => ("self", &["member-fixture"]),
                    "ended-coordinator" => ("none", &[]),
                    _ => ("run", &["member-fixture"]),
                };
                response.member_overview = Some(azami_client::RunMemberOverview {
                    scope: scope.into(),
                    members: members
                        .iter()
                        .map(|&member_id| azami_client::RunMemberStatus {
                            member_id: member_id.into(),
                            ..Default::default()
                        })
                        .collect(),
                    ..Default::default()
                })
                .into();
            }
            let mut output = Vec::new();
            let context = crate::run_member_status::Context {
                run: "run:legacy",
                member: match name {
                    "coordinator" | "member" | "ended-coordinator" => Some("member-fixture"),
                    _ => None,
                },
                origin: "http://127.0.0.1:9999",
            };
            for language in [Language::English, Language::Japanese] {
                let mut terminal = Vec::new();
                render_status(response.clone(), &context, &mut terminal, false, language).unwrap();
                let terminal = String::from_utf8(terminal).unwrap();
                if more_recovery_details {
                    assert!(
                        terminal.contains("azami task list --team='run:legacy'"),
                        "{terminal}"
                    );
                }
                for history in [
                    "delivery:deferred",
                    "delivery:abandoned",
                    "event:late-receipt",
                ] {
                    assert!(!terminal.contains(history), "{name}: {terminal}");
                }
                assert_eq!(
                    terminal.contains("member-other"),
                    name == "coordinator",
                    "{terminal}"
                );
            }
            render_status(response, &context, &mut output, true, Language::English).unwrap();
            let actual: serde_json::Value = serde_json::from_slice(&output).unwrap();
            let mut expected = fixtures
                .iter()
                .find(|fixture| fixture["case"] == name)
                .unwrap()["output"]
                .clone();
            // Guidance is generated presentation, not historical user content.
            if let Some(guidance) =
                expected["result"]["latest_pending_delivery"]["guidance"].as_str()
            {
                let guidance = guidance
                    .replace("input lease", "input reservation")
                    .replace("azami inbox", "azami task list")
                    .replace("azami report", "azami task write");
                expected["result"]["latest_pending_delivery"]["guidance"] = guidance.into();
            }
            if cfg!(windows) {
                expect_powershell_origin(&mut expected);
            }
            assert_eq!(actual, expected, "{name}");
        }
    }
}
