//! Shared Connect client for the central server.

#![forbid(unsafe_code)]

pub mod formation_entry;
pub mod team_messages;

pub use azami_protocol::TEAM_CLOSE_NOTICE_WAIT;

use std::{
    error::Error,
    io,
    pin::Pin,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll},
    time::Duration,
};

pub use azami_protocol::azami::v1::{
    AbandonDeliveryInputRequest, AbandonDeliveryInputResponse, ActiveTeam, ApplySeatingPlanRequest,
    ApplySeatingPlanResponse, AssignmentCancellation, AssignmentReport, BindDeliverySessionRequest,
    CancelAssignmentRequest, CancelAssignmentResponse, CancellationNotice, CloseAssignmentRequest,
    CloseAssignmentResponse, CreateAssignmentRequest, CreateAssignmentResponse, Delivery,
    DeliveryAbandonmentNotice, DeliveryAbandonmentReason, DeliveryAction, DeliveryDeferralNotice,
    DeliveryDeferralReason, DeliveryHookEvidence, DeliveryInputLeaseActive, DeliveryNativeRoute,
    DeliveryNonSubmission, DeliveryNonSubmissionReason, DeliveryPendingNotice, DeliveryPurpose,
    DeliveryReceipt, DeliveryRecoveryOutcome, DeliveryRecoverySummary, DeliveryWaitingDetail,
    DiscoverMemberSeatsRequest, DiscoverMemberSeatsResponse, DiscoveredMemberSeat, EndRunRequest,
    EndRunResponse, InboxEntry, InboxEntryKind, ListActiveTeamsRequest, ListActiveTeamsResponse,
    ListAssignmentReportsRequest, ListAssignmentReportsResponse, ListMemberPanesRequest,
    ListMemberPanesResponse, MemberCredentialBinding, MemberCredentialRevision, MemberPane,
    ObservationContinuityLost, ObservationContinuityReason, ObservationFreshness,
    ObservationSnapshot, ObservedPane, ObservedSession, OwnedDeliveryEvidence,
    OwnedLaunchObservation, OwnedLaunchProvider, PickerPaneObservation, PickerSeat, PickerSeating,
    ReadInboxRequest, ReadInboxResponse, ReadPickerViewRequest, ReadPickerViewResponse,
    ReadRunStatusRequest, ReadRunStatusResponse, ReceiptSource, ReceiptStage,
    RecordDeliveryReceiptRequest, RenameTeamRequest, RenameTeamResponse,
    ReportDeliveryDeferralRequest, ReportDeliveryRecoveryRequest, ReportKind, SeatAdd, SeatReseat,
    SeatTarget, SeatTransfer, SeatVacate, SeatingChange, SeatingIssue, SeatingIssueReason,
    SeatingRecoveryAction, StartRunRequest, StartRunResponse, SubmitReportRequest,
    SubmitReportResponse, TaskCreateDeliveryStatus, WorkerCreateSource, WorkerHandshake,
    WorkerResources, report_observations_request::Report as WorkerObservationReport,
    seating_change, worker_retirement::Action as WorkerRetirementAction,
};
use azami_protocol::azami::v1::{
    BeginDeliveryInputRequest, ExchangeMemberCredentialRequest, FormationServiceClient,
    HandshakeRequest, HandshakeResponse, HandshakeServiceClient, PeerCompatibility,
    ReportObservationsRequest, RetireWorkerGenerationRequest, SubscribeDeliveriesRequest,
    WorkerHeartbeatRequest, WorkerRetirement, WorkerServiceClient, handshake_response::Outcome,
    report_observations_response,
};
pub use azami_protocol::azami::v1::{
    ClaimContinuationSeatRequest, ContinuationBinding, ReconnectMemberSeatRequest,
    claim_continuation_seat_request, reconnect_member_seat_request, reconnect_member_seat_response,
};
pub use azami_protocol::azami::v1::{CodexDeliveryCheck, codex_delivery_check};
pub use azami_protocol::azami::v1::{
    DirectDeliveryOutcome, DirectDeliveryRoute, ReportDirectDeliveryOutcomeRequest, SeatingNotice,
};
use azami_protocol::azami::v1::{
    EnrollRequest, EnrollmentScope, EnrollmentServiceClient, enroll_response,
};
pub use azami_protocol::azami::v1::{
    MemberStatusObservation, MemberStatusSeat, OpenTaskStatus, RunMemberOverview, RunMemberStatus,
    StatusCancellation, StatusReport,
};
pub use azami_protocol::owned_session::{
    ExternalSession, NATIVE_LAUNCH_TARGET_PREFIX, OwnedSessionProvider,
};
use azami_protocol::{
    ENROLLMENT_CAPABILITY, ENROLLMENT_CREDENTIAL_HEADER, MEMBER_CREDENTIAL_CAPABILITY,
    MEMBER_CREDENTIAL_HEADER, MEMBER_IDENTITY_CAPABILITY, MEMBER_PREPARATION_HEADER,
    PICKER_VIEW_CAPABILITY, WORKER_CONNECTION_CAPABILITY, WORKER_DELIVERY_INPUT_CAPABILITY,
    WORKER_DELIVERY_OFFERS_CAPABILITY, WORKER_DELIVERY_PAYLOAD_SIZE_CAPABILITY,
    WORKER_DELIVERY_RECEIPTS_CAPABILITY, WORKER_DELIVERY_REOFFER_CAPABILITY,
    WORKER_OBSERVATIONS_CAPABILITY, WORKER_OWNED_OBSERVATIONS_CAPABILITY,
    WORKER_RETIREMENT_CAPABILITY,
};
pub use azami_protocol::{
    WORKER_DIRECT_DELIVERY_CAPABILITY, owned_delivery_receipt_command_id, start_run_id,
    valid_coordinator_guide_team_id,
};
use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD},
};
use buffa::{Message as _, MessageName as _};
use connectrpc::{
    ConnectError, ErrorCode,
    client::{BoxFuture, CallOptions, ClientBody, ClientConfig, ClientTransport, ServerStream},
};
use http::{HeaderValue, Method, Request, Response, StatusCode, Uri, header::AUTHORIZATION};
use hyper::body::{Body, Frame, Incoming, SizeHint};
use hyper_rustls::{HttpsConnector, HttpsConnectorBuilder};
use hyper_util::{
    client::legacy::{Client as HyperClient, connect::HttpConnector},
    rt::TokioExecutor,
};
use secrecy::{ExposeSecret, SecretString};
use tokio::{
    sync::Notify,
    time::{Instant, sleep, timeout_at},
};

pub mod code_enrollment;
pub mod enrollment;
mod tls;

pub use tls::CaCertificates;

const MINIMUM_WIRE_VERSION: u32 = 1;
const HIGHEST_WIRE_VERSION: u32 = 1;
const UNARY_RETRY_DELAY: Duration = Duration::from_millis(25);
const MAX_UNARY_RETRY_DELAY: Duration = Duration::from_millis(500);

/// The credential for the identity the caller intends to authenticate.
#[derive(Clone)]
pub enum Credential {
    Client(SecretString),
    Worker(SecretString),
    Member(SecretString),
}

impl Credential {
    fn bearer_header(&self) -> Result<HeaderValue, ClientError> {
        let secret = match self {
            Self::Client(secret) | Self::Worker(secret) | Self::Member(secret) => secret,
        };
        let token = secret.expose_secret();
        if token.is_empty()
            || !token
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-._~+/=".contains(&byte))
        {
            return Err(self.rejected());
        }

        let bearer = SecretString::from(format!("Bearer {token}"));
        let mut header =
            HeaderValue::from_str(bearer.expose_secret()).map_err(|_| self.rejected())?;
        header.set_sensitive(true);
        Ok(header)
    }

    fn rejected(&self) -> ClientError {
        match self {
            Self::Client(_) | Self::Worker(_) => ClientError::AuthenticationFailed,
            Self::Member(_) => ClientError::MemberCredentialRejected,
        }
    }
}

/// Connection failures with stable codes and no raw transport or server text.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[error("{}", self.code())]
pub enum ClientError {
    InvalidConfiguration,
    EndpointRejected,
    TlsFailed,
    AuthenticationFailed,
    /// A remote peer definitively rejected the supplied credential.
    RemoteAuthenticationRejected,
    WorkerPairingInvalid,
    WorkerPairingExpired,
    WorkerPairingRevoked,
    WorkerPairingScopeMismatch,
    MemberCredentialRejected,
    /// The enrolled Server rejected this invocation's proof before dispatch after replacement.
    FormationIssuerChanged,
    /// The current wait's cached report reader reached its announced lifetime.
    FormationReportReaderExpired,
    MemberBinding(MemberBindingFailure),
    ProtocolIncompatible,
    /// The Server is waiting for legacy Worker generations to disconnect.
    WorkerOwnedCodexActivationBlocked,
    /// The server negotiated a wire version but lacks support for adding Roles.
    RoleAdditionUnsupported,
    #[error("The peer does not support reporting an oversized Delivery payload")]
    DeliveryPayloadSizeUnsupported,
    #[error("The server does not support exact Message recipient selection")]
    ExactMessageRecipientUnsupported,
    WorkerRetirement(WorkerRetirementRefusal),
    ServerErrorUnknown,
    RunRejected(RunRejection),
    MessageRateLimited(Option<u64>),
    DeadlineExceeded,
    /// The local deadline for preparing a Task wait or opening its Reader expired.
    WaitPreparationDeadlineExceeded(std::time::Instant),
    Unavailable,
    LedgerReaderUnavailable,
    LedgerReaderDeadlineExceeded,
    OutcomeUnknown,
}

/// A definitive refusal from the Worker retirement protocol.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WorkerRetirementRefusal {
    Unsupported,
    Stale,
    PendingEvidence,
}

impl WorkerRetirementRefusal {
    pub const fn code(self) -> &'static str {
        match self {
            Self::Unsupported => "worker_retirement_unsupported",
            Self::Stale => "worker_retirement_stale",
            Self::PendingEvidence => "worker_retirement_pending",
        }
    }
}

/// A Member verification stage established by local evidence or an allowlisted
/// response from the Worker service. Carries no submitted identity or proof.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MemberBindingFailure {
    NoPaneContext,
    ObservationMissing,
    ObservationUnavailable(Option<MemberObservationStage>),
    BindingChanged,
    CallerSessionMismatch,
    PreparationExpired,
    PreparationTimedOut,
    ExchangeTimedOut,
    VerificationTimedOut,
}

/// The known source of a temporary Member observation failure.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MemberObservationStage {
    LocalHerdr,
    ServerPrepare,
    ServerExecute,
}

impl MemberObservationStage {
    /// Stable value used in structured CLI diagnostics.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::LocalHerdr => "local_herdr",
            Self::ServerPrepare => "server_prepare",
            Self::ServerExecute => "server_execute",
        }
    }
}

impl MemberBindingFailure {
    fn classification(self) -> ClientError {
        match self {
            Self::ObservationUnavailable(_) => ClientError::Unavailable,
            Self::PreparationTimedOut | Self::ExchangeTimedOut | Self::VerificationTimedOut => {
                ClientError::DeadlineExceeded
            }
            _ => ClientError::MemberCredentialRejected,
        }
    }
}

/// Failure to close or cancel a Task, with the unresolved Delivery when supplied.
#[derive(Debug, thiserror::Error)]
pub enum TaskCompletionError {
    #[error("Delivery {delivery_id} has unresolved input.")]
    UnresolvedInput { delivery_id: String },
    #[error(transparent)]
    Client(#[from] ClientError),
}

fn unresolved_delivery(error: &ConnectError) -> Option<String> {
    use azami_protocol::azami::v1::UnresolvedDeliveryInput;
    if error.code != ErrorCode::FailedPrecondition
        || error.message.as_deref() != Some("delivery_input_unresolved")
    {
        return None;
    }
    error.details.iter().find_map(|detail| {
        if detail.type_url != UnresolvedDeliveryInput::FULL_NAME
            && detail.type_url != UnresolvedDeliveryInput::TYPE_URL
        {
            return None;
        }
        let value = detail.value.as_ref()?;
        let bytes = STANDARD_NO_PAD
            .decode(value)
            .or_else(|_| STANDARD.decode(value))
            .ok()?;
        let detail = UnresolvedDeliveryInput::decode_from_slice(&bytes).ok()?;
        (!detail.delivery_id.is_empty()).then_some(detail.delivery_id)
    })
}

fn task_completion_rejection<T>(
    error: ConnectError,
) -> Result<Result<T, TaskCompletionError>, ConnectError> {
    match unresolved_delivery(&error) {
        Some(delivery_id) => Ok(Err(TaskCompletionError::UnresolvedInput { delivery_id })),
        None => Err(error),
    }
}

/// A recognized Run rejection with stable classification.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RunRejection {
    code: &'static str,
    actor_required: bool,
    exit_code: u8,
    recovery: RecoveryAction,
    abandon_after_unix_ms: Option<i64>,
}

impl RunRejection {
    const LEDGER_READ_FAILURES: &[(ErrorCode, &'static str, u8)] = &[
        (ErrorCode::Internal, "ledger_read", 14),
        (ErrorCode::Internal, "ledger_history_unreadable", 14),
    ];
    const TEAM_DIRECTORY_CURSOR: &'static str = "invalid_team_directory_cursor";
    const REPORT_TOO_LARGE: &'static str = "report_body_too_large";
    const INVALID_LEDGER_COMMAND: &'static str = "ledger_invalid_command";
    const INVALID_LEDGER_EVENT: &'static str = "ledger_invalid_event";
    const DIRECT_CODES: &[(ErrorCode, &'static str, u8)] = &[
        (ErrorCode::NotFound, "run_not_found", 5),
        (ErrorCode::PermissionDenied, "run_actor_required", 6),
        (
            ErrorCode::PermissionDenied,
            azami_protocol::CODEX_OWNED_LAUNCH_REQUIRED,
            6,
        ),
        (ErrorCode::InvalidArgument, "invalid_arguments", 2),
        (ErrorCode::InvalidArgument, "team_target_id_required", 2),
        (ErrorCode::InvalidArgument, "reserved_member_id", 2),
        (ErrorCode::InvalidArgument, "ledger_contains_secret", 2),
        (ErrorCode::InvalidArgument, "invalid_task_list_cursor", 2),
        (
            ErrorCode::InvalidArgument,
            "invalid_task_report_page_token",
            2,
        ),
    ];
    const INPUT_LEASE_ACTIVE: &'static str = "delivery_input_lease_active";
    const INELIGIBLE_SESSION: &'static str = "target_session_ineligible";
    const IDENTITY_PENDING: &'static str = "seat_identity_pending";

    const PRECONDITION_CODES: &[&'static str] = &[
        "closure_seats_changed",
        "team_name_conflict",
        "team_name_not_found",
        "team_name_ambiguous",
        "member_pane_unseated",
        "member_selection_no_match",
        "member_selection_ambiguous",
        "task_selection_no_match",
        "task_selection_ambiguous",
        "task_full_id_required",
        "ledger_command_conflict",
        "source_formation_mismatch",
        "ledger_event_kind_unavailable",
        "run_ended",
        "run_has_open_assignments",
        "managed_restart_pending",
        "managed_child_running",
        "managed_parent_unavailable",
        "managed_restart_work_unresolved",
        "delivery_input_unresolved",
        Self::INPUT_LEASE_ACTIVE,
        "delivery_input_already_admitted",
        "delivery_invalid_transition",
        "assignment_not_found",
        "assignment_already_closed",
        "assignment_result_required",
        "seating_plan_stale",
        "seat_binding_changed",
        Self::INELIGIBLE_SESSION,
        "target_member_not_seated",
        "target_seat_unavailable",
        "target_observation_stale",
        "target_selection_changed",
        "role_occupant_changed",
        "seating_plan_conflict",
        "member_has_open_assignments",
        "handover_set_changed",
        "coordinator_role_required",
    ];

    /// Stable Run rejection codes that client surfaces may display.
    pub fn codes() -> impl Iterator<Item = &'static str> {
        Self::DIRECT_CODES
            .iter()
            .chain(Self::LEDGER_READ_FAILURES)
            .map(|&(_, code, _)| code)
            .chain(Self::PRECONDITION_CODES.iter().copied())
            .chain([
                Self::IDENTITY_PENDING,
                Self::TEAM_DIRECTORY_CURSOR,
                Self::REPORT_TOO_LARGE,
                Self::INVALID_LEDGER_COMMAND,
                Self::INVALID_LEDGER_EVENT,
            ])
    }

    fn exact(
        error: &ConnectError,
        status: ErrorCode,
        code: &'static str,
        exit_code: u8,
    ) -> Option<ClientError> {
        (error.code == status && error.message.as_deref() == Some(code)).then_some(
            ClientError::RunRejected(Self {
                code,
                actor_required: code == "run_actor_required",
                exit_code,
                recovery: RecoveryAction::InspectOutcome,
                abandon_after_unix_ms: None,
            }),
        )
    }

    fn from_rpc(error: &ConnectError) -> Option<Self> {
        let (code, exit_code) = match error.code {
            ErrorCode::FailedPrecondition => {
                let message = error.message.as_deref()?;
                let code = Self::PRECONDITION_CODES
                    .iter()
                    .copied()
                    .find(|code| *code == message)?;
                (code, 5)
            }
            status => {
                let mut matching = Self::DIRECT_CODES
                    .iter()
                    .filter(|&&(candidate, _, _)| candidate == status);
                let fallback = matching.next()?;
                let &(_, code, exit_code) = matching
                    .find(|&&(_, code, _)| error.message.as_deref() == Some(code))
                    .unwrap_or(fallback);
                (code, exit_code)
            }
        };
        let (code, recovery) = match code {
            Self::INELIGIBLE_SESSION if has_identity_pending_detail(error) => {
                (Self::IDENTITY_PENDING, RecoveryAction::InteractWithAgent)
            }
            Self::INPUT_LEASE_ACTIVE => (code, RecoveryAction::RetrySameOperation),
            _ => (code, RecoveryAction::InspectOutcome),
        };
        Some(Self {
            code,
            actor_required: code == "run_actor_required"
                && matches!(
                    error.message.as_deref(),
                    Some("run_actor_required" | "Formation read is not authorized")
                ),
            exit_code,
            recovery,
            abandon_after_unix_ms: if code == Self::INPUT_LEASE_ACTIVE {
                delivery_input_lease_detail(error)
            } else {
                None
            },
        })
    }
}

fn delivery_input_lease_detail(error: &ConnectError) -> Option<i64> {
    error.details.iter().find_map(|detail| {
        if detail.type_url != DeliveryInputLeaseActive::FULL_NAME
            && detail.type_url != DeliveryInputLeaseActive::TYPE_URL
        {
            return None;
        }
        let value = detail.value.as_ref()?;
        let bytes = STANDARD_NO_PAD
            .decode(value)
            .or_else(|_| STANDARD.decode(value))
            .ok()?;
        let detail = DeliveryInputLeaseActive::decode_from_slice(&bytes).ok()?;
        (detail.abandon_after_unix_ms > 0).then_some(detail.abandon_after_unix_ms)
    })
}

/// A Team closure failed, with any known gaps in the correction notices.
#[derive(Debug, thiserror::Error)]
#[error("{error}")]
pub struct TeamCloseError {
    pub error: ClientError,
    pub unconfirmed_correction_roles: Vec<String>,
}

pub(crate) fn closure_notice_refusal(error: &ConnectError) -> Vec<String> {
    use azami_protocol::azami::v1::ClosureNoticeRefusal;
    error
        .details
        .iter()
        .find_map(|detail| {
            if detail.type_url != ClosureNoticeRefusal::FULL_NAME
                && detail.type_url != ClosureNoticeRefusal::TYPE_URL
            {
                return None;
            }
            let value = detail.value.as_ref()?;
            let bytes = STANDARD_NO_PAD
                .decode(value)
                .or_else(|_| STANDARD.decode(value))
                .ok()?;
            Some(
                ClosureNoticeRefusal::decode_from_slice(&bytes)
                    .ok()?
                    .unconfirmed_correction_roles,
            )
        })
        .unwrap_or_default()
}

#[cfg(test)]
#[test]
fn ledger_write_rejections_are_scoped_and_match_exact_codes() {
    let client = Client::new(
        "http://127.0.0.1:1",
        1000,
        Credential::Client(SecretString::from("fixture")),
    )
    .unwrap();
    let invalid_command = client.classify_ledger_write_rpc_error(
        ConnectError::invalid_argument("ledger_invalid_command"),
        false,
    );
    let invalid_event = client
        .classify_ledger_write_rpc_error(ConnectError::internal("ledger_invalid_event"), false);
    let oversized = || ConnectError::invalid_argument("report_body_too_large");
    let report = client.classify_ledger_write_rpc_error(oversized(), true);
    for (failure, code, exit) in [
        (invalid_command, "ledger_invalid_command", 2),
        (invalid_event, "ledger_invalid_event", 5),
        (report, "report_body_too_large", 2),
    ] {
        assert_eq!(
            (failure.code(), failure.exit_code(), failure.retry_safe()),
            (code, exit, false)
        );
    }
    assert_eq!(
        client
            .classify_ledger_write_rpc_error(oversized(), false)
            .code(),
        "invalid_arguments"
    );
    assert_eq!(
        client.classify_run_rpc_error(oversized()).code(),
        "invalid_arguments"
    );
    assert_eq!(
        client.classify_ledger_write_rpc_error(
            ConnectError::internal("ledger_invalid_event extra"),
            false,
        ),
        ClientError::ServerErrorUnknown
    );
}

fn has_identity_pending_detail(error: &ConnectError) -> bool {
    error.details.iter().any(|detail| {
        if detail.type_url != SeatingIssue::FULL_NAME && detail.type_url != SeatingIssue::TYPE_URL {
            return false;
        }
        let Some(value) = &detail.value else {
            return false;
        };
        let issue = STANDARD_NO_PAD
            .decode(value)
            .or_else(|_| STANDARD.decode(value))
            .ok()
            .and_then(|bytes| SeatingIssue::decode_from_slice(&bytes).ok());
        issue.is_some_and(|issue| {
            issue.reason == SeatingIssueReason::IdentityPending
                && issue.recovery_action == SeatingRecoveryAction::InteractWithAgent
        })
    })
}

/// Recovery guidance independent of CLI commands and display language.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RecoveryAction {
    InspectConfiguration,
    RestoreEnrollment,
    RestoreMember,
    UpdateClient,
    CheckVersion,
    RetrySameOperation,
    InspectOutcome,
    InteractWithAgent,
}

impl ClientError {
    /// Whether the server explicitly required an authorized Team actor.
    ///
    /// Other permission denials can share the public error code for compatibility.
    pub const fn explicitly_requires_team_actor(self) -> bool {
        matches!(self, Self::RunRejected(rejection) if rejection.actor_required)
    }

    /// Earliest abandonment time reported by the server, in Unix milliseconds.
    pub fn delivery_input_abandon_after_unix_ms(self) -> Option<i64> {
        match self {
            Self::RunRejected(rejection) => rejection.abandon_after_unix_ms,
            _ => None,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::InvalidConfiguration => "invalid_configuration",
            Self::EndpointRejected => "client_endpoint_rejected",
            Self::TlsFailed => "client_tls_failed",
            Self::AuthenticationFailed | Self::RemoteAuthenticationRejected => {
                "client_authentication_failed"
            }
            Self::WorkerPairingInvalid => "client_worker_pairing_invalid",
            Self::WorkerPairingExpired => "client_worker_pairing_expired",
            Self::WorkerPairingRevoked => "client_worker_pairing_revoked",
            Self::WorkerPairingScopeMismatch => "client_worker_pairing_scope_mismatch",
            Self::MemberCredentialRejected | Self::FormationIssuerChanged => {
                "client_member_credential_rejected"
            }
            Self::MemberBinding(stage) => stage.classification().code(),
            Self::ProtocolIncompatible
            | Self::RoleAdditionUnsupported
            | Self::DeliveryPayloadSizeUnsupported
            | Self::ExactMessageRecipientUnsupported => "client_protocol_incompatible",
            Self::WorkerRetirement(reason) => reason.code(),
            Self::WorkerOwnedCodexActivationBlocked => {
                azami_protocol::WORKER_OWNED_CODEX_ACTIVATION_BLOCKED
            }
            Self::ServerErrorUnknown => "client_server_error_unknown",
            Self::RunRejected(rejection) => rejection.code,
            Self::MessageRateLimited(_) => "message_rate_limited",
            Self::DeadlineExceeded
            | Self::WaitPreparationDeadlineExceeded(_)
            | Self::FormationReportReaderExpired => "client_deadline_exceeded",
            Self::Unavailable => "client_unavailable",
            Self::LedgerReaderUnavailable => "client_ledger_reader_unavailable",
            Self::LedgerReaderDeadlineExceeded => "client_ledger_reader_deadline_exceeded",
            Self::OutcomeUnknown => "client_outcome_unknown",
        }
    }

    /// Whether the caller can repeat the operation with the original inputs.
    pub fn retry_safe(self) -> bool {
        match self {
            Self::MemberBinding(stage) => stage.classification().retry_safe(),
            Self::RunRejected(rejection) => {
                rejection.recovery == RecoveryAction::RetrySameOperation
            }
            _ => matches!(
                self,
                Self::DeadlineExceeded
                    | Self::WaitPreparationDeadlineExceeded(_)
                    | Self::Unavailable
                    | Self::LedgerReaderUnavailable
                    | Self::LedgerReaderDeadlineExceeded
                    | Self::WorkerOwnedCodexActivationBlocked
            ),
        }
    }

    /// Exit classification shared by command and tool surfaces.
    pub fn exit_code(self) -> u8 {
        match self {
            Self::InvalidConfiguration => 78,
            Self::DeadlineExceeded
            | Self::WaitPreparationDeadlineExceeded(_)
            | Self::LedgerReaderDeadlineExceeded
            | Self::FormationReportReaderExpired => 7,
            Self::Unavailable
            | Self::LedgerReaderUnavailable
            | Self::WorkerOwnedCodexActivationBlocked => 8,
            Self::OutcomeUnknown => 9,
            Self::EndpointRejected => 10,
            Self::TlsFailed => 11,
            Self::AuthenticationFailed
            | Self::RemoteAuthenticationRejected
            | Self::WorkerPairingInvalid
            | Self::WorkerPairingExpired
            | Self::WorkerPairingRevoked
            | Self::WorkerPairingScopeMismatch => 12,
            Self::ProtocolIncompatible
            | Self::RoleAdditionUnsupported
            | Self::DeliveryPayloadSizeUnsupported
            | Self::ExactMessageRecipientUnsupported => 13,
            Self::WorkerRetirement(_) => 5,
            Self::ServerErrorUnknown => 14,
            Self::RunRejected(rejection) => rejection.exit_code,
            Self::MessageRateLimited(_) => 5,
            Self::MemberCredentialRejected | Self::FormationIssuerChanged => 15,
            Self::MemberBinding(stage) => stage.classification().exit_code(),
        }
    }

    pub fn next_action(self) -> RecoveryAction {
        match self {
            Self::InvalidConfiguration | Self::EndpointRejected | Self::TlsFailed => {
                RecoveryAction::InspectConfiguration
            }
            Self::AuthenticationFailed
            | Self::RemoteAuthenticationRejected
            | Self::WorkerPairingInvalid
            | Self::WorkerPairingExpired
            | Self::WorkerPairingRevoked
            | Self::WorkerPairingScopeMismatch => RecoveryAction::RestoreEnrollment,
            Self::MemberCredentialRejected | Self::FormationIssuerChanged => {
                RecoveryAction::RestoreMember
            }
            Self::MemberBinding(stage) => stage.classification().next_action(),
            Self::ProtocolIncompatible | Self::DeliveryPayloadSizeUnsupported => {
                RecoveryAction::UpdateClient
            }
            Self::RoleAdditionUnsupported
            | Self::ExactMessageRecipientUnsupported
            | Self::ServerErrorUnknown => RecoveryAction::CheckVersion,
            Self::DeadlineExceeded
            | Self::WaitPreparationDeadlineExceeded(_)
            | Self::FormationReportReaderExpired
            | Self::Unavailable
            | Self::LedgerReaderUnavailable
            | Self::LedgerReaderDeadlineExceeded
            | Self::WorkerOwnedCodexActivationBlocked => RecoveryAction::RetrySameOperation,
            Self::RunRejected(rejection) => rejection.recovery,
            Self::OutcomeUnknown | Self::WorkerRetirement(_) | Self::MessageRateLimited(_) => {
                RecoveryAction::InspectOutcome
            }
        }
    }
}

/// Connection inputs supplied by the caller after configuration resolution.
#[derive(Clone)]
pub struct Client {
    origin: Uri,
    unary_budget: Duration,
    replayable_unary_budget: Duration,
    credential: Credential,
    private_roots: Option<rustls::RootCertStore>,
    delivery_offers: bool,
    direct_delivery: bool,
    worker_display_name: Option<String>,
    coordinator_guides: bool,
    seating_notices: bool,
    owned_observations: bool,
    owned_task_delivery: bool,
}

/// A negotiated, read-only report channel for one verified Member binding.
/// Discard it after a transport failure and negotiate a replacement.
pub struct ReportReader {
    owner: Client,
    client: FormationServiceClient<OriginTransport>,
    bearer: HeaderValue,
}

impl ReportReader {
    /// Read one page with the existing unary budget and error classification.
    pub async fn read(
        &self,
        request: ListAssignmentReportsRequest,
    ) -> Result<ListAssignmentReportsResponse, ClientError> {
        let deadline = deadline_after(self.owner.unary_budget_for(ReplayPolicy::ReadOnly))?;
        timeout_at(
            deadline,
            self.client.list_assignment_reports_with_options(
                request,
                call_options(&self.bearer, deadline)?,
            ),
        )
        .await
        .map_err(|_| ClientError::DeadlineExceeded)?
        .map(|response| response.into_owned())
        .map_err(|error| self.owner.classify_run_rpc_error(error))
    }
}

/// The acknowledged input lease. It can only be consumed once by the caller.
#[derive(Debug)]
pub struct DeliveryInputPermit {
    admission_event_id: String,
    delivery_id: String,
    expected_session_id: String,
    connection_generation: String,
    deadline: Instant,
    suspend_deadline: Duration,
}

impl DeliveryInputPermit {
    pub fn admission_event_id(&self) -> &str {
        &self.admission_event_id
    }

    /// The original absolute deadline on the shared suspend-aware host clock.
    pub fn suspend_deadline(&self) -> Duration {
        self.suspend_deadline
    }

    /// Consume the permit for its original session and generation.
    ///
    /// The caller checks the returned deadline before starting any input. An
    /// expired acknowledged permit can still identify definitive non-submission.
    pub fn into_deadline(
        self,
        delivery_id: &str,
        expected_session_id: &str,
        connection_generation: &str,
    ) -> Option<std::time::Instant> {
        self.deadline_for(delivery_id, expected_session_id, connection_generation)
    }

    /// Verify the permit scope and calculate the current local deadline.
    pub fn deadline_for(
        &self,
        delivery_id: &str,
        expected_session_id: &str,
        connection_generation: &str,
    ) -> Option<std::time::Instant> {
        // Sample Instant first so a pause between clock reads can only
        // shorten the deadline passed to the adapter.
        let now = Instant::now();
        self.deadline_at(
            delivery_id,
            expected_session_id,
            connection_generation,
            now,
            suspend_aware_now(),
        )
    }

    /// Check the lease again immediately before issuing native input.
    pub fn is_expired(&self) -> bool {
        Instant::now() >= self.deadline
            || suspend_aware_now().is_none_or(|now| now >= self.suspend_deadline)
    }

    fn deadline_at(
        &self,
        delivery_id: &str,
        expected_session_id: &str,
        connection_generation: &str,
        now: Instant,
        suspend_now: Option<Duration>,
    ) -> Option<std::time::Instant> {
        if self.delivery_id != delivery_id
            || self.expected_session_id != expected_session_id
            || self.connection_generation != connection_generation
        {
            return None;
        }
        // A failed clock read expires the permit but keeps its identity
        // available for the definitive non-submission report.
        let remaining = suspend_now
            .map(|reading| self.suspend_deadline.saturating_sub(reading))
            .unwrap_or_default();
        let deadline = now.checked_add(remaining).unwrap_or(now).min(self.deadline);
        Some(deadline.into_std())
    }
}

#[cfg(target_os = "linux")]
/// Monotonic host time, including suspension, shared by local Worker processes.
pub fn suspend_aware_now() -> Option<Duration> {
    use rustix::time::{DynamicClockId, clock_gettime_dynamic};

    // CLOCK_BOOTTIME advances across system suspend.
    clock_gettime_dynamic(DynamicClockId::Boottime)
        .ok()?
        .try_into()
        .ok()
}

#[cfg(target_os = "macos")]
/// Monotonic host time, including suspension, shared by local Worker processes.
pub fn suspend_aware_now() -> Option<Duration> {
    use nix::{libc::CLOCK_MONOTONIC_RAW, time::ClockId};

    // Darwin implements CLOCK_MONOTONIC_RAW with mach_continuous_time, so
    // it advances during system sleep and is independent of wall-clock edits.
    let reading = ClockId::from_raw(CLOCK_MONOTONIC_RAW).now().ok()?;
    let seconds = u64::try_from(reading.tv_sec()).ok()?;
    let nanos = u32::try_from(reading.tv_nsec()).ok()?;
    (nanos < 1_000_000_000).then(|| Duration::new(seconds, nanos))
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
/// Monotonic host time, including suspension, shared by local Worker processes.
pub fn suspend_aware_now() -> Option<Duration> {
    None
}

/// The authenticated transport for one Worker connection generation.
#[derive(Clone)]
pub struct ConnectedWorker {
    origin: Uri,
    window_reconnect_supported: bool,
    node_id: String,
    generation: String,
    observations_supported: bool,
    continuation_supported: bool,
    observation_continuity_supported: bool,
    owned_observations_supported: bool,
    owned_task_delivery_supported: bool,
    owned_receipts_supported: bool,
    receipts_supported: bool,
    late_receipts_supported: bool,
    delivery_input_supported: bool,
    delivery_offers_supported: bool,
    direct_delivery_supported: bool,
    codex_delivery_checks_supported: bool,
    codex_awaiting_pickup_supported: bool,
    direct_receipts: Arc<Mutex<Vec<DirectReceiptWatch>>>,
    delivery_payload_size_supported: bool,
    delivery_recovery_supported: bool,
    cancellation_notices_supported: bool,
    retirement_supported: bool,
    client: WorkerServiceClient<OriginTransport>,
    delivery_transport: OriginTransport,
    bearer: HeaderValue,
    unary_budget: Duration,
}

/// Prompt evidence attached to one direct offer while the Worker is submitting it.
#[derive(Default)]
pub struct DirectStart {
    route: Mutex<Option<DirectDeliveryRoute>>,
    observed: Notify,
}

impl DirectStart {
    /// Return the route whose input has started a prompt, if observed.
    #[must_use]
    pub fn route(&self) -> Option<DirectDeliveryRoute> {
        *self.route.lock().expect("direct start evidence")
    }

    /// Wait for the hook to confirm input while a retry is pending.
    pub async fn wait_for_start(&self) {
        if self.route().is_none() {
            self.observed.notified().await;
        }
    }

    fn observe(&self, evidence: DirectDeliveryRoute) {
        *self.route.lock().expect("direct start evidence") = Some(evidence);
        self.observed.notify_one();
    }
}

struct DirectReceiptWatch {
    reference: String,
    digest: [u8; 32],
    session: String,
    route: DirectDeliveryRoute,
    started: Weak<DirectStart>,
}

/// A negotiated channel for preparing and exchanging a verified Member binding.
pub struct MemberCredentialExchange {
    client: WorkerServiceClient<OriginTransport>,
    bearer: HeaderValue,
    unary_budget: Duration,
}

/// The observed revision and single-use proof returned before local verification.
pub struct PreparedMemberCredential {
    revision: MemberCredentialRevision,
    proof: HeaderValue,
}

impl MemberCredentialExchange {
    /// Read the current Member binding revision before verifying it locally.
    pub async fn prepare_member_credential(
        &self,
        binding: MemberCredentialBinding,
    ) -> Result<PreparedMemberCredential, ClientError> {
        let response = self
            .member_credential_unary(async |client, options| {
                client
                    .prepare_member_credential_with_options(binding, options)
                    .await
            })
            .await
            .map_err(|error| {
                member_stage_deadline(error, MemberBindingFailure::PreparationTimedOut)
            })?;
        let (headers, revision, _) = response.into_owned_parts();
        if revision.connection_generation.is_empty() || revision.binding_token.is_empty() {
            return Err(ClientError::ProtocolIncompatible);
        }
        let mut proof = headers
            .get(MEMBER_PREPARATION_HEADER)
            .filter(|proof| !proof.is_empty())
            .cloned()
            .ok_or(ClientError::ProtocolIncompatible)?;
        proof.set_sensitive(true);
        Ok(PreparedMemberCredential { revision, proof })
    }

    /// Exchange a locally verified binding using this client's Worker credential.
    ///
    /// This call uses the server's current Worker connection and cannot replace
    /// it. The caller must verify the binding locally before each exchange.
    pub async fn exchange_member_credential(
        &self,
        binding: MemberCredentialBinding,
        preparation: PreparedMemberCredential,
    ) -> Result<Credential, ClientError> {
        let response = self
            .member_credential_unary(async |client, options| {
                client
                    .exchange_member_credential_with_options(
                        ExchangeMemberCredentialRequest {
                            binding: binding.into(),
                            revision: preparation.revision.into(),
                            ..Default::default()
                        },
                        options.with_header(MEMBER_PREPARATION_HEADER, preparation.proof),
                    )
                    .await
            })
            .await
            .map_err(|error| {
                member_stage_deadline(error, MemberBindingFailure::ExchangeTimedOut)
            })?;
        let (headers, _, _) = response.into_owned_parts();
        headers
            .get(MEMBER_CREDENTIAL_HEADER)
            .and_then(|value| value.to_str().ok())
            .filter(|value| !value.is_empty())
            .map(|value| Credential::Member(SecretString::from(value)))
            .ok_or(ClientError::ProtocolIncompatible)
    }

    async fn member_credential_unary<T>(
        &self,
        call: impl AsyncFnOnce(
            &WorkerServiceClient<OriginTransport>,
            CallOptions,
        ) -> Result<T, ConnectError>,
    ) -> Result<T, ClientError> {
        let deadline = deadline_after(self.unary_budget)?;
        timeout_at(
            deadline,
            call(&self.client, call_options(&self.bearer, deadline)?),
        )
        .await
        .map_err(|_| ClientError::DeadlineExceeded)?
        .map_err(member_verification_rpc_error)
    }
}

fn member_verification_rpc_error(error: ConnectError) -> ClientError {
    use MemberBindingFailure as Stage;
    use azami_protocol::{
        MEMBER_OBSERVATION_CHANGED, MEMBER_OBSERVATION_UNAVAILABLE, MEMBER_PREPARATION_EXPIRED,
    };
    match (error.code, error.message.as_deref()) {
        (ErrorCode::Internal, _) if response_interrupted(&error) => ClientError::Unavailable,
        (ErrorCode::PermissionDenied, Some(MEMBER_OBSERVATION_UNAVAILABLE)) => {
            ClientError::MemberBinding(Stage::ObservationMissing)
        }
        (ErrorCode::Unavailable, Some(MEMBER_OBSERVATION_UNAVAILABLE)) => {
            ClientError::MemberBinding(Stage::ObservationUnavailable(None))
        }
        (ErrorCode::PermissionDenied, Some(MEMBER_OBSERVATION_CHANGED)) => {
            ClientError::MemberBinding(Stage::BindingChanged)
        }
        (ErrorCode::PermissionDenied, Some(MEMBER_PREPARATION_EXPIRED)) => {
            ClientError::MemberBinding(Stage::PreparationExpired)
        }
        (ErrorCode::PermissionDenied, Some(azami_protocol::CODEX_OWNED_LAUNCH_REQUIRED)) => {
            RunRejection::from_rpc(&error).map_or(
                ClientError::MemberCredentialRejected,
                ClientError::RunRejected,
            )
        }
        (ErrorCode::PermissionDenied, _) => ClientError::MemberCredentialRejected,
        (ErrorCode::Unimplemented, _) => ClientError::ProtocolIncompatible,
        _ => worker_rpc_error(error),
    }
}

fn member_stage_deadline(error: ClientError, stage: MemberBindingFailure) -> ClientError {
    match error {
        ClientError::DeadlineExceeded => ClientError::MemberBinding(stage),
        _ => error,
    }
}

/// The outbound delivery subscription for one connected Worker.
pub struct DeliverySubscription {
    stream:
        ServerStream<ObservedBody, azami_protocol::azami::v1::__buffa::view::DeliveryView<'static>>,
    body_ended: Arc<AtomicBool>,
}

impl DeliverySubscription {
    /// Receive the next delivery. A closed stream has no further deliveries.
    pub async fn receive(&mut self) -> Result<Option<Delivery>, ClientError> {
        self.stream
            .message::<Delivery>()
            .await
            .map(|delivery| delivery.map(|delivery| delivery.to_owned_message()))
            .map_err(|error| {
                // Connect maps a transport read error or EOF without an end
                // envelope to Internal without preserving its origin. Valid
                // end envelopes are decoded before the next body poll.
                if error.code == ErrorCode::Internal && self.body_ended.load(Ordering::Relaxed) {
                    ClientError::Unavailable
                } else {
                    worker_rpc_error(error)
                }
            })
    }
}

/// Whether the server applied a report or needs a fresh snapshot.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WorkerObservationOutcome {
    Accepted,
    SnapshotRequired,
}

fn filter_worker_observations(
    report: &mut WorkerObservationReport,
    continuity_supported: bool,
    owned_supported: bool,
) {
    let filter = |pane: &mut ObservedPane| {
        if pane.session.as_option().is_some_and(|session| {
            (!continuity_supported && session.continuity_only)
                || (!owned_supported
                    && (session.owned_launch.as_option().is_some()
                        || !ExternalSession::classify(&session.session_id).is_native()))
        }) {
            pane.session = None.into();
        }
    };
    match report {
        WorkerObservationReport::Snapshot(snapshot) => snapshot.panes.iter_mut().for_each(filter),
        WorkerObservationReport::PaneUpdated(pane) => filter(pane),
        _ => {}
    }
}

impl ConnectedWorker {
    /// Whether both peers support Messages sent directly to the current pane.
    pub const fn supports_direct_delivery(&self) -> bool {
        self.direct_delivery_supported
    }

    pub const fn supports_codex_delivery_checks(&self) -> bool {
        self.codex_delivery_checks_supported
    }

    /// Whether the Server can record queue evidence without settling the offer.
    pub const fn supports_codex_awaiting_pickup(&self) -> bool {
        self.codex_awaiting_pickup_supported
    }

    /// Correlate prompt evidence with the current native submission.
    pub fn watch_direct_start(
        &self,
        reference: &str,
        digest: [u8; 32],
        session: &str,
        route: DirectDeliveryRoute,
        started: &Arc<DirectStart>,
    ) {
        if reference.is_empty() {
            return;
        }
        let started = Arc::downgrade(started);
        let mut watches = self.direct_receipts.lock().expect("direct receipt watches");
        watches.retain(|watch| watch.started.strong_count() != 0);
        if watches.iter().any(|watch| {
            watch.reference == reference
                && watch.session == session
                && watch.started.ptr_eq(&started)
        }) {
            return;
        }
        watches.push(DirectReceiptWatch {
            reference: reference.into(),
            digest,
            session: session.into(),
            route,
            started,
        });
    }

    fn observe_direct_start(&self, request: &RecordDeliveryReceiptRequest) {
        let (Some(receipt), Some(evidence)) = (
            request.receipt.as_option(),
            request.hook_evidence.as_option(),
        ) else {
            return;
        };
        if receipt.stage.as_known() != Some(ReceiptStage::TurnStarted)
            || receipt.source.as_known() != Some(ReceiptSource::AgentHook)
        {
            return;
        }
        let watches = self.direct_receipts.lock().expect("direct receipt watches");
        let mut matching = watches.iter().filter_map(|watch| {
            if watch.reference == receipt.delivery_id
                && watch.session == evidence.session_id
                && evidence.token_digest.as_slice() == watch.digest
            {
                Some((watch.started.upgrade()?, watch.route))
            } else {
                None
            }
        });
        if let Some((started, route)) = matching.next()
            && matching.next().is_none()
        {
            started.observe(route);
        }
    }

    /// Report the outcome of a direct offer from this connection.
    pub async fn report_direct_delivery_outcome(
        &self,
        mut request: azami_protocol::azami::v1::ReportDirectDeliveryOutcomeRequest,
    ) -> Result<(), ClientError> {
        if !self.supports_direct_delivery() {
            return Err(ClientError::ProtocolIncompatible);
        }
        request.connection_generation.clone_from(&self.generation);
        let deadline = deadline_after(self.unary_budget)?;
        let client = azami_protocol::azami::v1::DirectDeliveryServiceClient::new(
            self.delivery_transport.clone(),
            self.client.config().clone(),
        );
        timeout_at(
            deadline,
            client.report_direct_delivery_outcome_with_options(
                request,
                call_options(&self.bearer, deadline)?,
            ),
        )
        .await
        .map_err(|_| ClientError::DeadlineExceeded)?
        .map(|_| ())
        .map_err(delivery_rpc_error)
    }

    /// Whether both peers negotiated the current owned-launch observations.
    pub fn supports_owned_observations(&self) -> bool {
        self.owned_observations_supported
    }

    pub fn supports_owned_task_delivery(&self) -> bool {
        self.owned_task_delivery_supported && self.delivery_input_supported
    }

    /// The deployment to which this Worker is connected.
    pub fn origin(&self) -> &Uri {
        &self.origin
    }

    /// Whether this Server can authorize a window-aware reconnect.
    pub fn supports_window_reconnect(&self) -> bool {
        self.window_reconnect_supported
    }

    pub fn node_id(&self) -> &str {
        &self.node_id
    }

    pub fn generation(&self) -> &str {
        &self.generation
    }

    /// Renew the lease for this generation.
    pub async fn heartbeat(&self) -> Result<(), ClientError> {
        let deadline = deadline_after(self.unary_budget)?;
        let options = call_options(&self.bearer, deadline)?;
        timeout_at(
            deadline,
            self.client.worker_heartbeat_with_options(
                WorkerHeartbeatRequest {
                    connection_generation: self.generation.clone(),
                    ..Default::default()
                },
                options,
            ),
        )
        .await
        .map_err(|_| ClientError::DeadlineExceeded)?
        .map_err(worker_rpc_error)?;
        Ok(())
    }

    /// Negotiate reservation quiescence on this authenticated generation.
    ///
    /// # Errors
    /// Refuses peers that cannot acknowledge the exact requested action.
    pub async fn retire_delivery_generation(
        &self,
        transition_id: &str,
        action: WorkerRetirementAction,
    ) -> Result<(), ClientError> {
        if !self.retirement_supported {
            return Err(ClientError::WorkerRetirement(
                WorkerRetirementRefusal::Unsupported,
            ));
        }
        let retirement = WorkerRetirement {
            action: action.into(),
            transition_id: transition_id.to_owned(),
            ..Default::default()
        };
        let deadline = deadline_after(self.unary_budget)?;
        let attempt = async |deadline| {
            let options = call_options(&self.bearer, deadline)?;
            timeout_at(
                deadline,
                self.client.retire_worker_generation_with_options(
                    RetireWorkerGenerationRequest {
                        connection_generation: self.generation.clone(),
                        retirement: retirement.clone().into(),
                        ..Default::default()
                    },
                    options,
                ),
            )
            .await
            .map_err(|_| ClientError::DeadlineExceeded)?
            .map_err(retirement_rpc_error)
        };
        // Only Check is read-only. A possibly executed Pause, Seal or Release
        // still follows the existing handover recovery.
        let response = if action == WorkerRetirementAction::Check {
            retry_unavailable(deadline, attempt).await?
        } else {
            attempt(deadline).await?
        }
        .into_owned();
        if response.retirement.as_option() != Some(&retirement) {
            return Err(ClientError::ProtocolIncompatible);
        }
        Ok(())
    }

    /// Whether both peers negotiated observation reporting for this connection.
    pub fn supports_observations(&self) -> bool {
        self.observations_supported
    }

    /// Report the next observation for this authenticated generation.
    pub async fn report_observations(
        &self,
        sequence: u64,
        report: WorkerObservationReport,
    ) -> Result<WorkerObservationOutcome, ClientError> {
        self.report_terminal_observation(sequence, report, false)
            .await
    }

    /// Report an observation, optionally carrying a verified native terminal hangup.
    pub async fn report_terminal_observation(
        &self,
        sequence: u64,
        mut report: WorkerObservationReport,
        native_window_closed: bool,
    ) -> Result<WorkerObservationOutcome, ClientError> {
        if !self.supports_observations() {
            return Err(ClientError::ProtocolIncompatible);
        }
        filter_worker_observations(
            &mut report,
            self.observation_continuity_supported,
            self.owned_observations_supported,
        );
        let request = ReportObservationsRequest {
            connection_generation: self.generation.clone(),
            sequence,
            native_window_closed,
            report: Some(report),
            ..Default::default()
        };
        // The projection returns the same outcome for an identical replay.
        let result = with_one_retry(self.unary_budget, async |deadline| {
            timeout_at(
                deadline,
                self.client.report_observations_with_options(
                    request.clone(),
                    call_options(&self.bearer, deadline)?,
                ),
            )
            .await
            .map_err(|_| ClientError::DeadlineExceeded)?
            .map(|response| response.into_owned())
            .map_err(worker_rpc_error)
        })
        .await?;
        match result.outcome {
            Some(report_observations_response::Outcome::AcceptedSequence(accepted))
                if accepted == sequence =>
            {
                Ok(WorkerObservationOutcome::Accepted)
            }
            Some(report_observations_response::Outcome::SnapshotRequired(_)) => {
                Ok(WorkerObservationOutcome::SnapshotRequired)
            }
            _ => Err(ClientError::ProtocolIncompatible),
        }
    }

    /// Whether the authenticated generation negotiated continuation use.
    pub fn supports_continuations(&self) -> bool {
        self.continuation_supported
    }

    /// Submit one continuation operation without retrying a possible mutation.
    pub async fn claim_continuation_seat(
        &self,
        mut request: azami_protocol::azami::v1::ClaimContinuationSeatRequest,
    ) -> Result<azami_protocol::azami::v1::ClaimContinuationSeatResponse, ClientError> {
        if !self.supports_continuations() {
            return Err(ClientError::ProtocolIncompatible);
        }
        request.connection_generation.clone_from(&self.generation);
        let deadline = deadline_after(self.unary_budget)?;
        timeout_at(
            deadline,
            self.client.claim_continuation_seat_with_options(
                request,
                call_options(&self.bearer, deadline)?,
            ),
        )
        .await
        .map_err(|_| ClientError::DeadlineExceeded)?
        .map(|response| response.into_owned())
        .map_err(worker_rpc_error)
    }

    /// Send a single explicit reconnect or read-only reconciliation request.
    pub async fn reconnect_member_seat(
        &self,
        mut request: azami_protocol::azami::v1::ReconnectMemberSeatRequest,
    ) -> Result<azami_protocol::azami::v1::ReconnectMemberSeatResponse, ClientError> {
        request.connection_generation.clone_from(&self.generation);
        let deadline = deadline_after(self.unary_budget)?;
        timeout_at(
            deadline,
            self.client
                .reconnect_member_seat_with_options(request, call_options(&self.bearer, deadline)?),
        )
        .await
        .map_err(|_| ClientError::DeadlineExceeded)?
        .map(|response| response.into_owned())
        .map_err(|error| {
            if error.code == ErrorCode::Unimplemented {
                ClientError::ProtocolIncompatible
            } else {
                worker_rpc_error(error)
            }
        })
    }

    /// Whether both peers support durable Delivery receipts.
    pub fn supports_delivery_receipts(&self) -> bool {
        self.receipts_supported
    }

    /// Whether both peers support the one-time input permit and its outcomes.
    pub fn supports_delivery_input(&self) -> bool {
        self.delivery_input_supported
    }

    /// Persists the hook binding before input. Keep the command ID on retries.
    pub async fn bind_delivery_session(
        &self,
        request: BindDeliverySessionRequest,
    ) -> Result<String, ClientError> {
        Ok(self
            .bind_delivery_session_with_reference(request)
            .await?
            .event_id)
    }

    /// Persist the binding and report whether the proposed short reference was registered.
    pub async fn bind_delivery_session_with_reference(
        &self,
        mut request: BindDeliverySessionRequest,
    ) -> Result<azami_protocol::azami::v1::BindDeliverySessionResponse, ClientError> {
        if !self.supports_delivery_receipts() {
            return Err(ClientError::ProtocolIncompatible);
        }
        request.connection_generation.clone_from(&self.generation);
        let response = self
            .delivery_reply(async |client, options| {
                client
                    .bind_delivery_session_with_options(request.clone(), options)
                    .await
                    .map(|response| response.into_owned())
            })
            .await?;
        if response.event_id.is_empty() {
            return Err(ClientError::ProtocolIncompatible);
        }
        Ok(response)
    }

    /// Request the sole admission for a bound Delivery in a single RPC attempt.
    /// A missing response leaves the Delivery for reconciliation.
    pub async fn begin_delivery_input(
        &self,
        delivery_id: &str,
        expected_session_id: &str,
        bind_event_id: &str,
    ) -> Result<DeliveryInputPermit, ClientError> {
        self.begin_delivery_input_with_body(delivery_id, expected_session_id, bind_event_id, false)
            .await
            .map(|(permit, _)| permit)
    }

    /// Request the input permit and, for a private route, its optional Message body.
    pub async fn begin_delivery_input_with_body(
        &self,
        delivery_id: &str,
        expected_session_id: &str,
        bind_event_id: &str,
        accepts_private_message_body: bool,
    ) -> Result<(DeliveryInputPermit, Option<String>), ClientError> {
        if !self.delivery_input_supported {
            return Err(ClientError::ProtocolIncompatible);
        }
        let request = BeginDeliveryInputRequest {
            delivery_id: delivery_id.to_owned(),
            expected_session_id: expected_session_id.to_owned(),
            connection_generation: self.generation.clone(),
            bind_event_id: bind_event_id.to_owned(),
            accepts_private_message_body,
            ..Default::default()
        };
        let started = Instant::now();
        let suspend_started = suspend_aware_now().ok_or(ClientError::ProtocolIncompatible)?;
        let rpc_deadline = deadline_after(self.unary_budget)?;
        let response = timeout_at(
            rpc_deadline,
            self.client.begin_delivery_input_with_options(
                request,
                call_options(&self.bearer, rpc_deadline)?,
            ),
        )
        .await
        .map_err(|_| ClientError::OutcomeUnknown)?
        .map_err(|error| {
            let classified = delivery_rpc_error(error);
            if classified.retry_safe() {
                ClientError::OutcomeUnknown
            } else {
                classified
            }
        })?
        .into_owned();
        if response.admission_event_id.is_empty() || response.validity_ms == 0 {
            return Err(ClientError::ProtocolIncompatible);
        }
        let lease = Duration::from_millis(response.validity_ms);
        let suspend_deadline = suspend_started
            .checked_add(lease)
            .ok_or(ClientError::ProtocolIncompatible)?;
        let deadline = started
            .checked_add(lease)
            .ok_or(ClientError::ProtocolIncompatible)?;
        Ok((
            DeliveryInputPermit {
                admission_event_id: response.admission_event_id,
                delivery_id: delivery_id.to_owned(),
                expected_session_id: expected_session_id.to_owned(),
                connection_generation: self.generation.clone(),
                deadline,
                suspend_deadline,
            },
            response.private_message_body,
        ))
    }

    /// Sends existing evidence. Retrying does not send any agent input.
    pub async fn record_delivery_receipt(
        &self,
        mut request: RecordDeliveryReceiptRequest,
    ) -> Result<String, ClientError> {
        if self.supports_direct_delivery() {
            self.observe_direct_start(&request);
        }
        if !self.supports_delivery_receipts() {
            return Err(ClientError::ProtocolIncompatible);
        }
        if (request.require_input_admission && !self.late_receipts_supported)
            || (request.owned_evidence.as_option().is_some() && !self.owned_receipts_supported)
        {
            return Err(ClientError::ProtocolIncompatible);
        }
        request.connection_generation = Some(self.generation.clone());
        self.delivery_command(async |client, options| {
            client
                .record_delivery_receipt_with_options(request.clone(), options)
                .await
                .map(|response| response.into_owned().event_id)
        })
        .await
    }

    async fn delivery_command(
        &self,
        send: impl AsyncFn(
            &WorkerServiceClient<OriginTransport>,
            CallOptions,
        ) -> Result<String, ConnectError>,
    ) -> Result<String, ClientError> {
        let event_id = self.delivery_reply(send).await?;
        if event_id.is_empty() {
            return Err(ClientError::ProtocolIncompatible);
        }
        Ok(event_id)
    }

    async fn delivery_reply<T>(
        &self,
        send: impl AsyncFn(
            &WorkerServiceClient<OriginTransport>,
            CallOptions,
        ) -> Result<T, ConnectError>,
    ) -> Result<T, ClientError> {
        with_one_retry(self.unary_budget, async |deadline| {
            timeout_at(
                deadline,
                send(&self.client, call_options(&self.bearer, deadline)?),
            )
            .await
            .map_err(|_| ClientError::DeadlineExceeded)?
            .map_err(delivery_rpc_error)
        })
        .await
    }

    /// Whether the server supports a typed oversized-payload deferral.
    #[must_use]
    pub const fn supports_payload_size_deferral(&self) -> bool {
        self.delivery_payload_size_supported
    }

    /// Whether both peers support non-submitting Delivery recovery checks.
    pub const fn supports_delivery_recovery(&self) -> bool {
        self.delivery_recovery_supported
    }

    /// Whether both peers support Task cancellation notices.
    pub const fn supports_cancellation_notices(&self) -> bool {
        self.cancellation_notices_supported
    }

    /// Report a read-only readiness check; this never consumes input admission.
    pub async fn report_delivery_recovery(
        &self,
        mut request: azami_protocol::azami::v1::ReportDeliveryRecoveryRequest,
    ) -> Result<String, ClientError> {
        if !self.supports_delivery_recovery() {
            return Err(ClientError::ProtocolIncompatible);
        }
        if request.outcome.as_known() == Some(DeliveryRecoveryOutcome::PayloadTooLarge)
            && !self.supports_payload_size_deferral()
        {
            return Err(ClientError::DeliveryPayloadSizeUnsupported);
        }
        request.connection_generation.clone_from(&self.generation);
        self.delivery_command(async |client, options| {
            client
                .report_delivery_recovery_with_options(request.clone(), options)
                .await
                .map(|response| response.into_owned().check_id)
        })
        .await
    }

    /// Reports no input for the original Delivery.
    ///
    /// After admission, the request must name the original admission Event.
    pub async fn report_delivery_deferral(
        &self,
        mut request: ReportDeliveryDeferralRequest,
    ) -> Result<String, ClientError> {
        if !self.delivery_offers_supported
            || (request.non_submission.as_option().is_some() && !self.delivery_input_supported)
        {
            return Err(ClientError::ProtocolIncompatible);
        }
        if request.reason.as_known() == Some(DeliveryDeferralReason::PayloadTooLarge)
            && !self.supports_payload_size_deferral()
        {
            return Err(ClientError::DeliveryPayloadSizeUnsupported);
        }
        request.connection_generation.clone_from(&self.generation);
        self.delivery_command(async |client, options| {
            client
                .report_delivery_deferral_with_options(request.clone(), options)
                .await
                .map(|response| response.into_owned().event_id)
        })
        .await
    }

    /// Open the delivery stream with a deadline on opening and a separate heartbeat lease.
    pub async fn subscribe_deliveries(&self) -> Result<DeliverySubscription, ClientError> {
        let deadline = deadline_after(self.unary_budget)?;
        let options = CallOptions::default().with_header(AUTHORIZATION, self.bearer.clone());
        let body_ended = Arc::new(AtomicBool::new(false));
        let client = WorkerServiceClient::new(
            self.delivery_transport
                .clone()
                .observe_body(BodyObservation::EndOrError(Arc::clone(&body_ended))),
            self.client.config().clone(),
        );
        timeout_at(
            deadline,
            client.subscribe_deliveries_with_options(
                SubscribeDeliveriesRequest {
                    connection_generation: Some(self.generation.clone()),
                    ..Default::default()
                },
                options,
            ),
        )
        .await
        .map_err(|_| ClientError::DeadlineExceeded)?
        .map(|stream| DeliverySubscription { stream, body_ended })
        .map_err(worker_rpc_error)
    }
}

#[derive(Clone, Copy)]
enum ReplayPolicy {
    ReadOnly,
    Mutation,
    IdempotentCommand { has_command_id: bool },
    Report { has_command_id: bool },
    UnreconciledReport,
}

struct PreparedFormationAttempt {
    client: FormationServiceClient<OriginTransport>,
    options: CallOptions,
    replay_safe: bool,
    response_failed: Option<Arc<AtomicBool>>,
}

impl ReplayPolicy {
    fn permits_replay(self, wire_version: u32) -> bool {
        match self {
            Self::ReadOnly => true,
            Self::Mutation | Self::UnreconciledReport => false,
            Self::IdempotentCommand { has_command_id } | Self::Report { has_command_id } => {
                wire_version == 1 && has_command_id
            }
        }
    }
}

/// A connection for reporting managed Claude lifecycle evidence.
pub use azami_protocol::azami::v1::{
    ManagedClaudePhase, ManagedRestartStatus, ReportManagedClaudeRequest,
    RequestManagedRestartRequest,
};

pub struct ManagedLaunchChannel {
    client: WorkerServiceClient<OriginTransport>,
    bearer: HeaderValue,
    budget: Duration,
}

/// Open server-side liveness for one locally connected parent.
pub struct ManagedLaunchWatch {
    pub connection: String,
    stream: ServerStream<
        ObservedBody,
        azami_protocol::azami::v1::__buffa::view::ManagedRestartStatusView<'static>,
    >,
}

impl ManagedLaunchWatch {
    pub async fn closed(&mut self) {
        let _ = self.stream.message::<ManagedRestartStatus>().await;
    }
}

impl ManagedLaunchChannel {
    pub async fn watch(
        &self,
        request: ReportManagedClaudeRequest,
    ) -> Result<ManagedLaunchWatch, ClientError> {
        let deadline = deadline_after(self.budget)?;
        let options = CallOptions::default().with_header(AUTHORIZATION, self.bearer.clone());
        timeout_at(deadline, async {
            let mut stream = self
                .client
                .watch_managed_claude_with_options(request, options)
                .await
                .map_err(worker_rpc_error)?;
            let first = stream
                .message::<ManagedRestartStatus>()
                .await
                .map_err(worker_rpc_error)?
                .ok_or(ClientError::Unavailable)?
                .to_owned_message();
            if first.parent_connection.is_empty() {
                return Err(ClientError::ProtocolIncompatible);
            }
            Ok(ManagedLaunchWatch {
                connection: first.parent_connection,
                stream,
            })
        })
        .await
        .map_err(|_| ClientError::DeadlineExceeded)?
    }

    /// Report one lifecycle observation. A lost claim response is never replayed here.
    pub async fn report(
        &self,
        request: azami_protocol::azami::v1::ReportManagedClaudeRequest,
    ) -> Result<azami_protocol::azami::v1::ManagedRestartStatus, ClientError> {
        let deadline = deadline_after(self.budget)?;
        timeout_at(
            deadline,
            self.client
                .report_managed_claude_with_options(request, call_options(&self.bearer, deadline)?),
        )
        .await
        .map_err(|_| ClientError::DeadlineExceeded)?
        .map(|response| response.into_owned())
        .map_err(worker_rpc_error)
    }
}

/// A pending Worker registration and its one-time pairing input.
pub struct WorkerPairing {
    pub node_id: String,
    pub pairing_input: SecretString,
}

/// A Worker enrollment result. Store the credential before connecting the Worker.
pub struct WorkerEnrollment {
    pub node_id: String,
    pub credential: SecretString,
}

fn valid_enrolled_client_id(id: &str) -> bool {
    id.strip_prefix("credential:").is_some_and(is_hex_id)
}

fn is_hex_id(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_hexdigit())
}

impl Client {
    /// Open a channel using the saved Worker credential without owning the delivery subscription.
    pub async fn managed_launch_channel(&self) -> Result<ManagedLaunchChannel, ClientError> {
        if !matches!(self.credential, Credential::Worker(_)) {
            return Err(ClientError::AuthenticationFailed);
        }
        let (transport, config, bearer) = self.prepare()?;
        let handshake = HandshakeServiceClient::new(transport.clone(), config.clone());
        self.handshake(
            &handshake,
            &bearer,
            deadline_after(self.unary_budget)?,
            Some(MEMBER_IDENTITY_CAPABILITY),
        )
        .await?;
        Ok(ManagedLaunchChannel {
            client: WorkerServiceClient::new(transport, config),
            bearer,
            budget: self.unary_budget,
        })
    }

    /// Check an origin before a caller normalizes its spelling.
    ///
    /// # Errors
    /// Returns [ClientError::EndpointRejected] if the origin violates the
    /// same endpoint policy used by [Self::new].
    pub fn validate_endpoint(origin: &str) -> Result<(), ClientError> {
        validate_origin(origin).map(|_| ())
    }

    pub fn new(
        origin: &str,
        unary_deadline_ms: u64,
        credential: Credential,
    ) -> Result<Self, ClientError> {
        if unary_deadline_ms == 0 {
            return Err(ClientError::InvalidConfiguration);
        }
        Ok(Self {
            origin: validate_origin(origin)?,
            unary_budget: Duration::from_millis(unary_deadline_ms),
            replayable_unary_budget: Duration::from_millis(unary_deadline_ms),
            credential,
            private_roots: None,
            delivery_offers: false,
            direct_delivery: false,
            worker_display_name: None,
            coordinator_guides: false,
            seating_notices: false,
            owned_observations: false,
            owned_task_delivery: false,
        })
    }

    /// Use provisioned roots for this verified HTTPS origin.
    ///
    /// The caller resolves the roots for the exact origin before supplying them.
    pub fn with_private_ca(mut self, ca: CaCertificates) -> Result<Self, ClientError> {
        if self.origin.scheme_str() != Some("https") {
            return Err(ClientError::EndpointRejected);
        }
        self.private_roots = Some(ca.roots);
        Ok(self)
    }

    /// Override the deadline only for unary calls that can be safely replayed.
    #[must_use]
    pub fn with_replayable_unary_deadline(mut self, deadline_ms: std::num::NonZeroU64) -> Self {
        self.replayable_unary_budget = Duration::from_millis(deadline_ms.get());
        self
    }

    /// Authenticate and negotiate one logical connection using the resolved inputs.
    ///
    /// Each invocation, including after a reconnect, negotiates from scratch.
    pub async fn connect(&self) -> Result<u32, ClientError> {
        self.retry_unary(ReplayPolicy::ReadOnly, async |deadline| {
            let (transport, config, bearer) = self.prepare()?;
            let client = HandshakeServiceClient::new(transport, config);
            self.handshake(&client, &bearer, deadline, None).await
        })
        .await
    }

    /// Ask the server to create a one-time Worker pairing input as the Operator.
    pub async fn grant_worker_pairing(&self) -> Result<WorkerPairing, ClientError> {
        let response = self
            .worker_management(Method::POST, "/worker/pairing")
            .await?;
        if response.status() != StatusCode::CREATED {
            return Err(ClientError::ProtocolIncompatible);
        }
        let header = |name: &str| {
            response
                .headers()
                .get(name)
                .and_then(|value| value.to_str().ok())
                .filter(|value| !value.is_empty())
                .ok_or(ClientError::ProtocolIncompatible)
        };
        Ok(WorkerPairing {
            node_id: header("azami-worker-node")?.to_owned(),
            pairing_input: SecretString::from(header(ENROLLMENT_CREDENTIAL_HEADER)?),
        })
    }

    /// Check the Node ID syntax accepted by the Worker revocation endpoint.
    pub fn is_worker_node_id(node_id: &str) -> bool {
        is_hex_id(node_id.strip_prefix("node:").unwrap_or(node_id))
    }

    /// Revoke both the outstanding pairing and issued credential for this Node.
    pub async fn revoke_worker(&self, node_id: &str) -> Result<(), ClientError> {
        if !Self::is_worker_node_id(node_id) {
            return Err(ClientError::InvalidConfiguration);
        }
        let response = self
            .worker_management(Method::DELETE, &format!("/worker/registrations/{node_id}"))
            .await?;
        if response.status() != StatusCode::NO_CONTENT {
            return Err(ClientError::ProtocolIncompatible);
        }
        Ok(())
    }

    /// Resolve the Client ID for the presented enrolled credential.
    pub async fn enrolled_client_id(&self) -> Result<String, ClientError> {
        let response = self
            .worker_management(Method::GET, "/enrollment/client-self")
            .await?;
        if response.status() != StatusCode::OK {
            return Err(ClientError::ProtocolIncompatible);
        }
        response
            .headers()
            .get("azami-client-id")
            .and_then(|value| value.to_str().ok())
            .filter(|id| valid_enrolled_client_id(id))
            .map(str::to_owned)
            .ok_or(ClientError::ProtocolIncompatible)
    }

    /// Revoke only the live Client credential presented on this call.
    pub async fn revoke_own_client(&self, id: &str) -> Result<(), ClientError> {
        if !valid_enrolled_client_id(id) {
            return Err(ClientError::InvalidConfiguration);
        }
        let response = self
            .worker_management(Method::DELETE, &format!("/enrollment/clients/{id}"))
            .await?;
        if response.status() != StatusCode::NO_CONTENT {
            return Err(ClientError::ProtocolIncompatible);
        }
        Ok(())
    }

    async fn worker_management(
        &self,
        method: Method,
        path: &str,
    ) -> Result<Response<ObservedBody>, ClientError> {
        let (transport, _, bearer) = self.prepare()?;
        let mut target = self.origin.clone().into_parts();
        target.path_and_query = Some(
            path.parse()
                .map_err(|_| ClientError::InvalidConfiguration)?,
        );
        let target = Uri::from_parts(target).map_err(|_| ClientError::InvalidConfiguration)?;
        let request = Request::builder()
            .method(method)
            .uri(target)
            .header(AUTHORIZATION, bearer)
            .body(ClientBody::default())
            .map_err(|_| ClientError::InvalidConfiguration)?;
        let response = timeout_at(deadline_after(self.unary_budget)?, transport.send(request))
            .await
            .map_err(|_| ClientError::OutcomeUnknown)?
            .map_err(|error| {
                let unsent = connect_failed_before_dispatch(&error);
                let failure = self.classify_rpc_error(error);
                if failure.retry_safe() && !unsent {
                    ClientError::OutcomeUnknown
                } else {
                    failure
                }
            })?;
        match response.status() {
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
                Err(ClientError::RemoteAuthenticationRejected)
            }
            StatusCode::SERVICE_UNAVAILABLE => Err(ClientError::OutcomeUnknown),
            _ => Ok(response),
        }
    }

    /// Exchange a one-time Worker pairing input for a credential without replaying enrollment.
    pub async fn enroll_worker(
        origin: &str,
        unary_deadline_ms: u64,
        pairing: SecretString,
    ) -> Result<WorkerEnrollment, ClientError> {
        Self::new(origin, unary_deadline_ms, Credential::Worker(pairing))?
            .redeem_worker_pairing()
            .await
    }

    /// Redeem the supplied Worker pairing credential over this connection's trust.
    pub async fn redeem_worker_pairing(&self) -> Result<WorkerEnrollment, ClientError> {
        let client = self;
        let deadline = deadline_after(client.unary_budget)?;
        let (transport, config, bearer) = client.prepare()?;
        let handshake = HandshakeServiceClient::new(transport.clone(), config.clone());
        let (_, peer) = client
            .negotiate(
                &handshake,
                &bearer,
                deadline,
                Some(ENROLLMENT_CAPABILITY),
                None,
                &[],
            )
            .await?;
        if !peer
            .peer
            .capabilities
            .iter()
            .any(|id| id == WORKER_CONNECTION_CAPABILITY)
        {
            return Err(ClientError::ProtocolIncompatible);
        }
        let enrollment = EnrollmentServiceClient::new(transport, config);
        let response = timeout_at(
            deadline,
            enrollment.enroll_with_options(
                EnrollRequest {
                    scope: EnrollmentScope::Worker.into(),
                    ..Default::default()
                },
                call_options(&bearer, deadline)?,
            ),
        )
        .await
        .map_err(|_| ClientError::OutcomeUnknown)?
        .map_err(|error| {
            let unsent = connect_failed_before_dispatch(&error);
            let failure = client.classify_rpc_error(error);
            if !unsent && (failure.retry_safe() || failure == ClientError::ServerErrorUnknown) {
                ClientError::OutcomeUnknown
            } else {
                failure
            }
        })?;
        let (headers, response, _) = response.into_owned_parts();
        match response.outcome {
            Some(enroll_response::Outcome::Enrolled(enrollment))
                if enrollment.scope == EnrollmentScope::Worker =>
            {
                let node_id = enrollment
                    .node_id
                    .filter(|id| !id.is_empty())
                    .ok_or(ClientError::OutcomeUnknown)?;
                let credential = headers
                    .get(ENROLLMENT_CREDENTIAL_HEADER)
                    .and_then(|value| value.to_str().ok())
                    .filter(|value| !value.is_empty())
                    .map(SecretString::from)
                    .ok_or(ClientError::OutcomeUnknown)?;
                Ok(WorkerEnrollment {
                    node_id,
                    credential,
                })
            }
            Some(enroll_response::Outcome::Rejection(rejection)) => {
                use azami_protocol::azami::v1::enrollment_rejection::Code;
                Err(match rejection.code.as_known() {
                    Some(Code::PairingInvalid) => ClientError::WorkerPairingInvalid,
                    Some(Code::PairingExpired) => ClientError::WorkerPairingExpired,
                    Some(Code::PairingRevoked) => ClientError::WorkerPairingRevoked,
                    Some(Code::ScopeMismatch) => ClientError::WorkerPairingScopeMismatch,
                    _ => ClientError::OutcomeUnknown,
                })
            }
            _ => Err(ClientError::OutcomeUnknown),
        }
    }

    /// Inspect the old enrollment without connecting a Worker generation.
    pub async fn inspect_worker_enrollment(
        &self,
    ) -> Result<azami_protocol::azami::v1::InspectWorkerEnrollmentResponse, ClientError> {
        let deadline = deadline_after(self.unary_budget)?;
        timeout_at(deadline, async {
            let channel = self
                .member_channel(azami_protocol::WORKER_ENROLLMENT_INSPECTION_CAPABILITY)
                .await?;
            let response = channel
                .member_credential_unary(async |client, options| {
                    client
                        .inspect_worker_enrollment_with_options(
                            azami_protocol::azami::v1::InspectWorkerEnrollmentRequest::default(),
                            options,
                        )
                        .await
                })
                .await?;
            let (_, result, _) = response.into_owned_parts();
            if result.node_id.is_empty()
                || result
                    .teams
                    .iter()
                    .any(|team| team.run_id.is_empty() || team.seat_count == 0)
            {
                return Err(ClientError::ProtocolIncompatible);
            }
            Ok(result)
        })
        .await
        .map_err(|_| ClientError::DeadlineExceeded)?
    }

    /// Discover all active seats without opening a Worker generation or minting a token.
    /// The caller must verify the local binding before and after this read.
    pub async fn discover_member_seats(
        &self,
        binding: DiscoverMemberSeatsRequest,
    ) -> Result<DiscoverMemberSeatsResponse, ClientError> {
        let deadline = deadline_after(self.unary_budget)?;
        let channel = timeout_at(deadline, self.member_channel(MEMBER_IDENTITY_CAPABILITY))
            .await
            .map_err(|_| ClientError::DeadlineExceeded)??;
        let response = retry_unavailable(deadline, async |_| {
            channel
                .member_credential_unary(async |client, options| {
                    client
                        .discover_member_seats_with_options(binding.clone(), options)
                        .await
                })
                .await
        })
        .await?;
        let (_, result, _) = response.into_owned_parts();
        if result.connection_generation.is_empty()
            || result.binding_revision.is_empty()
            || result.seats.iter().any(|seat| {
                seat.run_id.is_empty() || seat.member_id.is_empty() || seat.role.is_empty()
            })
        {
            return Err(ClientError::ProtocolIncompatible);
        }
        Ok(result)
    }

    /// Negotiate Member credential exchange without opening a Worker generation.
    pub async fn member_credential_exchange(
        &self,
    ) -> Result<MemberCredentialExchange, ClientError> {
        self.member_channel(MEMBER_CREDENTIAL_CAPABILITY).await
    }

    async fn member_channel(
        &self,
        capability: &str,
    ) -> Result<MemberCredentialExchange, ClientError> {
        if !matches!(self.credential, Credential::Worker(_)) {
            return Err(ClientError::AuthenticationFailed);
        }
        let deadline = deadline_after(self.unary_budget)?;
        let (transport, config, bearer) = self.prepare()?;
        let handshake = HandshakeServiceClient::new(transport.clone(), config.clone());
        let negotiated = retry_unavailable(deadline, async |deadline| {
            self.handshake(&handshake, &bearer, deadline, Some(capability))
                .await
        })
        .await;
        if negotiated == Err(ClientError::RemoteAuthenticationRejected) {
            // Anonymous discovery on the same transport identifies the peer
            // without resending the refused bearer or opening a generation.
            let peer = code_enrollment::discover_code_peer(&handshake, deadline)
                .await
                .map_err(|error| match error {
                    code_enrollment::CodeEnrollmentError::Connection(
                        ClientError::RemoteAuthenticationRejected,
                    )
                    | code_enrollment::CodeEnrollmentError::Refused { .. }
                    | code_enrollment::CodeEnrollmentError::Unsupported => {
                        ClientError::ProtocolIncompatible
                    }
                    code_enrollment::CodeEnrollmentError::Connection(failure) => failure,
                })?;
            if !peer.peer.capabilities.iter().any(|id| id == capability) {
                return Err(ClientError::ProtocolIncompatible);
            }
        }
        negotiated?;
        Ok(MemberCredentialExchange {
            client: WorkerServiceClient::new(transport, config),
            bearer,
            unary_budget: self.unary_budget,
        })
    }

    /// Advertise an Assignment offer handler. Input admission additionally requires
    /// the gated Worker connection entry point.
    #[must_use]
    pub fn with_delivery_offers(mut self) -> Self {
        self.delivery_offers = true;
        self
    }

    /// Advertise the Worker's direct delivery handler when it also observes panes.
    #[must_use]
    pub fn with_direct_delivery(mut self) -> Self {
        self.direct_delivery = true;
        self
    }

    /// Advertise coordinator guide support when connecting an input Worker.
    #[must_use]
    pub fn with_coordinator_guides(mut self) -> Self {
        self.coordinator_guides = true;
        self
    }

    /// Advertise a terminal provider that can submit a fixed seating notice.
    #[must_use]
    pub fn with_seating_notices(mut self) -> Self {
        self.seating_notices = true;
        self
    }

    /// Offer owned observations for a Worker with a verifying local host.
    #[must_use]
    pub fn with_owned_observations(mut self, supported: bool) -> Self {
        self.owned_observations = supported;
        self
    }

    /// Offer owned Task Delivery when the Worker has a local relay and durable intake.
    #[must_use]
    pub fn with_owned_task_delivery(mut self, supported: bool) -> Self {
        self.owned_task_delivery = supported;
        self
    }

    /// Negotiate a generation and report this Worker's resources.
    pub async fn connect_worker(
        &self,
        report: WorkerHandshake,
    ) -> Result<ConnectedWorker, ClientError> {
        self.connect_worker_with_capabilities(report, &[WORKER_DELIVERY_RECEIPTS_CAPABILITY])
            .await
    }

    /// Open a foreground generation, optionally with observations, without Delivery capabilities.
    #[cfg(windows)]
    pub async fn connect_foreground_worker(
        &self,
        report: WorkerHandshake,
        observes: bool,
    ) -> Result<ConnectedWorker, ClientError> {
        let capabilities: &[&str] = if observes {
            &[WORKER_OBSERVATIONS_CAPABILITY]
        } else {
            &[]
        };
        let mut client = self.clone();
        client.delivery_offers = false;
        client
            .connect_worker_with_capabilities(report, capabilities)
            .await
    }

    /// Negotiate a Worker generation with optional observation reporting.
    pub async fn connect_observing_worker(
        &self,
        report: WorkerHandshake,
    ) -> Result<ConnectedWorker, ClientError> {
        self.connect_worker_with_capabilities(
            report,
            &[
                WORKER_OBSERVATIONS_CAPABILITY,
                azami_protocol::WORKER_OBSERVATION_CONTINUITY_CAPABILITY,
                WORKER_DELIVERY_RECEIPTS_CAPABILITY,
            ],
        )
        .await
    }

    /// Connect a Worker whose offer handler uses the one-time input gate.
    pub async fn connect_input_worker(
        &self,
        report: WorkerHandshake,
        report_observations: bool,
    ) -> Result<ConnectedWorker, ClientError> {
        let mut optional = vec![WORKER_DELIVERY_RECEIPTS_CAPABILITY];
        if report_observations {
            optional.push(WORKER_OBSERVATIONS_CAPABILITY);
            optional.push(azami_protocol::WORKER_OBSERVATION_CONTINUITY_CAPABILITY);
        }
        if self.delivery_offers && suspend_aware_now().is_some() {
            optional.push(WORKER_DELIVERY_INPUT_CAPABILITY);
            if self.coordinator_guides {
                optional.push(azami_protocol::WORKER_COORDINATOR_GUIDE_CAPABILITY);
            }
            optional.push(WORKER_DELIVERY_REOFFER_CAPABILITY);
            optional.push(WORKER_RETIREMENT_CAPABILITY);
            optional.push(azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY);
            optional.push(azami_protocol::WORKER_CANCELLATION_NOTICE_CAPABILITY);
            optional.push(WORKER_DELIVERY_PAYLOAD_SIZE_CAPABILITY);
            if report_observations {
                optional.push(azami_protocol::WORKER_CONTINUATION_CAPABILITY);
            }
        }
        self.connect_worker_with_capabilities(report, &optional)
            .await
    }

    /// Publish an optional Worker display name when the connection is negotiated.
    #[must_use]
    pub fn with_worker_display_name(mut self, display_name: Option<String>) -> Self {
        self.worker_display_name = display_name;
        self
    }

    async fn connect_worker_with_capabilities(
        &self,
        mut report: WorkerHandshake,
        optional_capabilities: &[&str],
    ) -> Result<ConnectedWorker, ClientError> {
        if report.display_name.is_none() {
            report.display_name.clone_from(&self.worker_display_name);
        }
        let mut capabilities = optional_capabilities.to_vec();
        if capabilities.is_empty() && !self.delivery_offers {
            capabilities.push(azami_protocol::WORKER_GENERATION_ONLY_CAPABILITY);
        } else {
            capabilities.push(azami_protocol::WORKER_OWNED_CODEX_CAPABILITY);
        }
        let owned_observations = self.owned_observations
            && optional_capabilities.contains(&WORKER_OBSERVATIONS_CAPABILITY);
        if owned_observations {
            capabilities.push(WORKER_OWNED_OBSERVATIONS_CAPABILITY);
        }
        if self.owned_task_delivery
            && owned_observations
            && capabilities.contains(&WORKER_DELIVERY_INPUT_CAPABILITY)
        {
            capabilities.push(azami_protocol::WORKER_OWNED_DELIVERY_CAPABILITY);
        }
        if self.delivery_offers {
            capabilities.push(WORKER_DELIVERY_OFFERS_CAPABILITY);
        }
        let direct = WORKER_DIRECT_DELIVERY_CAPABILITY;
        if self.direct_delivery && capabilities.contains(&WORKER_OBSERVATIONS_CAPABILITY) {
            capabilities.push(direct);
            capabilities.push(azami_protocol::WORKER_DIRECT_RECONCILIATION_CAPABILITY);
            capabilities.push(azami_protocol::WORKER_DIRECT_FINAL_REFUSAL_CAPABILITY);
            capabilities.push(azami_protocol::WORKER_CODEX_DELIVERY_CHECKS_CAPABILITY);
            if self.seating_notices {
                capabilities.push(azami_protocol::WORKER_SEATING_NOTICE_CAPABILITY);
            }
        }
        let deadline = deadline_after(self.unary_budget)?;
        let (transport, config, bearer) = self.prepare()?;
        let client = HandshakeServiceClient::new(transport.clone(), config.clone());
        let (_, response) = self
            .negotiate(
                &client,
                &bearer,
                deadline,
                Some(WORKER_CONNECTION_CAPABILITY),
                Some(report),
                &capabilities,
            )
            .await?;
        let worker = response
            .worker
            .into_option()
            .filter(|worker| !worker.node_id.is_empty() && !worker.generation.is_empty())
            .ok_or(ClientError::ProtocolIncompatible)?;
        let owned_receipts_supported = response
            .peer
            .capabilities
            .iter()
            .any(|capability| capability == azami_protocol::WORKER_OWNED_DELIVERY_CAPABILITY);
        Ok(ConnectedWorker {
            origin: self.origin.clone(),
            window_reconnect_supported: response
                .peer
                .capabilities
                .iter()
                .any(|capability| capability == azami_protocol::WORKER_WINDOW_RECONNECT_CAPABILITY),
            node_id: worker.node_id,
            generation: worker.generation,
            owned_task_delivery_supported: owned_receipts_supported
                && capabilities.contains(&azami_protocol::WORKER_OWNED_DELIVERY_CAPABILITY),
            owned_receipts_supported,
            observation_continuity_supported: response.peer.capabilities.iter().any(|capability| {
                capability == azami_protocol::WORKER_OBSERVATION_CONTINUITY_CAPABILITY
            }),
            owned_observations_supported: owned_observations
                && response
                    .peer
                    .capabilities
                    .iter()
                    .any(|capability| capability == WORKER_OWNED_OBSERVATIONS_CAPABILITY),
            observations_supported: optional_capabilities.contains(&WORKER_OBSERVATIONS_CAPABILITY)
                && response
                    .peer
                    .capabilities
                    .iter()
                    .any(|capability| capability == WORKER_OBSERVATIONS_CAPABILITY),
            continuation_supported: optional_capabilities
                .contains(&azami_protocol::WORKER_CONTINUATION_CAPABILITY)
                && response
                    .peer
                    .capabilities
                    .iter()
                    .any(|capability| capability == azami_protocol::WORKER_CONTINUATION_CAPABILITY),
            delivery_input_supported: azami_protocol::WORKER_NATIVE_INPUT_CAPABILITIES.iter().all(
                |capability| {
                    capabilities.contains(capability)
                        && response
                            .peer
                            .capabilities
                            .iter()
                            .any(|peer| peer == capability)
                },
            ),
            late_receipts_supported: response
                .peer
                .capabilities
                .iter()
                .any(|capability| capability == azami_protocol::WORKER_LATE_RECEIPTS_CAPABILITY),
            receipts_supported: response
                .peer
                .capabilities
                .iter()
                .any(|capability| capability == WORKER_DELIVERY_RECEIPTS_CAPABILITY),
            delivery_offers_supported: self.delivery_offers
                && response
                    .peer
                    .capabilities
                    .iter()
                    .any(|capability| capability == WORKER_DELIVERY_OFFERS_CAPABILITY),
            direct_delivery_supported: capabilities.contains(&direct)
                && response
                    .peer
                    .capabilities
                    .iter()
                    .any(|capability| capability == direct),
            codex_delivery_checks_supported: capabilities.contains(&direct)
                && response.peer.capabilities.iter().any(|capability| {
                    capability == azami_protocol::WORKER_CODEX_DELIVERY_CHECKS_CAPABILITY
                }),
            codex_awaiting_pickup_supported: response
                .peer
                .capabilities
                .iter()
                .any(|cap| cap == azami_protocol::WORKER_CODEX_AWAITING_PICKUP_CAPABILITY),
            direct_receipts: Arc::default(),
            retirement_supported: optional_capabilities.contains(&WORKER_RETIREMENT_CAPABILITY)
                && response
                    .peer
                    .capabilities
                    .iter()
                    .any(|cap| cap == WORKER_RETIREMENT_CAPABILITY),
            delivery_recovery_supported: optional_capabilities
                .contains(&azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY)
                && response.peer.capabilities.iter().any(|capability| {
                    capability == azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY
                }),
            cancellation_notices_supported: optional_capabilities
                .contains(&azami_protocol::WORKER_CANCELLATION_NOTICE_CAPABILITY)
                && response.peer.capabilities.iter().any(|capability| {
                    capability == azami_protocol::WORKER_CANCELLATION_NOTICE_CAPABILITY
                }),
            delivery_payload_size_supported: optional_capabilities
                .contains(&WORKER_DELIVERY_PAYLOAD_SIZE_CAPABILITY)
                && response
                    .peer
                    .capabilities
                    .iter()
                    .any(|capability| capability == WORKER_DELIVERY_PAYLOAD_SIZE_CAPABILITY),
            client: WorkerServiceClient::new(transport.clone(), config),
            delivery_transport: transport,
            bearer,
            unary_budget: self.unary_budget,
        })
    }

    /// Start a Run with confirmed initial seats and the caller's command identity.
    ///
    /// Wire v1 guarantees a stable result for the same command. Replays retain
    /// the original request, authenticated credential, and configured origin.
    pub async fn start_run(
        &self,
        request: StartRunRequest,
    ) -> Result<StartRunResponse, ClientError> {
        let policy = ReplayPolicy::IdempotentCommand {
            has_command_id: !request.command_id.trim().is_empty(),
        };
        let capability = request
            .worker_create
            .as_option()
            .map(|_| azami_protocol::ENROLLED_TEAM_CREATE_CAPABILITY);
        let send = async |client: &FormationServiceClient<OriginTransport>, options| {
            client
                .start_run_with_options(request.clone(), options)
                .await
                .map(|response| response.into_owned())
        };
        self.replay_formation_write(policy, capability, send).await
    }

    async fn replay_formation_write<T>(
        &self,
        policy: ReplayPolicy,
        capability: Option<&str>,
        send: impl AsyncFn(
            &FormationServiceClient<OriginTransport>,
            CallOptions,
        ) -> Result<T, ConnectError>,
    ) -> Result<T, ClientError> {
        let mut possibly_committed = false;
        let result = self
            .retry_unary(policy, async |deadline| {
                self.formation_attempt(
                    deadline,
                    policy,
                    capability,
                    &|error| {
                        if error.code == ErrorCode::FailedPrecondition
                            && error.message.as_deref() == Some("formation_outcome_unknown")
                        {
                            ClientError::Unavailable
                        } else {
                            self.classify_ledger_write_rpc_error(error, false)
                        }
                    },
                    &send,
                    Some(&mut possibly_committed),
                )
                .await
            })
            .await;
        // A later refusal cannot settle an earlier write whose response was lost.
        result.map_err(|error| {
            if possibly_committed {
                ClientError::OutcomeUnknown
            } else {
                error
            }
        })
    }

    /// Rename an explicitly identified Team as its Operator.
    ///
    /// # Errors
    /// Returns a classified authority, intent or transport failure.
    pub async fn rename_team(
        &self,
        request: azami_protocol::azami::v1::RenameTeamRequest,
    ) -> Result<azami_protocol::azami::v1::RenameTeamResponse, ClientError> {
        self.formation_unary(
            ReplayPolicy::Mutation,
            None,
            |error| self.classify_run_rpc_error(error),
            async |client, options| {
                client
                    .rename_team_with_options(request.clone(), options)
                    .await
                    .map(|response| response.into_owned())
            },
        )
        .await
    }

    /// Apply a confirmed seating plan using the authenticated caller's credential.
    pub async fn apply_seating_plan(
        &self,
        request: ApplySeatingPlanRequest,
    ) -> Result<ApplySeatingPlanResponse, ClientError> {
        let capability = role_add_capability(request.seating_intent.as_deref());
        self.formation_unary(
            ReplayPolicy::Mutation,
            capability,
            |error| self.classify_ledger_write_rpc_error(error, false),
            async |client, options| {
                client
                    .apply_seating_plan_with_options(request.clone(), options)
                    .await
                    .map(|response| response.into_owned())
            },
        )
        .await
    }

    /// Apply the CLI's add-only seating command, retaining the resolved seats
    /// and revision when the response is lost.
    pub async fn add_members(
        &self,
        request: ApplySeatingPlanRequest,
    ) -> Result<ApplySeatingPlanResponse, ClientError> {
        use azami_protocol::azami::v1::seating_change::Action;

        if request.command_id.trim().is_empty()
            || request.seating_intent.is_none()
            || request.changes.is_empty()
            || request
                .changes
                .iter()
                .any(|change| !matches!(change.action, Some(Action::Add(_))))
        {
            return Err(ClientError::InvalidConfiguration);
        }
        self.replay_formation_write(
            ReplayPolicy::IdempotentCommand {
                has_command_id: true,
            },
            role_add_capability(request.seating_intent.as_deref()),
            async |client, options| {
                client
                    .apply_seating_plan_with_options(request.clone(), options)
                    .await
                    .map(|response| response.into_owned())
            },
        )
        .await
    }

    /// End a Run as its Operator.
    pub async fn end_run(&self, request: EndRunRequest) -> Result<EndRunResponse, ClientError> {
        self.end_run_with_notices(request)
            .await
            .map_err(|failure| failure.error)
    }

    /// End a Run and retain any notice details on refusal.
    pub async fn end_run_with_notices(
        &self,
        request: EndRunRequest,
    ) -> Result<EndRunResponse, TeamCloseError> {
        let mut client = self.clone();
        if request.closure_notice_language.is_some() {
            client.unary_budget += azami_protocol::TEAM_CLOSE_NOTICE_WAIT;
        }
        let corrections = Mutex::new(Vec::new());
        let result = client
            .formation_unary(
                ReplayPolicy::Mutation,
                None,
                |error| {
                    *corrections.lock().expect("Team close notice details") =
                        closure_notice_refusal(&error);
                    self.classify_ledger_write_rpc_error(error, false)
                },
                async |client, options| {
                    client
                        .end_run_with_options(request.clone(), options)
                        .await
                        .map(|response| response.into_owned())
                },
            )
            .await;
        result.map_err(|error| TeamCloseError {
            error,
            unconfirmed_correction_roles: corrections
                .into_inner()
                .expect("Team close notice details"),
        })
    }

    /// Record an unknown input outcome using the authenticated caller's credential.
    pub async fn abandon_delivery_input(
        &self,
        request: AbandonDeliveryInputRequest,
    ) -> Result<AbandonDeliveryInputResponse, ClientError> {
        self.formation_unary(
            ReplayPolicy::Mutation,
            None,
            |error| self.classify_ledger_write_rpc_error(error, false),
            async |client, options| {
                client
                    .abandon_delivery_input_with_options(request.clone(), options)
                    .await
                    .map(|response| response.into_owned())
            },
        )
        .await
    }

    /// Record work for an assignee through the authenticated coordinator's session.
    pub async fn create_task(
        &self,
        request: CreateAssignmentRequest,
    ) -> Result<CreateAssignmentResponse, ClientError> {
        self.formation_unary(
            ReplayPolicy::Mutation,
            None,
            |error| self.classify_ledger_write_rpc_error(error, false),
            async |client, options| {
                client
                    .create_assignment_with_options(request.clone(), options)
                    .await
                    .map(|response| response.into_owned())
            },
        )
        .await
    }

    /// Cancel open work as its Run Operator.
    pub async fn cancel_task(
        &self,
        request: CancelAssignmentRequest,
    ) -> Result<CancelAssignmentResponse, TaskCompletionError> {
        self.formation_unary(
            ReplayPolicy::Mutation,
            None,
            |error| self.classify_ledger_write_rpc_error(error, false),
            async |client, options| match client
                .cancel_assignment_with_options(request.clone(), options)
                .await
            {
                Ok(response) => Ok(Ok(response.into_owned())),
                Err(error) => task_completion_rejection(error),
            },
        )
        .await?
    }

    /// Record the assignee's report through the authenticated Member session.
    ///
    /// Wire v1 guarantees command replay with the original Report and actor.
    pub async fn submit_report(
        &self,
        request: SubmitReportRequest,
    ) -> Result<SubmitReportResponse, ClientError> {
        self.submit_report_with_refresh(request, async || {
            Err(ClientError::MemberCredentialRejected)
        })
        .await
    }

    /// Recover a Report across replacement of the server and its Member token.
    ///
    /// The caller must acquire the replacement for the same Run, Member, and
    /// verified local binding. Refresh and replays share the original deadline.
    pub async fn submit_report_with_refresh(
        &self,
        request: SubmitReportRequest,
        refresh: impl AsyncFn() -> Result<Self, ClientError>,
    ) -> Result<SubmitReportResponse, ClientError> {
        let policy = ReplayPolicy::Report {
            has_command_id: !request.command_id.trim().is_empty(),
        };
        let deadline = deadline_after(self.unary_budget_for(policy))?;
        self.submit_report_with_refresh_until(request, deadline, refresh)
            .await
    }

    /// Prepare a Member and submit a Report within one client-owned deadline.
    ///
    /// The preparation callback must verify the same Run, Member, and local
    /// binding on every call. The caller classifies its preparation failures
    /// for recovery while retaining their original diagnostics before dispatch.
    pub async fn submit_report_with_member<E>(
        request: SubmitReportRequest,
        unary_budget: Duration,
        replayable_unary_budget: Duration,
        mut prepare_member: impl AsyncFnMut() -> Result<Self, E>,
        classify_preparation: impl Fn(&E) -> ClientError,
        map_client_error: impl Fn(ClientError) -> E,
    ) -> Result<SubmitReportResponse, E> {
        let policy = ReplayPolicy::Report {
            has_command_id: !request.command_id.trim().is_empty(),
        };
        let budget = if policy.permits_replay(HIGHEST_WIRE_VERSION) {
            replayable_unary_budget
        } else {
            unary_budget
        };
        let deadline = deadline_after(budget).map_err(&map_client_error)?;
        let client = retry_unavailable_with_backoff(
            deadline,
            Duration::from_millis(100),
            Duration::from_secs(1),
            async |_| match timeout_at(deadline, prepare_member()).await {
                Ok(Err(error)) => match classify_preparation(&error) {
                    failure @ (ClientError::LedgerReaderUnavailable
                    | ClientError::LedgerReaderDeadlineExceeded) => Err(failure),
                    failure if retryable_report_preparation(failure) => {
                        Err(ClientError::Unavailable)
                    }
                    _ => Ok(Err(error)),
                },
                Ok(result) => Ok(result),
                Err(_) => Err(ClientError::DeadlineExceeded),
            },
        )
        .await
        .map_err(|error| {
            map_client_error(member_stage_deadline(
                error,
                MemberBindingFailure::VerificationTimedOut,
            ))
        })??;
        retry_unavailable(deadline, async |deadline| {
            client
                .formation_attempt(
                    deadline,
                    ReplayPolicy::UnreconciledReport,
                    None,
                    &|error| client.classify_ledger_write_rpc_error(error, true),
                    &async |transport, options| {
                        transport
                            .submit_report_with_options(request.clone(), options)
                            .await
                            .map(|response| response.into_owned())
                    },
                    Some(&mut false),
                )
                .await
        })
        .await
        .map_err(map_client_error)
    }

    /// Recover a Report within an existing deadline, including when initial
    /// Member preparation already consumed part of the caller's budget.
    ///
    /// The refresh must preserve the original Run, Member, and local binding.
    pub async fn submit_report_with_refresh_until(
        &self,
        request: SubmitReportRequest,
        deadline: Instant,
        mut refresh: impl AsyncFnMut() -> Result<Self, ClientError>,
    ) -> Result<SubmitReportResponse, ClientError> {
        let has_command_id = !request.command_id.trim().is_empty();
        let policy = ReplayPolicy::Report { has_command_id };
        let send = async |client: &FormationServiceClient<OriginTransport>, options| {
            client
                .submit_report_with_options(request.clone(), options)
                .await
                .map(|response| response.into_owned())
        };
        let mut refreshed = None;
        let mut possibly_committed = false;
        retry_unavailable(deadline, async |deadline| {
            let client = refreshed.as_ref().unwrap_or(self);
            let result = client
                .formation_attempt(
                    deadline,
                    policy,
                    None,
                    &|error| client.classify_ledger_write_rpc_error(error, true),
                    &send,
                    Some(&mut possibly_committed),
                )
                .await;
            let error = match result {
                Err(ClientError::MemberCredentialRejected)
                    if has_command_id
                        && refreshed.is_none()
                        && matches!(&self.credential, Credential::Member(_)) =>
                {
                    match retry_unavailable(deadline, async |_| {
                        timeout_at(deadline, refresh())
                            .await
                            .map_err(|_| ClientError::DeadlineExceeded)?
                    })
                    .await
                    {
                        Ok(client)
                            if client.origin == self.origin
                                && matches!(&client.credential, Credential::Member(_)) =>
                        {
                            refreshed = Some(client);
                            return Err(ClientError::Unavailable);
                        }
                        Ok(_) => ClientError::MemberCredentialRejected,
                        Err(error) => error,
                    }
                }
                Err(error) => error,
                Ok(response) => return Ok(response),
            };
            if possibly_committed
                && !error.retry_safe()
                && error.code() != "ledger_command_conflict"
            {
                Err(ClientError::OutcomeUnknown)
            } else {
                Err(error)
            }
        })
        .await
    }

    /// The validated, credential-free origin selected for this client.
    pub fn origin(&self) -> &Uri {
        &self.origin
    }

    /// Read the authenticated caller's view of committed Run state.
    pub async fn read_run_status(
        &self,
        request: ReadRunStatusRequest,
    ) -> Result<ReadRunStatusResponse, ClientError> {
        self.read_status(request, true).await
    }

    /// Resolve an Operator's Team name without consuming the member overview.
    pub async fn resolve_team_id(&self, name: &str) -> Result<String, ClientError> {
        let status = self
            .read_status(
                ReadRunStatusRequest {
                    team_name: Some(name.to_owned()),
                    ..Default::default()
                },
                false,
            )
            .await?;
        if status.team_name.as_deref() != Some(name) || !status.run_id.starts_with("run:") {
            return Err(ClientError::ProtocolIncompatible);
        }
        Ok(status.run_id)
    }

    async fn read_status(
        &self,
        request: ReadRunStatusRequest,
        require_overview: bool,
    ) -> Result<ReadRunStatusResponse, ClientError> {
        let require_overview = require_overview && !request.message_recipients_only;
        let capability = azami_protocol::RUN_MEMBER_STATUS_CAPABILITY;
        let required = require_overview.then_some(capability);
        let optional = if require_overview {
            &[][..]
        } else {
            &[capability][..]
        };
        self.retry_unary(ReplayPolicy::ReadOnly, async |deadline| {
            let (transport, config, bearer) = self.prepare()?;
            let handshake = HandshakeServiceClient::new(transport.clone(), config.clone());
            let (_, peer) = self
                .negotiate(&handshake, &bearer, deadline, required, None, optional)
                .await?;
            let supported = peer.peer.capabilities.iter().any(|id| id == capability);
            let client = FormationServiceClient::new(transport, config);
            let response = timeout_at(
                deadline,
                client.read_run_status_with_options(
                    request.clone(),
                    call_options(&bearer, deadline)?,
                ),
            )
            .await
            .map_err(|_| ClientError::DeadlineExceeded)?
            .map_err(|error| self.classify_formation_read_error(error, None))?
            .into_owned();
            if request.message_recipients_only {
                return response
                    .message_recipients
                    .is_set()
                    .then_some(response)
                    .ok_or(ClientError::ProtocolIncompatible);
            }
            if supported && request.team_name.is_none() && response.member_overview.is_unset() {
                return Err(ClientError::ProtocolIncompatible);
            }
            if require_overview && response.member_overview.is_unset() {
                return Err(ClientError::ProtocolIncompatible);
            }
            Ok(response)
        })
        .await
    }

    /// Read a bounded page of committed notices for the authenticated Member.
    pub async fn read_inbox(
        &self,
        request: ReadInboxRequest,
    ) -> Result<ReadInboxResponse, ClientError> {
        self.formation_unary(
            ReplayPolicy::ReadOnly,
            None,
            |error| self.classify_run_rpc_error(error),
            async |client, options| {
                client
                    .read_inbox_with_options(request.clone(), options)
                    .await
                    .map(|response| response.into_owned())
            },
        )
        .await
    }

    /// Negotiate once for repeated read-only report observation.
    /// The caller bounds the lifetime, renews expired credentials through the
    /// same verified binding, and discards this channel on transport failures.
    pub async fn into_report_reader(self) -> Result<ReportReader, ClientError> {
        let deadline = deadline_after(self.unary_budget_for(ReplayPolicy::ReadOnly))?;
        let (transport, config, bearer) = self.prepare()?;
        let handshake = HandshakeServiceClient::new(transport.clone(), config.clone());
        self.handshake(&handshake, &bearer, deadline, None).await?;
        Ok(ReportReader {
            owner: self,
            client: FormationServiceClient::new(transport, config),
            bearer,
        })
    }

    /// Read a page of Assignment reports through an authenticated connection.
    pub async fn list_task_reports(
        &self,
        request: ListAssignmentReportsRequest,
    ) -> Result<ListAssignmentReportsResponse, ClientError> {
        self.formation_unary(
            ReplayPolicy::ReadOnly,
            None,
            |error| self.classify_run_rpc_error(error),
            async |client, options| {
                client
                    .list_assignment_reports_with_options(request.clone(), options)
                    .await
                    .map(|response| response.into_owned())
            },
        )
        .await
    }

    /// Read one page of the same-owner directory; unsupported peers fail explicitly.
    pub async fn list_active_teams(
        &self,
        request: ListActiveTeamsRequest,
    ) -> Result<ListActiveTeamsResponse, ClientError> {
        self.formation_unary(
            ReplayPolicy::ReadOnly,
            Some(azami_protocol::ACTIVE_TEAM_DIRECTORY_CAPABILITY),
            |error| {
                RunRejection::exact(
                    &error,
                    ErrorCode::InvalidArgument,
                    RunRejection::TEAM_DIRECTORY_CURSOR,
                    2,
                )
                .unwrap_or_else(|| self.classify_run_rpc_error(error))
            },
            async |client, options| {
                client
                    .list_active_teams_with_options(request.clone(), options)
                    .await
                    .map(|response| response.into_owned())
            },
        )
        .await
    }

    /// Read the pane observations and optional Run seating for a picker.
    pub async fn read_picker_view(
        &self,
        request: ReadPickerViewRequest,
    ) -> Result<ReadPickerViewResponse, ClientError> {
        let view = self
            .formation_unary(
                ReplayPolicy::ReadOnly,
                request
                    .worker_create
                    .as_option()
                    .map(|_| azami_protocol::ENROLLED_TEAM_CREATE_CAPABILITY)
                    .or_else(|| role_add_capability(request.seating_intent.as_deref()))
                    .or(Some(PICKER_VIEW_CAPABILITY)),
                |error| self.classify_run_rpc_error(error),
                async |client, options| {
                    client
                        .read_picker_view_with_options(request.clone(), options)
                        .await
                        .map(|response| response.into_owned())
                },
            )
            .await?;

        let seating = view.seating.as_option();
        let target_matches = if let Some(name) = &request.team_name {
            seating.is_some_and(|seating| {
                seating.team_name.as_ref() == Some(name)
                    && seating
                        .run_id
                        .strip_prefix("run:")
                        .is_some_and(|suffix| !suffix.is_empty())
            })
        } else {
            seating.map(|seating| seating.run_id.as_str()) == request.run_id.as_deref()
        };
        if !target_matches
            || seating.is_some_and(|seating| seating.seating_plan_revision.is_empty())
        {
            return Err(ClientError::ProtocolIncompatible);
        }
        Ok(view)
    }

    async fn formation_unary<T>(
        &self,
        policy: ReplayPolicy,
        required_capability: Option<&str>,
        classify_error: impl Fn(ConnectError) -> ClientError,
        call: impl AsyncFn(
            &FormationServiceClient<OriginTransport>,
            CallOptions,
        ) -> Result<T, ConnectError>,
    ) -> Result<T, ClientError> {
        self.retry_unary(policy, async |deadline| {
            self.formation_attempt(
                deadline,
                policy,
                required_capability,
                &classify_error,
                &call,
                None,
            )
            .await
        })
        .await
    }

    async fn formation_attempt<T>(
        &self,
        deadline: Instant,
        policy: ReplayPolicy,
        required_capability: Option<&str>,
        classify_error: &impl Fn(ConnectError) -> ClientError,
        call: &impl AsyncFn(
            &FormationServiceClient<OriginTransport>,
            CallOptions,
        ) -> Result<T, ConnectError>,
        possibly_committed: Option<&mut bool>,
    ) -> Result<T, ClientError> {
        let PreparedFormationAttempt {
            client,
            options,
            replay_safe,
            response_failed,
        } = self
            .prepare_formation_attempt(
                deadline,
                policy,
                required_capability,
                possibly_committed.is_some(),
            )
            .await?;
        let failure = match timeout_at(deadline, call(&client, options)).await {
            Ok(Ok(response)) => return Ok(response),
            Ok(Err(error)) => Some(error),
            Err(_) => None,
        };
        Err(classify_formation_attempt_failure(
            failure,
            policy,
            replay_safe,
            response_failed.as_deref(),
            possibly_committed,
            classify_error,
        ))
    }

    async fn prepare_formation_attempt(
        &self,
        deadline: Instant,
        policy: ReplayPolicy,
        required_capability: Option<&str>,
        track_commit: bool,
    ) -> Result<PreparedFormationAttempt, ClientError> {
        let (transport, config, bearer) = self.prepare()?;
        let handshake = HandshakeServiceClient::new(transport.clone(), config.clone());
        let wire_version = self
            .handshake(&handshake, &bearer, deadline, required_capability)
            .await?;
        let replay_safe = policy.permits_replay(wire_version);
        let response_failed = track_commit.then(|| Arc::new(AtomicBool::new(false)));
        let transport = match &response_failed {
            Some(failed) => transport.observe_body(BodyObservation::Error(Arc::clone(failed))),
            None => transport,
        };
        Ok(PreparedFormationAttempt {
            client: FormationServiceClient::new(transport, config),
            options: call_options(&bearer, deadline)?,
            replay_safe,
            response_failed,
        })
    }

    fn unary_budget_for(&self, policy: ReplayPolicy) -> Duration {
        if policy.permits_replay(HIGHEST_WIRE_VERSION) {
            self.replayable_unary_budget
        } else {
            self.unary_budget
        }
    }

    async fn retry_unary<T>(
        &self,
        policy: ReplayPolicy,
        attempt: impl AsyncFnMut(Instant) -> Result<T, ClientError>,
    ) -> Result<T, ClientError> {
        retry_unavailable(deadline_after(self.unary_budget_for(policy))?, attempt).await
    }

    fn prepare(&self) -> Result<(OriginTransport, ClientConfig, HeaderValue), ClientError> {
        let bearer = self.credential.bearer_header()?;
        let transport = OriginTransport::new(self.private_roots.as_ref())?;
        Ok((transport, ClientConfig::new(self.origin.clone()), bearer))
    }

    async fn handshake(
        &self,
        client: &HandshakeServiceClient<OriginTransport>,
        bearer: &HeaderValue,
        deadline: Instant,
        required_capability: Option<&str>,
    ) -> Result<u32, ClientError> {
        self.negotiate(client, bearer, deadline, required_capability, None, &[])
            .await
            .map(|(version, _)| version)
    }

    async fn negotiate(
        &self,
        client: &HandshakeServiceClient<OriginTransport>,
        bearer: &HeaderValue,
        deadline: Instant,
        required_capability: Option<&str>,
        worker: Option<WorkerHandshake>,
        optional_capabilities: &[&str],
    ) -> Result<(u32, HandshakeResponse), ClientError> {
        let options = call_options(bearer, deadline)?;
        let is_worker = worker.is_some();
        let request = HandshakeRequest {
            peer: PeerCompatibility {
                minimum_supported_version: MINIMUM_WIRE_VERSION,
                version: HIGHEST_WIRE_VERSION,
                capabilities: required_capability
                    .into_iter()
                    .chain(optional_capabilities.iter().copied())
                    .map(str::to_owned)
                    .collect(),
                ..Default::default()
            }
            .into(),
            worker: worker.into(),
            ..Default::default()
        };
        let response = timeout_at(deadline, client.handshake_with_options(request, options))
            .await
            .map_err(|_| ClientError::DeadlineExceeded)?
            .map_err(|error| {
                if is_worker && error.code == ErrorCode::FailedPrecondition {
                    match error.message.as_deref() {
                        Some(azami_protocol::WORKER_OWNED_CODEX_ACTIVATION_BLOCKED) => {
                            return ClientError::WorkerOwnedCodexActivationBlocked;
                        }
                        Some(azami_protocol::WORKER_OWNED_CODEX_UPGRADE_REQUIRED) => {
                            return ClientError::ProtocolIncompatible;
                        }
                        _ => {}
                    }
                }
                self.classify_rpc_error(error)
            })?;
        let response = response.into_owned();
        if matches!(
            &response.outcome,
            Some(Outcome::Rejection(rejection))
                if rejection.code == azami_protocol::azami::v1::handshake_rejection::Code::InvalidWorkerHeartbeatInterval
        ) {
            return Err(ClientError::InvalidConfiguration);
        }
        let version = negotiated_version(&response)?;
        if let Some(required) = required_capability
            && !response
                .peer
                .capabilities
                .iter()
                .any(|capability| capability == required)
        {
            return Err(match required {
                azami_protocol::ROLE_ADDITION_CAPABILITY => ClientError::RoleAdditionUnsupported,
                azami_protocol::EXACT_MESSAGE_RECIPIENT_CAPABILITY => {
                    ClientError::ExactMessageRecipientUnsupported
                }
                _ => ClientError::ProtocolIncompatible,
            });
        }
        Ok((version, response))
    }

    fn classify_ledger_write_rpc_error(&self, error: ConnectError, report: bool) -> ClientError {
        [
            report.then_some((
                ErrorCode::InvalidArgument,
                RunRejection::REPORT_TOO_LARGE,
                2,
            )),
            Some((
                ErrorCode::InvalidArgument,
                RunRejection::INVALID_LEDGER_COMMAND,
                2,
            )),
            Some((ErrorCode::Internal, RunRejection::INVALID_LEDGER_EVENT, 5)),
        ]
        .into_iter()
        .flatten()
        .find_map(|(status, code, exit)| RunRejection::exact(&error, status, code, exit))
        .unwrap_or_else(|| self.classify_run_rpc_error(error))
    }

    fn classify_run_rpc_error(&self, error: ConnectError) -> ClientError {
        if let Some(failure) = RunRejection::LEDGER_READ_FAILURES
            .iter()
            .find_map(|&(status, code, exit)| RunRejection::exact(&error, status, code, exit))
        {
            return failure;
        }
        if let Some(rejection) = RunRejection::from_rpc(&error) {
            return ClientError::RunRejected(rejection);
        }
        self.classify_rpc_error(error)
    }

    fn classify_rpc_error(&self, error: ConnectError) -> ClientError {
        if ledger_reader_unavailable(&error) {
            return ClientError::LedgerReaderUnavailable;
        }
        if matches!(&self.credential, Credential::Member(_))
            && error.code == ErrorCode::Unauthenticated
            && error.message.as_deref() == Some("run_ended")
            && error.details.iter().any(|detail| {
                use azami_protocol::azami::v1::MemberRunEnded;
                detail.type_url == MemberRunEnded::FULL_NAME
                    || detail.type_url == MemberRunEnded::TYPE_URL
            })
        {
            return ClientError::RunRejected(RunRejection {
                code: "run_ended",
                actor_required: false,
                exit_code: 5,
                recovery: RecoveryAction::InspectOutcome,
                abandon_after_unix_ms: None,
            });
        }
        if let Some(failure) = error.source().and_then(transport_failure) {
            return failure;
        }
        match error.code {
            ErrorCode::Unauthenticated => match self.credential {
                Credential::Member(_) => ClientError::MemberCredentialRejected,
                _ => ClientError::RemoteAuthenticationRejected,
            },
            ErrorCode::DeadlineExceeded => ClientError::DeadlineExceeded,
            ErrorCode::Unavailable => ClientError::Unavailable,
            _ => ClientError::ServerErrorUnknown,
        }
    }
}

/// Retry classified transient unavailability within the supplied deadline.
///
/// # Errors
/// Returns the final refusal or the deadline error. Each attempt must observe
/// the supplied deadline and must be safe to repeat after a transient error.
pub async fn retry_unavailable<T>(
    deadline: Instant,
    attempt: impl AsyncFnMut(Instant) -> Result<T, ClientError>,
) -> Result<T, ClientError> {
    retry_unavailable_with_backoff(deadline, UNARY_RETRY_DELAY, MAX_UNARY_RETRY_DELAY, attempt)
        .await
}

fn retryable_report_preparation(error: ClientError) -> bool {
    error.retry_safe()
}

fn classify_formation_attempt_failure(
    failure: Option<ConnectError>,
    policy: ReplayPolicy,
    replay_safe: bool,
    response_failed: Option<&AtomicBool>,
    possibly_committed: Option<&mut bool>,
    classify_error: &dyn Fn(ConnectError) -> ClientError,
) -> ClientError {
    let Some(error) = failure else {
        if let Some(possibly_committed) = possibly_committed {
            *possibly_committed = true;
        }
        return if replay_safe {
            ClientError::DeadlineExceeded
        } else {
            ClientError::OutcomeUnknown
        };
    };
    let unsent = connect_failed_before_dispatch(&error) || ledger_reader_unavailable(&error);
    // Connect discards the source of unary body read errors.
    let error = if error.code == ErrorCode::Internal
        && response_failed.is_some_and(|failed| failed.load(Ordering::Relaxed))
    {
        ClientError::Unavailable
    } else {
        classify_error(error)
    };
    if !unsent
        && !matches!(error, ClientError::RunRejected(_))
        && (error.retry_safe()
            || matches!(policy, ReplayPolicy::UnreconciledReport)
                && error == ClientError::ServerErrorUnknown)
    {
        if let Some(possibly_committed) = possibly_committed {
            *possibly_committed = true;
        }
        if !replay_safe {
            return ClientError::OutcomeUnknown;
        }
    }
    error
}

async fn retry_unavailable_with_backoff<T>(
    deadline: Instant,
    mut delay: Duration,
    max_delay: Duration,
    mut attempt: impl AsyncFnMut(Instant) -> Result<T, ClientError>,
) -> Result<T, ClientError> {
    let mut deadline_failure = None;
    loop {
        if Instant::now() >= deadline {
            return Err(deadline_failure.unwrap_or(ClientError::DeadlineExceeded));
        }
        match attempt(deadline).await {
            Err(
                error @ (ClientError::Unavailable
                | ClientError::LedgerReaderUnavailable
                | ClientError::MemberBinding(MemberBindingFailure::ObservationUnavailable(
                    _,
                ))),
            ) => {
                match error {
                    ClientError::LedgerReaderUnavailable => {
                        deadline_failure = Some(ClientError::LedgerReaderDeadlineExceeded);
                    }
                    ClientError::MemberBinding(_) => deadline_failure = Some(error),
                    _ => {}
                }
                let pause = delay.min(deadline.saturating_duration_since(Instant::now()));
                sleep(pause).await;
                delay = (delay * 2).min(max_delay);
            }
            Err(ClientError::DeadlineExceeded) => {
                return Err(deadline_failure.unwrap_or(ClientError::DeadlineExceeded));
            }
            // An RPC can report its stage timeout before the enclosing timer fires.
            Err(error @ ClientError::MemberBinding(stage))
                if stage.classification() == ClientError::DeadlineExceeded =>
            {
                return Err(deadline_failure.unwrap_or(error));
            }
            result => return result,
        }
    }
}

async fn with_one_retry<T>(
    budget: Duration,
    attempt: impl AsyncFn(Instant) -> Result<T, ClientError>,
) -> Result<T, ClientError> {
    let deadline = deadline_after(budget)?;
    let result = attempt(deadline).await;
    if matches!(&result, Err(ClientError::Unavailable))
        && deadline.saturating_duration_since(Instant::now()) > UNARY_RETRY_DELAY
    {
        sleep(UNARY_RETRY_DELAY).await;
        return attempt(deadline).await;
    }
    result
}

fn deadline_after(budget: Duration) -> Result<Instant, ClientError> {
    Instant::now()
        .checked_add(budget)
        .map(|deadline| {
            formation_entry::invocation_deadline().map_or(deadline, |cap| deadline.min(cap))
        })
        .ok_or(ClientError::InvalidConfiguration)
}

fn delivery_rpc_error(error: ConnectError) -> ClientError {
    let code = match error.code {
        ErrorCode::InvalidArgument => "invalid_arguments",
        ErrorCode::NotFound => "delivery_not_found",
        ErrorCode::AlreadyExists => "ledger_command_conflict",
        ErrorCode::FailedPrecondition => match error.message.as_deref() {
            Some("delivery_invalid_transition") => "delivery_invalid_transition",
            Some("delivery_destination_changed") => "delivery_destination_changed",
            Some("delivery_observation_unavailable") => "delivery_observation_unavailable",
            Some("delivery_worker_maintenance") => "delivery_worker_maintenance",
            Some("delivery_receipt_evidence_invalid") => "delivery_receipt_evidence_invalid",
            Some("delivery_outcome_recorded") => "delivery_outcome_recorded",
            Some("assignment_already_closed") => "assignment_already_closed",
            Some("run_ended") => "run_ended",
            Some("delivery_input_already_admitted") => "delivery_input_already_admitted",
            Some("worker_delivery_connection_expired") => "worker_delivery_connection_expired",
            Some("direct_delivery_offer_unavailable") => "direct_delivery_offer_unavailable",
            Some("ledger_event_kind_unavailable") => "ledger_event_kind_unavailable",
            _ => return worker_rpc_error(error),
        },
        ErrorCode::Unimplemented => return ClientError::ProtocolIncompatible,
        _ => return worker_rpc_error(error),
    };
    let exit_code = if code == "invalid_arguments" { 2 } else { 5 };
    ClientError::RunRejected(RunRejection {
        code,
        actor_required: false,
        exit_code,
        recovery: RecoveryAction::InspectOutcome,
        abandon_after_unix_ms: None,
    })
}

fn retirement_rpc_error(error: ConnectError) -> ClientError {
    use WorkerRetirementRefusal as Refusal;
    let refusal = match (error.code, error.message.as_deref()) {
        (ErrorCode::FailedPrecondition, Some("worker_retirement_unsupported"))
        | (ErrorCode::Unimplemented, _) => Some(Refusal::Unsupported),
        (ErrorCode::FailedPrecondition, Some("worker_retirement_stale")) => Some(Refusal::Stale),
        (ErrorCode::FailedPrecondition, Some("worker_retirement_pending")) => {
            Some(Refusal::PendingEvidence)
        }
        _ => None,
    };
    if let Some(refusal) = refusal {
        return ClientError::WorkerRetirement(refusal);
    }
    if error.code == ErrorCode::FailedPrecondition
        && error.message.as_deref() != Some("worker_delivery_connection_expired")
    {
        return ClientError::ServerErrorUnknown;
    }
    worker_rpc_error(error)
}

fn ledger_reader_unavailable(error: &ConnectError) -> bool {
    error.code == ErrorCode::Unavailable
        && error.message.as_deref() == Some(azami_protocol::LEDGER_READER_UNAVAILABLE)
}

fn worker_rpc_error(error: ConnectError) -> ClientError {
    if ledger_reader_unavailable(&error) {
        return ClientError::LedgerReaderUnavailable;
    }
    if let Some(failure) = RunRejection::exact(
        &error,
        ErrorCode::FailedPrecondition,
        "worker_delivery_connection_expired",
        5,
    ) {
        return failure;
    }
    match error.code {
        ErrorCode::Unauthenticated => ClientError::RemoteAuthenticationRejected,
        ErrorCode::FailedPrecondition
            if matches!(
                error.message.as_deref(),
                Some("worker_delivery_receipts_unsupported" | "worker_observations_unsupported")
            ) =>
        {
            ClientError::ProtocolIncompatible
        }
        ErrorCode::FailedPrecondition | ErrorCode::Aborted => ClientError::Unavailable,
        ErrorCode::DeadlineExceeded => ClientError::DeadlineExceeded,
        ErrorCode::Unavailable => error
            .source()
            .and_then(transport_failure)
            .unwrap_or(ClientError::Unavailable),
        _ => ClientError::ServerErrorUnknown,
    }
}

#[cfg(test)]
#[tokio::test(start_paused = true)]
async fn member_observation_wait_preserves_the_reason_at_the_invocation_deadline() {
    let deadline = Instant::now() + Duration::from_millis(300);
    let waiting = ClientError::MemberBinding(MemberBindingFailure::ObservationUnavailable(None));
    let result = timeout_at(
        deadline,
        retry_unavailable(deadline, async |_| Err::<(), _>(waiting)),
    )
    .await;
    assert_eq!(result.unwrap(), Err(waiting));
    assert_eq!(Instant::now(), deadline);

    let denial = ClientError::MemberCredentialRejected;
    assert_eq!(
        retry_unavailable(Instant::now() + Duration::from_secs(1), async |_| Err::<
            (),
            _,
        >(
            denial
        ))
        .await,
        Err(denial)
    );
}

#[cfg(test)]
#[tokio::test(start_paused = true)]
async fn reader_gate_keeps_its_reason_when_the_original_budget_expires() {
    let gate = || ConnectError::unavailable(azami_protocol::LEDGER_READER_UNAVAILABLE);
    assert_eq!(
        worker_rpc_error(gate()),
        ClientError::LedgerReaderUnavailable
    );
    assert!(!ledger_reader_unavailable(
        &ConnectError::permission_denied(azami_protocol::LEDGER_READER_UNAVAILABLE)
    ));
    let deadline = Instant::now() + Duration::from_millis(300);
    assert_eq!(
        retry_unavailable(deadline, async |_| Err::<(), _>(worker_rpc_error(gate()))).await,
        Err(ClientError::LedgerReaderDeadlineExceeded)
    );
    assert_eq!(Instant::now(), deadline);
}

fn call_options(bearer: &HeaderValue, deadline: Instant) -> Result<CallOptions, ClientError> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err(ClientError::DeadlineExceeded);
    }
    Ok(CallOptions::default()
        .with_header(AUTHORIZATION, bearer.clone())
        .with_timeout(remaining))
}

fn connect_failed_before_dispatch(error: &ConnectError) -> bool {
    let mut cause = error.source();
    while let Some(error) = cause {
        if let Some(error) = error.downcast_ref::<hyper_util::client::legacy::Error>() {
            return error.is_connect();
        }
        cause = error.source();
    }
    false
}

fn response_interrupted(error: &ConnectError) -> bool {
    error.code == ErrorCode::Internal
        && error
            .source()
            .is_some_and(|source| source.is::<hyper::Error>())
}

fn transient_connect_failure(error: &ConnectError) -> bool {
    if !connect_failed_before_dispatch(error) {
        return false;
    }
    let mut cause = error.source();
    while let Some(error) = cause {
        if let Some(error) = error.downcast_ref::<std::io::Error>()
            && matches!(
                error.kind(),
                std::io::ErrorKind::ConnectionRefused
                    | std::io::ErrorKind::ConnectionReset
                    | std::io::ErrorKind::ConnectionAborted
                    | std::io::ErrorKind::NotConnected
                    | std::io::ErrorKind::TimedOut
            )
        {
            return true;
        }
        cause = error.source();
    }
    false
}

fn validate_origin(origin: &str) -> Result<Uri, ClientError> {
    azami_origin::parse(origin)
        .map(azami_origin::Origin::into_uri)
        .map_err(|_| ClientError::EndpointRejected)
}

fn negotiated_version(response: &HandshakeResponse) -> Result<u32, ClientError> {
    let peer = response
        .peer
        .as_option()
        .ok_or(ClientError::ProtocolIncompatible)?;
    let minimum = MINIMUM_WIRE_VERSION.max(peer.minimum_supported_version);
    let highest = HIGHEST_WIRE_VERSION.min(peer.version);

    // A rejected or malformed handshake cannot authorize any further calls.
    if peer.minimum_supported_version > 0
        && minimum <= highest
        && response.outcome == Some(Outcome::NegotiatedVersion(highest))
    {
        Ok(highest)
    } else {
        Err(ClientError::ProtocolIncompatible)
    }
}

#[derive(Clone)]
struct OriginTransport {
    http: HyperClient<HttpsConnector<HttpConnector>, ClientBody>,
    body_observation: Option<BodyObservation>,
}

impl OriginTransport {
    #[allow(
        deprecated,
        reason = "Use the workspace's Rustls crypto provider explicitly"
    )]
    fn new(private_roots: Option<&rustls::RootCertStore>) -> Result<Self, ClientError> {
        let roots = private_roots.cloned().unwrap_or_else(|| {
            rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned())
        });
        let tls = rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .map_err(|_| ClientError::TlsFailed)?
        .with_root_certificates(roots)
        .with_no_client_auth();
        // All requests originate from the validated URI, and redirects never reach the connector.
        let mut tcp = HttpConnector::new();
        tcp.enforce_http(false);
        tcp.set_nodelay(true);
        let connector = HttpsConnectorBuilder::new()
            .with_tls_config(tls)
            .https_or_http()
            .enable_http1()
            .enable_http2()
            .wrap_connector(tcp);
        let mut builder = HyperClient::builder(TokioExecutor::new());
        builder.retry_canceled_requests(false);
        Ok(Self {
            http: builder.build(connector),
            body_observation: None,
        })
    }

    fn observe_body(mut self, observation: BodyObservation) -> Self {
        self.body_observation = Some(observation);
        self
    }
}

impl ClientTransport for OriginTransport {
    type ResponseBody = ObservedBody;
    type Error = ConnectError;

    fn send(
        &self,
        request: Request<ClientBody>,
    ) -> BoxFuture<'static, Result<Response<Self::ResponseBody>, Self::Error>> {
        let pending_response = self.http.request(request);
        let observation = self.body_observation.clone();
        Box::pin(async move {
            let response = pending_response.await.map_err(|error| {
                ConnectError::unavailable_from_transport("Connection failed", error)
            })?;
            if response.status().is_redirection() {
                return Err(ConnectError::invalid_argument("Redirect rejected")
                    .with_source(ClientError::EndpointRejected));
            }
            Ok(response.map(|body| ObservedBody { body, observation }))
        })
    }
}

#[derive(Clone)]
enum BodyObservation {
    Error(Arc<AtomicBool>),
    EndOrError(Arc<AtomicBool>),
}

struct ObservedBody {
    body: Incoming,
    observation: Option<BodyObservation>,
}

impl Body for ObservedBody {
    type Data = <Incoming as Body>::Data;
    type Error = <Incoming as Body>::Error;

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Self::Data>, Self::Error>>> {
        let this = self.get_mut();
        let frame = Pin::new(&mut this.body).poll_frame(cx);
        match (&this.observation, &frame) {
            (
                Some(BodyObservation::Error(flag) | BodyObservation::EndOrError(flag)),
                Poll::Ready(Some(Err(_))),
            )
            | (Some(BodyObservation::EndOrError(flag)), Poll::Ready(None)) => {
                flag.store(true, Ordering::Relaxed);
            }
            _ => {}
        }
        frame
    }

    fn size_hint(&self) -> SizeHint {
        self.body.size_hint()
    }

    fn is_end_stream(&self) -> bool {
        self.body.is_end_stream()
    }
}

fn transport_failure(mut cause: &(dyn Error + 'static)) -> Option<ClientError> {
    loop {
        if let Some(failure) = cause.downcast_ref::<ClientError>() {
            return Some(*failure);
        }
        if cause.is::<rustls::Error>() {
            return Some(ClientError::TlsFailed);
        }
        // std::io::Error exposes the concrete transport error through get_ref.
        cause = if let Some(error) = cause.downcast_ref::<io::Error>() {
            error.get_ref()?
        } else {
            cause.source()?
        };
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
#[test]
fn definite_worker_disconnection_is_not_classified_as_an_unknown_outcome() {
    let classified = delivery_rpc_error(ConnectError::failed_precondition(
        "worker_delivery_connection_expired",
    ));
    assert_eq!(classified.code(), "worker_delivery_connection_expired");
    assert!(!classified.retry_safe());
}

#[cfg(test)]
#[test]
fn an_active_input_lease_keeps_its_code_with_or_without_a_deadline_detail() {
    let plain = ConnectError::failed_precondition("delivery_input_lease_active");
    let legacy = ClientError::RunRejected(RunRejection::from_rpc(&plain).unwrap());
    assert_eq!(legacy.code(), "delivery_input_lease_active");
    assert!(legacy.retry_safe());
    assert_eq!(legacy.next_action(), RecoveryAction::RetrySameOperation);
    assert_eq!(legacy.delivery_input_abandon_after_unix_ms(), None);

    let with_detail = plain.with_detail(connectrpc::ErrorDetail::from_message(
        "azami.v1.DeliveryInputLeaseActive",
        &DeliveryInputLeaseActive {
            abandon_after_unix_ms: 1_234,
            ..Default::default()
        },
    ));
    let error = ClientError::RunRejected(RunRejection::from_rpc(&with_detail).unwrap());
    assert_eq!(error.code(), legacy.code());
    assert!(error.retry_safe());
    assert_eq!(error.delivery_input_abandon_after_unix_ms(), Some(1_234));
}

#[cfg(test)]
#[test]
fn a_typed_ended_member_credential_rejection_survives_negotiation() {
    let client = Client::new(
        "http://127.0.0.1:1234",
        5,
        Credential::Member(SecretString::from("test-member")),
    )
    .unwrap();
    let error = ConnectError::unauthenticated("run_ended").with_detail(
        connectrpc::ErrorDetail::from_message(
            "azami.v1.MemberRunEnded",
            &azami_protocol::azami::v1::MemberRunEnded::default(),
        ),
    );
    assert_eq!(client.classify_rpc_error(error).code(), "run_ended");
}

#[cfg(test)]
#[tokio::test]
async fn an_input_permit_stays_bound_to_its_original_generation_and_session() {
    let permit = || DeliveryInputPermit {
        admission_event_id: "admission".into(),
        delivery_id: "delivery".into(),
        expected_session_id: "session".into(),
        connection_generation: "original".into(),
        deadline: Instant::now() + Duration::from_secs(5),
        suspend_deadline: Duration::MAX,
    };

    assert!(
        permit()
            .into_deadline("delivery", "session", "reconnected")
            .is_none()
    );
    assert!(
        permit()
            .into_deadline("delivery", "changed", "original")
            .is_none()
    );
    assert!(
        permit()
            .into_deadline("delivery", "session", "original")
            .is_some()
    );
}

#[cfg(test)]
#[tokio::test]
async fn an_expired_acknowledged_permit_still_identifies_the_admission() {
    let deadline = Instant::now() - Duration::from_millis(1);
    let permit = DeliveryInputPermit {
        admission_event_id: "admission".into(),
        delivery_id: "delivery".into(),
        expected_session_id: "session".into(),
        connection_generation: "generation".into(),
        deadline,
        suspend_deadline: Duration::ZERO,
    };
    assert_eq!(permit.admission_event_id(), "admission");
    assert_eq!(
        permit.into_deadline("delivery", "session", "generation"),
        Some(deadline.into_std())
    );
}

#[cfg(test)]
#[test]
fn acknowledged_input_permit_expires_during_host_suspend() {
    let awake_now = Instant::now();
    let permit = || DeliveryInputPermit {
        admission_event_id: "admission".into(),
        delivery_id: "delivery".into(),
        expected_session_id: "session".into(),
        connection_generation: "generation".into(),
        deadline: awake_now + Duration::from_secs(5),
        suspend_deadline: Duration::from_secs(105),
    };
    for (reading, remaining) in [
        (Some(Duration::from_secs(102)), Duration::from_secs(3)),
        (Some(Duration::from_secs(105)), Duration::ZERO),
        (Some(Duration::from_secs(120)), Duration::ZERO),
        (None, Duration::ZERO),
    ] {
        assert_eq!(
            permit().deadline_at("delivery", "session", "generation", awake_now, reading),
            Some((awake_now + remaining).into_std()),
        );
    }
}

#[cfg(test)]
#[tokio::test(start_paused = true)]
async fn a_reader_without_input_support_rejects_admission_after_binding() {
    use axum::{Router, body::Bytes, routing::post};
    use azami_protocol::azami::v1::{BindDeliverySessionResponse, WorkerConnection};

    // Real loopback I/O may wait while the runtime is idle. Keep the paused
    // clock from auto-advancing until the protocol exchange is complete.
    let started = Instant::now();
    let (release_clock, hold_clock) = std::sync::mpsc::channel::<()>();
    let clock_guard = tokio::task::spawn_blocking(move || {
        let _ = hold_clock.recv();
    });

    let advertised = Arc::new(std::sync::Mutex::new(Vec::new()));
    let omitted = Arc::new(std::sync::Mutex::new(None));
    let router = Router::new()
        .route(
            "/azami.v1.HandshakeService/Handshake",
            post({
                let advertised = Arc::clone(&advertised);
                let omitted = Arc::clone(&omitted);
                move |bytes: Bytes| {
                    let advertised = Arc::clone(&advertised);
                    let omitted = Arc::clone(&omitted);
                    async move {
                        let request = HandshakeRequest::decode_from_slice(&bytes).unwrap();
                        advertised
                            .lock()
                            .unwrap()
                            .push(request.peer.capabilities.clone());
                        let response = HandshakeResponse {
                            peer: PeerCompatibility {
                                version: 1,
                                minimum_supported_version: 1,
                                capabilities: azami_protocol::WORKER_NATIVE_INPUT_CAPABILITIES
                                    .into_iter()
                                    .chain([WORKER_CONNECTION_CAPABILITY])
                                    .filter(|capability| {
                                        Some(*capability) != *omitted.lock().unwrap()
                                    })
                                    .map(str::to_owned)
                                    .collect(),
                                ..Default::default()
                            }
                            .into(),
                            worker: WorkerConnection {
                                node_id: "node".into(),
                                generation: "generation".into(),
                                ..Default::default()
                            }
                            .into(),
                            outcome: Some(Outcome::NegotiatedVersion(1)),
                            ..Default::default()
                        };
                        (
                            [(axum::http::header::CONTENT_TYPE, "application/proto")],
                            response.encode_to_vec(),
                        )
                    }
                }
            }),
        )
        .route(
            "/azami.v1.WorkerService/BindDeliverySession",
            post(|| async {
                let bound = BindDeliverySessionResponse {
                    event_id: "bind".into(),
                    ..Default::default()
                };
                (
                    [(axum::http::header::CONTENT_TYPE, "application/proto")],
                    bound.encode_to_vec(),
                )
            }),
        )
        .route(
            "/azami.v1.WorkerService/BeginDeliveryInput",
            post(|| async {
                (
                    axum::http::StatusCode::BAD_REQUEST,
                    [(axum::http::header::CONTENT_TYPE, "application/json")],
                    r#"{"code":"failed_precondition","message":"ledger_event_kind_unavailable"}"#,
                )
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let client = Client::new(
        &url,
        2_000,
        Credential::Worker(SecretString::from("fixture-worker")),
    )
    .unwrap()
    .with_delivery_offers();
    let legacy = client
        .connect_worker(WorkerHandshake::default())
        .await
        .unwrap();
    assert!(matches!(
        legacy
            .begin_delivery_input("delivery", "session", "bind")
            .await,
        Err(ClientError::ProtocolIncompatible)
    ));
    let worker = client
        .connect_input_worker(WorkerHandshake::default(), false)
        .await
        .unwrap();
    let bound = worker
        .bind_delivery_session(BindDeliverySessionRequest::default())
        .await
        .unwrap();
    let rejected = worker
        .begin_delivery_input("delivery", "session", &bound)
        .await
        .unwrap_err();
    let input_supported = cfg!(any(target_os = "macos", target_os = "linux"));
    assert_eq!(
        rejected.code(),
        if input_supported {
            "ledger_event_kind_unavailable"
        } else {
            "client_protocol_incompatible"
        }
    );
    assert!(!rejected.retry_safe());
    for missing in azami_protocol::WORKER_NATIVE_INPUT_CAPABILITIES {
        *omitted.lock().unwrap() = Some(missing);
        let worker = client
            .connect_input_worker(WorkerHandshake::default(), false)
            .await
            .unwrap();
        assert!(
            matches!(
                worker
                    .begin_delivery_input("delivery", "session", &bound)
                    .await,
                Err(ClientError::ProtocolIncompatible)
            ),
            "{missing}"
        );
    }
    let advertised = advertised.lock().unwrap().clone();
    assert!(
        !advertised[0]
            .iter()
            .any(|cap| cap == WORKER_DELIVERY_INPUT_CAPABILITY)
    );
    assert_eq!(
        advertised[1]
            .iter()
            .any(|cap| cap == WORKER_DELIVERY_INPUT_CAPABILITY),
        input_supported
    );
    server.abort();
    assert_eq!(Instant::now(), started);
    drop(release_clock);
    clock_guard.await.unwrap();
}

#[cfg(test)]
#[tokio::test]
async fn status_requires_the_fields_consumed_by_each_route() {
    use axum::{Router, routing::post};
    use std::sync::atomic::{AtomicUsize, Ordering};
    for (advertised, included, credential) in [
        (
            false,
            false,
            Credential::Client(SecretString::from("fixture")),
        ),
        (
            true,
            true,
            Credential::Client(SecretString::from("fixture")),
        ),
        (
            true,
            false,
            Credential::Client(SecretString::from("fixture")),
        ),
        (
            false,
            true,
            Credential::Client(SecretString::from("fixture")),
        ),
        (
            true,
            true,
            Credential::Member(SecretString::from("fixture")),
        ),
        (
            false,
            false,
            Credential::Member(SecretString::from("fixture")),
        ),
        (
            true,
            false,
            Credential::Member(SecretString::from("fixture")),
        ),
    ] {
        let status_calls = Arc::new(AtomicUsize::new(0));
        let calls = Arc::clone(&status_calls);
        let router = Router::new()
            .route(
                "/azami.v1.HandshakeService/Handshake",
                post(move || async move {
                    let response = HandshakeResponse {
                        peer: PeerCompatibility {
                            version: 1,
                            minimum_supported_version: 1,
                            capabilities: if advertised {
                                vec![azami_protocol::RUN_MEMBER_STATUS_CAPABILITY.into()]
                            } else {
                                vec![]
                            },
                            ..Default::default()
                        }
                        .into(),
                        outcome: Some(Outcome::NegotiatedVersion(1)),
                        ..Default::default()
                    };
                    (
                        [(http::header::CONTENT_TYPE, "application/proto")],
                        response.encode_to_vec(),
                    )
                }),
            )
            .route(
                "/azami.v1.FormationService/ReadRunStatus",
                post(move |bytes: axum::body::Bytes| {
                    calls.fetch_add(1, Ordering::Relaxed);
                    async move {
                        let request = ReadRunStatusRequest::decode_from_slice(&bytes).unwrap();
                        let name = request.team_name.as_deref();
                        let mut response = ReadRunStatusResponse {
                            run_id: if name == Some("bad-id") {
                                "bad-id"
                            } else {
                                "run:fixture"
                            }
                            .into(),
                            open_assignments: 3,
                            member_overview: included
                                .then(|| RunMemberOverview {
                                    scope: "run".into(),
                                    ..Default::default()
                                })
                                .into(),
                            ..Default::default()
                        };
                        if request.message_recipients_only && request.run_id == "run:recipients" {
                            response.member_overview = None.into();
                            response.message_recipients = Some(Default::default()).into();
                            response
                                .message_recipients
                                .as_option_mut()
                                .unwrap()
                                .member_ids = vec!["member-fixture".into()];
                        }
                        if let Some(name) = name {
                            response.member_overview = None.into();
                            response.team_name =
                                Some(if name == "bad-name" { "other" } else { name }.into());
                        }
                        (
                            [(http::header::CONTENT_TYPE, "application/proto")],
                            response.encode_to_vec(),
                        )
                    }
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let client = Client::new(&format!("http://{addr}"), 5000, credential).unwrap();
        let response = client
            .read_run_status(ReadRunStatusRequest {
                run_id: "run:fixture".into(),
                ..Default::default()
            })
            .await;
        assert_eq!(
            status_calls.load(Ordering::Relaxed),
            usize::from(advertised)
        );
        if advertised && included {
            let response = response.unwrap();
            assert_eq!(response.open_assignments, 3);
            assert_eq!(response.member_overview.scope, "run");
        } else {
            assert_eq!(response.unwrap_err(), ClientError::ProtocolIncompatible);
        }
        let recipients = client
            .read_run_status(ReadRunStatusRequest {
                run_id: "run:fixture".into(),
                message_recipients_only: true,
                ..Default::default()
            })
            .await;
        assert!(matches!(recipients, Err(ClientError::ProtocolIncompatible)));
        let recipients = client
            .read_run_status(ReadRunStatusRequest {
                run_id: "run:recipients".into(),
                message_recipients_only: true,
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(recipients.message_recipients.member_ids, ["member-fixture"]);
        assert!(recipients.member_overview.is_unset());
        if matches!(client.credential, Credential::Client(_)) {
            assert_eq!(
                client.resolve_team_id("fixture").await.unwrap(),
                "run:fixture"
            );
            for name in ["bad-name", "bad-id"] {
                assert_eq!(
                    client.resolve_team_id(name).await.unwrap_err(),
                    ClientError::ProtocolIncompatible
                );
            }
        }
        let recipients = client
            .read_run_status(ReadRunStatusRequest {
                run_id: "legacy".into(),
                message_recipients_only: true,
                ..Default::default()
            })
            .await;
        assert!(matches!(recipients, Err(ClientError::ProtocolIncompatible)));
        server.abort();
    }
}

fn role_add_capability(intent: Option<&[u8]>) -> Option<&'static str> {
    intent
        .filter(|bytes| bytes.starts_with(b"[3,"))
        .map(|_| azami_protocol::ROLE_ADDITION_CAPABILITY)
}
