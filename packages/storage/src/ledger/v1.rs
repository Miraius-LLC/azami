//! The frozen JSON representation of a schema-version 1 ledger transition.
//!
//! The field order and names below are part of the stored format. Keep domain
//! conversions here so Rust type and field names can evolve independently.

use azami_formation::{
    DeliveryBindEvidence, DeliveryDeferralReason, DeliveryHookEvidence, DeliveryId,
    DeliveryInputAdmission, DeliveryNativeRoute, DeliveryNonSubmission,
    DeliveryNonSubmissionReason, DeliveryReceiptRecord, DeliveryReceiptSource,
    DeliveryReceiptStage, FormationDefinition, FormationId, MemberId, Report, ReportId, ReportKind,
    Role, RoleId, RunId, RunStart, RunTransition, SeatBinding, SeatingChange, Task, TaskDefaults,
    TaskId,
};
use serde::{Deserialize, Serialize};

pub(super) fn encode(transition: &RunTransition) -> serde_json::Result<String> {
    serde_json::to_string(&Payload::try_from(transition)?)
}

pub(super) fn decode(json: &str) -> serde_json::Result<RunTransition> {
    decode_event(json, "", 0, None, super::SCHEMA_VERSION)
}

pub(super) fn decode_event(
    json: &str,
    event_id: &str,
    occurred_at: i64,
    source_at: Option<i64>,
    version: i64,
) -> serde_json::Result<RunTransition> {
    let payload = serde_json::from_str::<Payload>(json)?;
    let owned_bind = version == super::OWNED_BIND_VERSION;
    if owned_bind
        && matches!(
            &payload,
            Payload::DeliverySessionBound {
                native_session_id: Some(_),
                ..
            }
        )
    {
        return Err(serde_json::Error::io(
            std::io::ErrorKind::InvalidData.into(),
        ));
    }
    Ok(payload.into_transition(event_id, occurred_at, source_at, owned_bind))
}

#[cfg(test)]
pub(super) fn fixture_start() -> RunStart {
    #[derive(Deserialize)]
    struct Fixture {
        start: Start,
    }
    let payload = include_str!("../../tests/fixtures/ledger-v1.jsonl")
        .lines()
        .next()
        .unwrap();
    serde_json::from_str::<Fixture>(payload)
        .unwrap()
        .start
        .into()
}

pub(super) fn decode_report_facts(facts: serde_json::Value) -> serde_json::Result<RunTransition> {
    let payload = serde_json::from_value::<Payload>(facts)?;
    Ok(payload.into_transition("", 0, None, false))
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum ReceiptStage {
    Received,
    TurnStarted,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum ReceiptSource {
    Worker,
    AgentHook,
    OwnedProvider,
}

#[derive(Deserialize, Serialize)]
struct OwnedEvidence {
    session_id: String,
    bind_event_id: String,
    admission_event_id: String,
    admission_generation: String,
    turn_id: String,
}

impl From<&azami_formation::OwnedDeliveryEvidence> for OwnedEvidence {
    fn from(value: &azami_formation::OwnedDeliveryEvidence) -> Self {
        Self {
            session_id: value.session_id.clone(),
            bind_event_id: value.bind_event_id.clone(),
            admission_event_id: value.admission_event_id.clone(),
            admission_generation: value.admission_generation.clone(),
            turn_id: value.turn_id.clone(),
        }
    }
}

impl From<OwnedEvidence> for azami_formation::OwnedDeliveryEvidence {
    fn from(value: OwnedEvidence) -> Self {
        Self {
            session_id: value.session_id,
            bind_event_id: value.bind_event_id,
            admission_event_id: value.admission_event_id,
            admission_generation: value.admission_generation,
            turn_id: value.turn_id,
        }
    }
}

#[derive(Deserialize, Serialize)]
struct HookEvidence {
    session_id: String,
    token_digest: [u8; 32],
}

impl From<&DeliveryHookEvidence> for HookEvidence {
    fn from(evidence: &DeliveryHookEvidence) -> Self {
        Self {
            session_id: evidence.session_id.clone(),
            token_digest: evidence.token_digest,
        }
    }
}

impl From<HookEvidence> for DeliveryHookEvidence {
    fn from(evidence: HookEvidence) -> Self {
        Self {
            session_id: evidence.session_id,
            token_digest: evidence.token_digest,
        }
    }
}

#[derive(Deserialize, Serialize)]
enum DeferralReason {
    #[serde(rename = "worker_unavailable")]
    WorkerUnavailable,
    #[serde(rename = "binding_changed")]
    BindingChanged,
    #[serde(rename = "no_eligible_native_route")]
    NoEligibleNativeRoute,
    #[serde(rename = "worker_at_capacity")]
    WorkerAtCapacity,
    #[serde(rename = "observation_unavailable")]
    ObservationUnavailable,
}

impl TryFrom<DeliveryDeferralReason> for DeferralReason {
    type Error = serde_json::Error;

    fn try_from(value: DeliveryDeferralReason) -> Result<Self, Self::Error> {
        Ok(match value {
            DeliveryDeferralReason::WorkerUnavailable => Self::WorkerUnavailable,
            DeliveryDeferralReason::BindingChanged => Self::BindingChanged,
            DeliveryDeferralReason::NoEligibleNativeRoute => Self::NoEligibleNativeRoute,
            DeliveryDeferralReason::WorkerAtCapacity => Self::WorkerAtCapacity,
            DeliveryDeferralReason::ObservationUnavailable => Self::ObservationUnavailable,
            DeliveryDeferralReason::WorkerCancellationUnsupported => {
                return Err(serde::ser::Error::custom(
                    "unsupported cancellation requires its dedicated event kind",
                ));
            }
            DeliveryDeferralReason::PayloadTooLarge => {
                return Err(serde::ser::Error::custom(
                    "payload-size deferral requires codec version 2",
                ));
            }
            _ => {
                return Err(serde::ser::Error::custom(
                    "detailed deferral requires codec version 3",
                ));
            }
        })
    }
}

impl From<DeferralReason> for DeliveryDeferralReason {
    fn from(value: DeferralReason) -> Self {
        match value {
            DeferralReason::WorkerUnavailable => Self::WorkerUnavailable,
            DeferralReason::BindingChanged => Self::BindingChanged,
            DeferralReason::NoEligibleNativeRoute => Self::NoEligibleNativeRoute,
            DeferralReason::WorkerAtCapacity => Self::WorkerAtCapacity,
            DeferralReason::ObservationUnavailable => Self::ObservationUnavailable,
        }
    }
}

#[derive(Deserialize, Serialize)]
enum NativeRoute {
    #[serde(rename = "session_queue")]
    SessionQueue,
    #[serde(rename = "session_socket")]
    SessionSocket,
    #[serde(rename = "owned_codex")]
    OwnedCodex,
}

impl From<DeliveryNativeRoute> for NativeRoute {
    fn from(value: DeliveryNativeRoute) -> Self {
        match value {
            DeliveryNativeRoute::SessionQueue => Self::SessionQueue,
            DeliveryNativeRoute::SessionSocket => Self::SessionSocket,
            DeliveryNativeRoute::Owned => Self::OwnedCodex,
        }
    }
}

impl From<NativeRoute> for DeliveryNativeRoute {
    fn from(value: NativeRoute) -> Self {
        match value {
            NativeRoute::SessionQueue => Self::SessionQueue,
            NativeRoute::SessionSocket => Self::SessionSocket,
            NativeRoute::OwnedCodex => Self::Owned,
        }
    }
}

#[derive(Deserialize, Serialize)]
enum NonSubmissionReason {
    #[serde(rename = "deadline_expired")]
    DeadlineExpired,
    #[serde(rename = "session_mismatch")]
    SessionMismatch,
    #[serde(rename = "rejected_before_input")]
    RejectedBeforeInput,
    #[serde(rename = "unavailable")]
    Unavailable,
    #[serde(rename = "notice_expired")]
    NoticeExpired,
}

impl From<DeliveryNonSubmissionReason> for NonSubmissionReason {
    fn from(value: DeliveryNonSubmissionReason) -> Self {
        match value {
            DeliveryNonSubmissionReason::DeadlineExpired => Self::DeadlineExpired,
            DeliveryNonSubmissionReason::SessionMismatch => Self::SessionMismatch,
            DeliveryNonSubmissionReason::RejectedBeforeInput => Self::RejectedBeforeInput,
            DeliveryNonSubmissionReason::Unavailable => Self::Unavailable,
            DeliveryNonSubmissionReason::NoticeExpired => Self::NoticeExpired,
        }
    }
}

impl From<NonSubmissionReason> for DeliveryNonSubmissionReason {
    fn from(value: NonSubmissionReason) -> Self {
        match value {
            NonSubmissionReason::DeadlineExpired => Self::DeadlineExpired,
            NonSubmissionReason::SessionMismatch => Self::SessionMismatch,
            NonSubmissionReason::RejectedBeforeInput => Self::RejectedBeforeInput,
            NonSubmissionReason::Unavailable => Self::Unavailable,
            NonSubmissionReason::NoticeExpired => Self::NoticeExpired,
        }
    }
}

#[derive(Deserialize, Serialize)]
struct NonSubmission {
    route: NativeRoute,
    reason: NonSubmissionReason,
}

impl From<DeliveryNonSubmission> for NonSubmission {
    fn from(details: DeliveryNonSubmission) -> Self {
        Self {
            route: details.route.into(),
            reason: details.reason.into(),
        }
    }
}

impl From<NonSubmission> for DeliveryNonSubmission {
    fn from(details: NonSubmission) -> Self {
        Self {
            route: details.route.into(),
            reason: details.reason.into(),
        }
    }
}

#[derive(Deserialize, Serialize)]
enum Payload {
    #[serde(rename = "start")]
    RunStarted(Start),
    #[serde(rename = "run_ended")]
    RunEnded {},
    #[serde(rename = "run_started_with_communication")]
    RunStartedWithCommunication {
        start: Start,
        operator_id: String,
        communication_tag: Option<String>,
        source_run_id: Option<String>,
        initial_seats: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<azami_formation::TeamName>,
    },
    #[serde(rename = "team_renamed")]
    TeamRenamed {
        operator_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        previous: Option<azami_formation::TeamName>,
        name: azami_formation::TeamName,
        placement_event_id: Option<String>,
    },
    #[serde(rename = "message_recorded")]
    MessageRecorded { by: String },
    #[serde(rename = "run_roles_added")]
    RunRolesAdded {
        roles: Vec<String>,
        intent_digest: [u8; 32],
        actor_binding: Option<Binding>,
    },
    #[serde(rename = "seating_plan_applied")]
    SeatingPlanApplied { entries: usize },
    #[serde(rename = "member_seated_with_actor")]
    MemberSeatedWithActor {
        role: String,
        member: String,
        binding: Binding,
    },
    #[serde(rename = "member_unseated")]
    MemberUnseated { role: String, member: String },
    #[serde(rename = "member_transferred")]
    MemberTransferred {
        role: String,
        outgoing: String,
        successor: String,
        binding: Binding,
    },
    #[serde(rename = "assignment_handed_over_by_operator")]
    AssignmentHandedOverByOperator {
        assignment: String,
        successor: String,
    },
    #[serde(rename = "member_reseated")]
    MemberReseated {
        source: String,
        destination: String,
        member: String,
        binding: Binding,
    },
    #[serde(rename = "member_session_attached")]
    MemberSessionAttached {
        member: String,
        window_id: String,
        session_id: String,
    },
    #[serde(rename = "member_rebound")]
    MemberRebound {
        member: String,
        previous_placement: String,
        coordinator_placement: String,
        #[serde(rename = "binding")]
        destination: Binding,
        binding_revision: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        administrator_recovery: bool,
    },
    #[serde(rename = "seat_member")]
    MemberSeated { member: String, role: String },
    #[serde(rename = "issue_assignment")]
    AssignmentIssued { by: String, assignment: Work },
    #[serde(rename = "handover_assignment")]
    AssignmentHandedOver {
        by: String,
        assignment: String,
        successor: String,
    },
    #[serde(rename = "acknowledge_assignment")]
    AssignmentAcknowledged { by: String, assignment: String },
    #[serde(rename = "record_report")]
    // A newtype preserves the legacy object and sequence forms in a JSON Value.
    AssignmentReported(AssignmentReport),
    #[serde(rename = "delivery_registered")]
    DeliveryRegistered {
        delivery_id: String,
        assignment_id: String,
        destination: Binding,
    },
    #[serde(rename = "delivery_session_bound")]
    DeliverySessionBound {
        delivery_id: String,
        evidence: HookEvidence,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        native_session_id: Option<String>,
    },
    #[serde(rename = "delivery_offer_reserved")]
    DeliveryOfferReserved {
        delivery: String,
        generation: String,
    },
    #[serde(rename = "delivery_fenced_offer_reserved")]
    DeliveryFencedOfferReserved {
        delivery: String,
        generation: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        previous_generation: Option<String>,
    },
    #[serde(rename = "delivery_deferred")]
    DeliveryDeferred {
        delivery: String,
        generation: Option<String>,
        reason: DeferralReason,
    },
    #[serde(rename = "delivery_input_admitted")]
    DeliveryInputAdmitted {
        delivery_id: String,
        generation: String,
        expected_session_id: String,
        bind_event_id: String,
        abandon_after_ms: i64,
    },
    #[serde(rename = "delivery_input_not_sent")]
    DeliveryInputNotSent {
        delivery_id: String,
        generation: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        admission_event_id: Option<String>,
        details: NonSubmission,
    },
    #[serde(rename = "delivery_input_abandoned")]
    DeliveryInputAbandoned { delivery_id: String, reason: String },
    #[serde(rename = "delivery_receipt_recorded")]
    DeliveryReceiptRecorded {
        delivery_id: String,
        stage: ReceiptStage,
        source: ReceiptSource,
        hook_evidence: Option<HookEvidence>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        owned_evidence: Option<OwnedEvidence>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        after_run_end: bool,
    },
    #[serde(rename = "assignment_canceled")]
    AssignmentCanceled { assignment: String, reason: String },
    #[serde(rename = "close_assignment")]
    AssignmentClosed { by: String, assignment: String },
}

#[derive(Deserialize, Serialize)]
pub(super) struct Binding {
    node_id: String,
    pane_id: String,
    session_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    window_id: Option<String>,
}

impl From<&SeatBinding> for Binding {
    fn from(binding: &SeatBinding) -> Self {
        Self {
            node_id: binding.node_id.clone(),
            pane_id: binding.pane_id.clone(),
            session_id: binding.session_id.clone(),
            window_id: binding.window_id.clone(),
        }
    }
}

impl From<Binding> for SeatBinding {
    fn from(binding: Binding) -> Self {
        Self {
            node_id: binding.node_id,
            pane_id: binding.pane_id,
            session_id: binding.session_id,
            window_id: binding.window_id,
        }
    }
}

#[derive(Deserialize, Serialize)]
struct Start {
    definition: Definition,
    definition_digest: String,
    azami_version: String,
    policy_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    enrolled_create: Option<EnrolledCreateV1>,
}

#[derive(Deserialize, Serialize)]
struct EnrolledCreateV1 {
    node_id: String,
    pane_id: String,
    intent_digest: [u8; 32],
}

impl From<&azami_formation::EnrolledCreate> for EnrolledCreateV1 {
    fn from(create: &azami_formation::EnrolledCreate) -> Self {
        Self {
            node_id: create.node_id.clone(),
            pane_id: create.pane_id.clone(),
            intent_digest: create.intent_digest,
        }
    }
}

impl From<EnrolledCreateV1> for azami_formation::EnrolledCreate {
    fn from(create: EnrolledCreateV1) -> Self {
        Self {
            node_id: create.node_id,
            pane_id: create.pane_id,
            intent_digest: create.intent_digest,
        }
    }
}

#[derive(Deserialize, Serialize)]
struct Definition {
    id: String,
    coordinator: String,
    roles: Vec<Seat>,
    assignment_defaults: Defaults,
}

#[derive(Deserialize, Serialize)]
struct Seat {
    id: String,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
struct Defaults {
    touching: Vec<String>,
    acceptance: Vec<String>,
}

#[derive(Deserialize, Serialize)]
struct Work {
    id: String,
    member: String,
    summary: String,
    touching: Vec<String>,
    acceptance: Vec<String>,
}

#[derive(Deserialize, Serialize)]
struct AssignmentReport {
    assignment: String,
    report: RecordedReport,
}

#[derive(Deserialize, Serialize)]
struct RecordedReport {
    id: String,
    kind: Kind,
    by: String,
}

#[derive(Deserialize, Serialize)]
enum Kind {
    #[serde(rename = "progress")]
    Progress,
    #[serde(rename = "result")]
    Result,
}

impl From<&RunStart> for Start {
    fn from(start: &RunStart) -> Self {
        Start {
            definition: Definition {
                id: start.definition.id.0.clone(),
                coordinator: start.definition.coordinator.0.clone(),
                roles: start
                    .definition
                    .roles
                    .iter()
                    .map(|role| Seat {
                        id: role.id.0.clone(),
                    })
                    .collect(),
                assignment_defaults: Defaults {
                    touching: start.definition.task_defaults.touching.clone(),
                    acceptance: start.definition.task_defaults.acceptance.clone(),
                },
            },
            definition_digest: start.definition_digest.clone(),
            azami_version: start.azami_version.clone(),
            policy_version: start.policy_version.clone(),

            enrolled_create: start.enrolled_create.as_ref().map(Into::into),
        }
    }
}

impl From<Start> for RunStart {
    fn from(start: Start) -> Self {
        RunStart {
            definition: FormationDefinition {
                id: FormationId(start.definition.id),
                coordinator: RoleId(start.definition.coordinator),
                roles: start
                    .definition
                    .roles
                    .into_iter()
                    .map(|seat| Role {
                        id: RoleId(seat.id),
                    })
                    .collect(),
                task_defaults: TaskDefaults {
                    touching: start.definition.assignment_defaults.touching,
                    acceptance: start.definition.assignment_defaults.acceptance,
                },
            },
            definition_digest: start.definition_digest,
            azami_version: start.azami_version,
            policy_version: start.policy_version,

            enrolled_create: start.enrolled_create.map(Into::into),
        }
    }
}

impl TryFrom<&RunTransition> for Payload {
    type Error = serde_json::Error;

    fn try_from(transition: &RunTransition) -> Result<Self, Self::Error> {
        Ok(match transition {
            RunTransition::RecordMessage { by } => Self::MessageRecorded { by: by.0.clone() },
            RunTransition::RegisterCancellationNotice { .. }
            | RunTransition::RecordOperatorMessage { .. }
            | RunTransition::RegisterMessageNotice { .. }
            | RunTransition::RetryMessageNotice { .. }
            | RunTransition::RegisterDeliverySuccessor { .. }
            | RunTransition::RebindMessageNotice { .. }
            | RunTransition::RegisterReboundDelivery { .. }
            | RunTransition::RecordDeliveryRecovery { .. } => {
                return Err(serde::ser::Error::custom(
                    "Recovery requires its dedicated codec",
                ));
            }
            RunTransition::Start(start) => Self::RunStarted(Start::from(start.as_ref())),
            RunTransition::StartWithSeating {
                start,
                operator_id,
                communication_tag,
                source_run,
                seats,
                name,
            } => Self::RunStartedWithCommunication {
                start: Start::from(start.as_ref()),
                operator_id: operator_id.clone(),
                communication_tag: communication_tag.clone(),
                source_run_id: source_run.as_ref().map(|id| id.0.clone()),
                initial_seats: *seats,
                name: name.clone(),
            },
            RunTransition::TeamRenamed {
                operator_id,
                previous,
                name,
                placement_event_id,
            } => Self::TeamRenamed {
                operator_id: operator_id.clone(),
                previous: previous.clone(),
                name: name.clone(),
                placement_event_id: placement_event_id.clone(),
            },
            RunTransition::RolesAdded {
                roles,
                intent_digest,
                actor_binding,
            } => Self::RunRolesAdded {
                roles: roles.iter().map(|id| id.0.clone()).collect(),
                intent_digest: *intent_digest,
                actor_binding: actor_binding.as_ref().map(Into::into),
            },
            RunTransition::SeatingPlanApplied { entries } => {
                Self::SeatingPlanApplied { entries: *entries }
            }
            RunTransition::ChangeSeat(change) => match change {
                SeatingChange::Add {
                    role,
                    member,
                    binding,
                } => Self::MemberSeatedWithActor {
                    role: role.0.clone(),
                    member: member.0.clone(),
                    binding: binding.into(),
                },
                SeatingChange::Vacate { role, member } => Self::MemberUnseated {
                    role: role.0.clone(),
                    member: member.0.clone(),
                },
                SeatingChange::Transfer {
                    role,
                    outgoing,
                    successor,
                    binding,
                    ..
                } => Self::MemberTransferred {
                    role: role.0.clone(),
                    outgoing: outgoing.0.clone(),
                    successor: successor.0.clone(),
                    binding: binding.into(),
                },
                SeatingChange::Reseat {
                    source,
                    destination,
                    member,
                    binding,
                } => Self::MemberReseated {
                    source: source.0.clone(),
                    destination: destination.0.clone(),
                    member: member.0.clone(),
                    binding: binding.into(),
                },
            },
            RunTransition::MemberSessionAttached {
                member,
                window_id,
                session_id,
            } => Self::MemberSessionAttached {
                member: member.0.clone(),
                window_id: window_id.clone(),
                session_id: session_id.clone(),
            },
            RunTransition::MemberRebound {
                member,
                previous_placement,
                coordinator_placement,
                destination,
                binding_revision,
                administrator_recovery,
            } => Self::MemberRebound {
                member: member.0.clone(),
                previous_placement: previous_placement.clone(),
                coordinator_placement: coordinator_placement.clone(),
                destination: destination.into(),
                binding_revision: binding_revision.clone(),
                administrator_recovery: *administrator_recovery,
            },
            RunTransition::SeatingHandover {
                task: assignment,
                successor,
                by,
            } => match by {
                Some(by) => Self::AssignmentHandedOver {
                    by: by.0.clone(),
                    assignment: assignment.0.clone(),
                    successor: successor.0.clone(),
                },
                None => Self::AssignmentHandedOverByOperator {
                    assignment: assignment.0.clone(),
                    successor: successor.0.clone(),
                },
            },
            RunTransition::End => Self::RunEnded {},
            RunTransition::SeatMember { member, role } => Self::MemberSeated {
                member: member.0.clone(),
                role: role.0.clone(),
            },
            RunTransition::IssueTask {
                by,
                task: assignment,
            } => Self::AssignmentIssued {
                by: by.0.clone(),
                assignment: Work {
                    id: assignment.id.0.clone(),
                    member: assignment.member.0.clone(),
                    summary: assignment.summary.clone(),
                    touching: assignment.touching.clone(),
                    acceptance: assignment.acceptance.clone(),
                },
            },
            RunTransition::HandoverTask {
                by,
                task: assignment,
                successor,
            } => Self::AssignmentHandedOver {
                by: by.0.clone(),
                assignment: assignment.0.clone(),
                successor: successor.0.clone(),
            },
            RunTransition::AcknowledgeTask {
                by,
                task: assignment,
            } => Self::AssignmentAcknowledged {
                by: by.0.clone(),
                assignment: assignment.0.clone(),
            },
            RunTransition::RecordReport {
                task: assignment,
                report,
            } => Self::AssignmentReported(AssignmentReport {
                assignment: assignment.0.clone(),
                report: RecordedReport {
                    id: report.id.0.clone(),
                    kind: match report.kind {
                        ReportKind::Progress => Kind::Progress,
                        ReportKind::Result => Kind::Result,
                    },
                    by: report.by.0.clone(),
                },
            }),
            RunTransition::RegisterDelivery {
                delivery,
                task: assignment,
                destination,
            } => Self::DeliveryRegistered {
                delivery_id: delivery.0.clone(),
                assignment_id: assignment.0.clone(),
                destination: destination.into(),
            },
            RunTransition::BindDeliverySession { delivery, evidence } => {
                let (digest, native_session_id) = match evidence {
                    DeliveryBindEvidence::NativeHook {
                        token_digest,
                        native_session_id,
                        ..
                    } => (*token_digest, native_session_id.clone()),
                    DeliveryBindEvidence::Owned {
                        revision_digest, ..
                    } => (*revision_digest, None),
                };
                Self::DeliverySessionBound {
                    delivery_id: delivery.0.clone(),
                    evidence: HookEvidence {
                        session_id: evidence.session_id().into(),
                        token_digest: digest,
                    },
                    native_session_id,
                }
            }
            RunTransition::ReserveDeliveryOffer {
                delivery,
                generation,
            } => Self::DeliveryOfferReserved {
                delivery: delivery.0.clone(),
                generation: generation.clone(),
            },
            RunTransition::ReserveFencedDeliveryOffer {
                delivery,
                generation,
                previous_generation,
            } => Self::DeliveryFencedOfferReserved {
                delivery: delivery.0.clone(),
                generation: generation.clone(),
                previous_generation: previous_generation.clone(),
            },
            RunTransition::DeferDelivery {
                delivery,
                generation,
                reason,
            } => Self::DeliveryDeferred {
                delivery: delivery.0.clone(),
                generation: generation.clone(),
                reason: (*reason).try_into()?,
            },
            RunTransition::AdmitDeliveryInput {
                delivery,
                admission,
            } => Self::DeliveryInputAdmitted {
                delivery_id: delivery.0.clone(),
                generation: admission.generation.clone(),
                expected_session_id: admission.expected_session_id.clone(),
                bind_event_id: admission.bind_event_id.clone(),
                abandon_after_ms: admission.abandon_after_ms,
            },
            RunTransition::ConfirmDeliveryNoInput {
                delivery,
                generation,
                admission_event_id,
                details,
            } => Self::DeliveryInputNotSent {
                delivery_id: delivery.0.clone(),
                generation: generation.clone(),
                admission_event_id: admission_event_id.clone(),
                details: (*details).into(),
            },
            RunTransition::AbandonDeliveryInput {
                delivery, reason, ..
            } => Self::DeliveryInputAbandoned {
                delivery_id: delivery.0.clone(),
                reason: reason.clone(),
            },
            RunTransition::RecordDeliveryReceipt {
                delivery,
                receipt,
                hook_evidence,
                owned_evidence,
            } => Self::DeliveryReceiptRecorded {
                delivery_id: delivery.0.clone(),
                stage: match receipt.stage {
                    DeliveryReceiptStage::Received => ReceiptStage::Received,
                    DeliveryReceiptStage::TurnStarted => ReceiptStage::TurnStarted,
                },
                source: match receipt.source {
                    DeliveryReceiptSource::Worker => ReceiptSource::Worker,
                    DeliveryReceiptSource::AgentHook => ReceiptSource::AgentHook,
                    DeliveryReceiptSource::OwnedProvider => ReceiptSource::OwnedProvider,
                },
                hook_evidence: hook_evidence.as_ref().map(HookEvidence::from),
                owned_evidence: owned_evidence.as_ref().map(OwnedEvidence::from),
                after_run_end: receipt.after_run_end,
            },
            RunTransition::CancelTask {
                task: assignment,
                reason,
            } => Self::AssignmentCanceled {
                assignment: assignment.0.clone(),
                reason: reason.clone(),
            },
            RunTransition::CloseTask {
                by,
                task: assignment,
            } => Self::AssignmentClosed {
                by: by.0.clone(),
                assignment: assignment.0.clone(),
            },
        })
    }
}

impl Payload {
    fn into_transition(
        self,
        event_id: &str,
        occurred_at: i64,
        source_at: Option<i64>,
        owned_bind: bool,
    ) -> RunTransition {
        use RunTransition::*;

        match self {
            Payload::MessageRecorded { by } => RecordMessage { by: MemberId(by) },
            Payload::RunStarted(start) => Start(Box::new(start.into())),
            Payload::RunStartedWithCommunication {
                start,
                operator_id,
                communication_tag,
                source_run_id,
                initial_seats,
                name,
            } => StartWithSeating {
                start: Box::new(start.into()),
                operator_id,
                communication_tag,
                source_run: source_run_id.map(RunId),
                seats: initial_seats,
                name,
            },
            Payload::TeamRenamed {
                operator_id,
                previous,
                name,
                placement_event_id,
            } => TeamRenamed {
                operator_id,
                previous,
                name,
                placement_event_id,
            },
            Payload::RunRolesAdded {
                roles,
                intent_digest,
                actor_binding,
            } => RolesAdded {
                roles: roles.into_iter().map(RoleId).collect(),
                intent_digest,
                actor_binding: actor_binding.map(Into::into),
            },
            Payload::SeatingPlanApplied { entries } => SeatingPlanApplied { entries },
            Payload::MemberSeatedWithActor {
                role,
                member,
                binding,
            } => ChangeSeat(SeatingChange::Add {
                role: RoleId(role),
                member: MemberId(member),
                binding: binding.into(),
            }),
            Payload::MemberUnseated { role, member } => ChangeSeat(SeatingChange::Vacate {
                role: RoleId(role),
                member: MemberId(member),
            }),
            Payload::MemberTransferred {
                role,
                outgoing,
                successor,
                binding,
            } => ChangeSeat(SeatingChange::Transfer {
                role: RoleId(role),
                outgoing: MemberId(outgoing),
                successor: MemberId(successor),
                binding: binding.into(),
                tasks: Vec::new(),
            }),
            Payload::MemberReseated {
                source,
                destination,
                member,
                binding,
            } => ChangeSeat(SeatingChange::Reseat {
                source: RoleId(source),
                destination: RoleId(destination),
                member: MemberId(member),
                binding: binding.into(),
            }),
            Payload::MemberSessionAttached {
                member,
                window_id,
                session_id,
            } => MemberSessionAttached {
                member: MemberId(member),
                window_id,
                session_id,
            },
            Payload::MemberRebound {
                member,
                previous_placement,
                coordinator_placement,
                destination,
                binding_revision,
                administrator_recovery,
            } => MemberRebound {
                member: MemberId(member),
                previous_placement,
                coordinator_placement,
                destination: destination.into(),
                binding_revision,
                administrator_recovery,
            },
            Payload::AssignmentHandedOverByOperator {
                assignment,
                successor,
            } => SeatingHandover {
                task: TaskId(assignment),
                successor: MemberId(successor),
                by: None,
            },
            Payload::RunEnded {} => End,
            Payload::MemberSeated { member, role } => SeatMember {
                member: MemberId(member),
                role: RoleId(role),
            },
            Payload::AssignmentIssued { by, assignment } => IssueTask {
                by: MemberId(by),
                task: Task {
                    id: TaskId(assignment.id),
                    member: MemberId(assignment.member),
                    summary: assignment.summary,
                    touching: assignment.touching,
                    acceptance: assignment.acceptance,
                },
            },
            Payload::AssignmentHandedOver {
                by,
                assignment,
                successor,
            } => HandoverTask {
                by: MemberId(by),
                task: TaskId(assignment),
                successor: MemberId(successor),
            },
            Payload::AssignmentAcknowledged { by, assignment } => AcknowledgeTask {
                by: MemberId(by),
                task: TaskId(assignment),
            },
            Payload::AssignmentReported(AssignmentReport { assignment, report }) => RecordReport {
                task: TaskId(assignment),
                report: Report {
                    id: ReportId(report.id),
                    kind: match report.kind {
                        Kind::Progress => ReportKind::Progress,
                        Kind::Result => ReportKind::Result,
                    },
                    by: MemberId(report.by),
                },
            },
            Payload::DeliveryRegistered {
                delivery_id,
                assignment_id,
                destination,
            } => RegisterDelivery {
                delivery: DeliveryId(delivery_id),
                task: TaskId(assignment_id),
                destination: destination.into(),
            },
            Payload::DeliverySessionBound {
                delivery_id,
                evidence,
                native_session_id,
            } => BindDeliverySession {
                delivery: DeliveryId(delivery_id),
                evidence: if owned_bind {
                    DeliveryBindEvidence::Owned {
                        session_id: evidence.session_id,
                        revision_digest: evidence.token_digest,
                    }
                } else {
                    DeliveryBindEvidence::native(evidence.into(), native_session_id)
                },
            },
            Payload::DeliveryOfferReserved {
                delivery,
                generation,
            } => ReserveDeliveryOffer {
                delivery: DeliveryId(delivery),
                generation,
            },
            Payload::DeliveryFencedOfferReserved {
                delivery,
                generation,
                previous_generation,
            } => ReserveFencedDeliveryOffer {
                delivery: DeliveryId(delivery),
                generation,
                previous_generation,
            },
            Payload::DeliveryDeferred {
                delivery,
                generation,
                reason,
            } => DeferDelivery {
                delivery: DeliveryId(delivery),
                generation,
                reason: reason.into(),
            },
            Payload::DeliveryInputAdmitted {
                delivery_id,
                generation,
                expected_session_id,
                bind_event_id,
                abandon_after_ms,
            } => AdmitDeliveryInput {
                delivery: DeliveryId(delivery_id),
                admission: DeliveryInputAdmission {
                    generation,
                    expected_session_id,
                    bind_event_id,
                    abandon_after_ms,
                },
            },
            Payload::DeliveryInputNotSent {
                delivery_id,
                generation,
                admission_event_id,
                details,
            } => ConfirmDeliveryNoInput {
                delivery: DeliveryId(delivery_id),
                generation,
                admission_event_id,
                details: details.into(),
            },
            Payload::DeliveryInputAbandoned {
                delivery_id,
                reason,
            } => AbandonDeliveryInput {
                delivery: DeliveryId(delivery_id),
                reason,
                checked_at_ms: occurred_at,
            },
            Payload::DeliveryReceiptRecorded {
                delivery_id,
                stage,
                source,
                hook_evidence,
                owned_evidence,
                after_run_end,
            } => RecordDeliveryReceipt {
                delivery: DeliveryId(delivery_id),
                receipt: DeliveryReceiptRecord {
                    event_id: event_id.to_owned(),
                    occurred_at,
                    source_at,
                    after_run_end,
                    stage: match stage {
                        ReceiptStage::Received => DeliveryReceiptStage::Received,
                        ReceiptStage::TurnStarted => DeliveryReceiptStage::TurnStarted,
                    },
                    source: match source {
                        ReceiptSource::Worker => DeliveryReceiptSource::Worker,
                        ReceiptSource::AgentHook => DeliveryReceiptSource::AgentHook,
                        ReceiptSource::OwnedProvider => DeliveryReceiptSource::OwnedProvider,
                    },
                },
                hook_evidence: hook_evidence.map(DeliveryHookEvidence::from),
                owned_evidence: owned_evidence.map(Into::into),
            },
            Payload::AssignmentCanceled { assignment, reason } => CancelTask {
                task: TaskId(assignment),
                reason,
            },
            Payload::AssignmentClosed { by, assignment } => CloseTask {
                by: MemberId(by),
                task: TaskId(assignment),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enrolled_create_preserves_v1_start_bytes() {
        let prefix = concat!(
            r#"{"run_started_with_communication":{"start":{"definition":{"id":"formation-1","coordinator":"lead","#,
            r#""roles":[{"id":"lead"}],"assignment_defaults":{"touching":[],"acceptance":[]}},"#,
            r#""definition_digest":"definition-digest","azami_version":"0.0.2","policy_version":"1""#,
        );
        let enrolled = concat!(
            r#","enrolled_create":{"node_id":"node-1","pane_id":"pane-2","intent_digest":"#,
            "[0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31]}",
        );
        let suffix = r#"},"operator_id":"operator-1","communication_tag":"ja","source_run_id":null,"initial_seats":1}}"#;
        for (create, stored) in [
            (None, ""),
            (
                Some(azami_formation::EnrolledCreate {
                    node_id: "node-1".into(),
                    pane_id: "pane-2".into(),
                    intent_digest: std::array::from_fn(|index| u8::try_from(index).unwrap()),
                }),
                enrolled,
            ),
        ] {
            let transition = RunTransition::StartWithSeating {
                start: Box::new(RunStart {
                    definition: FormationDefinition {
                        id: FormationId("formation-1".into()),
                        coordinator: RoleId("lead".into()),
                        roles: vec![Role {
                            id: RoleId("lead".into()),
                        }],
                        task_defaults: TaskDefaults::default(),
                    },
                    definition_digest: "definition-digest".into(),
                    azami_version: "0.0.2".into(),
                    policy_version: "1".into(),
                    enrolled_create: create,
                }),
                operator_id: "operator-1".into(),
                communication_tag: Some("ja".into()),
                source_run: None,
                seats: 1,
                name: None,
            };
            let json = format!("{prefix}{stored}{suffix}");
            assert_eq!(encode(&transition).unwrap(), json);
            assert_eq!(decode(&json).unwrap(), transition);
        }
    }

    #[test]
    fn delivery_deferral_preserves_v1_payloads() {
        use DeliveryDeferralReason::*;

        for (reason, stored) in [
            (WorkerUnavailable, "worker_unavailable"),
            (BindingChanged, "binding_changed"),
            (NoEligibleNativeRoute, "no_eligible_native_route"),
            (WorkerAtCapacity, "worker_at_capacity"),
            (ObservationUnavailable, "observation_unavailable"),
        ] {
            let json = format!(
                r#"{{"delivery_deferred":{{"delivery":"delivery-1","generation":null,"reason":"{stored}"}}}}"#
            );
            let transition = RunTransition::DeferDelivery {
                delivery: DeliveryId("delivery-1".into()),
                generation: None,
                reason,
            };
            assert_eq!(decode(&json).unwrap(), transition);
            assert_eq!(encode(&transition).unwrap(), json);
        }
        let oversized = RunTransition::DeferDelivery {
            delivery: DeliveryId("delivery-1".into()),
            generation: None,
            reason: PayloadTooLarge,
        };
        assert!(encode(&oversized).is_err());
        assert!(
            decode(
                r#"{"delivery_deferred":{"delivery":"delivery-1","generation":null,"reason":"payload_too_large"}}"#
            )
            .is_err()
        );
    }

    #[test]
    fn delivery_non_submission_preserves_v1_payloads() {
        use DeliveryNativeRoute::{SessionQueue, SessionSocket};
        use DeliveryNonSubmissionReason::*;

        for (route, reason, admission, json) in [
            (
                SessionQueue,
                DeadlineExpired,
                None,
                r#"{"delivery_input_not_sent":{"delivery_id":"delivery-1","generation":"g1","details":{"route":"session_queue","reason":"deadline_expired"}}}"#,
            ),
            (
                SessionSocket,
                SessionMismatch,
                Some("admission-1"),
                r#"{"delivery_input_not_sent":{"delivery_id":"delivery-1","generation":"g1","admission_event_id":"admission-1","details":{"route":"session_socket","reason":"session_mismatch"}}}"#,
            ),
            (
                SessionQueue,
                RejectedBeforeInput,
                Some("admission-1"),
                r#"{"delivery_input_not_sent":{"delivery_id":"delivery-1","generation":"g1","admission_event_id":"admission-1","details":{"route":"session_queue","reason":"rejected_before_input"}}}"#,
            ),
            (
                SessionSocket,
                Unavailable,
                None,
                r#"{"delivery_input_not_sent":{"delivery_id":"delivery-1","generation":"g1","details":{"route":"session_socket","reason":"unavailable"}}}"#,
            ),
        ] {
            let transition = RunTransition::ConfirmDeliveryNoInput {
                delivery: DeliveryId("delivery-1".into()),
                generation: "g1".into(),
                admission_event_id: admission.map(str::to_owned),
                details: DeliveryNonSubmission { route, reason },
            };
            assert_eq!(decode(json).unwrap(), transition);
            assert_eq!(encode(&transition).unwrap(), json);
        }
    }
}
