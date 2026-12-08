//! The frozen JSON representation of a schema-version 1 ledger transition.
//!
//! The field order and names below are part of the stored format. Keep domain
//! conversions here so Rust type and field names can evolve independently.

use azami_formation::{
    Assignment, AssignmentDefaults, AssignmentId, FormationDefinition, FormationId, MemberId,
    Report, ReportId, ReportKind, Role, RoleId, RunId, RunStart, RunTransition, SeatBinding,
    SeatingChange,
};
use serde::{Deserialize, Serialize};

pub(super) fn encode(transition: &RunTransition) -> serde_json::Result<String> {
    serde_json::to_string(&Payload::from(transition))
}

pub(super) fn decode(json: &str) -> serde_json::Result<RunTransition> {
    serde_json::from_str::<Payload>(json).map(RunTransition::from)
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
    AssignmentReported {
        assignment: String,
        report: RecordedReport,
    },
    #[serde(rename = "close_assignment")]
    AssignmentClosed { by: String, assignment: String },
}

#[derive(Deserialize, Serialize)]
struct Binding {
    node_id: String,
    pane_id: String,
    session_id: String,
}

impl From<&SeatBinding> for Binding {
    fn from(binding: &SeatBinding) -> Self {
        Self {
            node_id: binding.node_id.clone(),
            pane_id: binding.pane_id.clone(),
            session_id: binding.session_id.clone(),
        }
    }
}

impl From<Binding> for SeatBinding {
    fn from(binding: Binding) -> Self {
        Self {
            node_id: binding.node_id,
            pane_id: binding.pane_id,
            session_id: binding.session_id,
        }
    }
}

#[derive(Deserialize, Serialize)]
struct Start {
    definition: Definition,
    definition_digest: String,
    azami_version: String,
    policy_version: String,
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
                    touching: start.definition.assignment_defaults.touching.clone(),
                    acceptance: start.definition.assignment_defaults.acceptance.clone(),
                },
            },
            definition_digest: start.definition_digest.clone(),
            azami_version: start.azami_version.clone(),
            policy_version: start.policy_version.clone(),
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
                assignment_defaults: AssignmentDefaults {
                    touching: start.definition.assignment_defaults.touching,
                    acceptance: start.definition.assignment_defaults.acceptance,
                },
            },
            definition_digest: start.definition_digest,
            azami_version: start.azami_version,
            policy_version: start.policy_version,
        }
    }
}

impl From<&RunTransition> for Payload {
    fn from(transition: &RunTransition) -> Self {
        match transition {
            RunTransition::Start(start) => Self::RunStarted(Start::from(start)),
            RunTransition::StartWithSeating {
                start,
                operator_id,
                communication_tag,
                source_run,
                seats,
            } => Self::RunStartedWithCommunication {
                start: Start::from(start),
                operator_id: operator_id.clone(),
                communication_tag: communication_tag.clone(),
                source_run_id: source_run.as_ref().map(|id| id.0.clone()),
                initial_seats: *seats,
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
            RunTransition::SeatingHandover {
                assignment,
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
            RunTransition::IssueAssignment { by, assignment } => Self::AssignmentIssued {
                by: by.0.clone(),
                assignment: Work {
                    id: assignment.id.0.clone(),
                    member: assignment.member.0.clone(),
                    summary: assignment.summary.clone(),
                    touching: assignment.touching.clone(),
                    acceptance: assignment.acceptance.clone(),
                },
            },
            RunTransition::HandoverAssignment {
                by,
                assignment,
                successor,
            } => Self::AssignmentHandedOver {
                by: by.0.clone(),
                assignment: assignment.0.clone(),
                successor: successor.0.clone(),
            },
            RunTransition::AcknowledgeAssignment { by, assignment } => {
                Self::AssignmentAcknowledged {
                    by: by.0.clone(),
                    assignment: assignment.0.clone(),
                }
            }
            RunTransition::RecordReport { assignment, report } => Self::AssignmentReported {
                assignment: assignment.0.clone(),
                report: RecordedReport {
                    id: report.id.0.clone(),
                    kind: match report.kind {
                        ReportKind::Progress => Kind::Progress,
                        ReportKind::Result => Kind::Result,
                    },
                    by: report.by.0.clone(),
                },
            },
            RunTransition::CloseAssignment { by, assignment } => Self::AssignmentClosed {
                by: by.0.clone(),
                assignment: assignment.0.clone(),
            },
        }
    }
}

impl From<Payload> for RunTransition {
    fn from(payload: Payload) -> Self {
        match payload {
            Payload::RunStarted(start) => Self::Start(start.into()),
            Payload::RunStartedWithCommunication {
                start,
                operator_id,
                communication_tag,
                source_run_id,
                initial_seats,
            } => Self::StartWithSeating {
                start: start.into(),
                operator_id,
                communication_tag,
                source_run: source_run_id.map(RunId),
                seats: initial_seats,
            },
            Payload::SeatingPlanApplied { entries } => Self::SeatingPlanApplied { entries },
            Payload::MemberSeatedWithActor {
                role,
                member,
                binding,
            } => Self::ChangeSeat(SeatingChange::Add {
                role: RoleId(role),
                member: MemberId(member),
                binding: binding.into(),
            }),
            Payload::MemberUnseated { role, member } => Self::ChangeSeat(SeatingChange::Vacate {
                role: RoleId(role),
                member: MemberId(member),
            }),
            Payload::MemberTransferred {
                role,
                outgoing,
                successor,
                binding,
            } => Self::ChangeSeat(SeatingChange::Transfer {
                role: RoleId(role),
                outgoing: MemberId(outgoing),
                successor: MemberId(successor),
                binding: binding.into(),
                assignments: Vec::new(),
            }),
            Payload::MemberReseated {
                source,
                destination,
                member,
                binding,
            } => Self::ChangeSeat(SeatingChange::Reseat {
                source: RoleId(source),
                destination: RoleId(destination),
                member: MemberId(member),
                binding: binding.into(),
            }),
            Payload::AssignmentHandedOverByOperator {
                assignment,
                successor,
            } => Self::SeatingHandover {
                assignment: AssignmentId(assignment),
                successor: MemberId(successor),
                by: None,
            },
            Payload::RunEnded {} => Self::End,
            Payload::MemberSeated { member, role } => Self::SeatMember {
                member: MemberId(member),
                role: RoleId(role),
            },
            Payload::AssignmentIssued { by, assignment } => Self::IssueAssignment {
                by: MemberId(by),
                assignment: Assignment {
                    id: AssignmentId(assignment.id),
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
            } => Self::HandoverAssignment {
                by: MemberId(by),
                assignment: AssignmentId(assignment),
                successor: MemberId(successor),
            },
            Payload::AssignmentAcknowledged { by, assignment } => Self::AcknowledgeAssignment {
                by: MemberId(by),
                assignment: AssignmentId(assignment),
            },
            Payload::AssignmentReported { assignment, report } => Self::RecordReport {
                assignment: AssignmentId(assignment),
                report: Report {
                    id: ReportId(report.id),
                    kind: match report.kind {
                        Kind::Progress => ReportKind::Progress,
                        Kind::Result => ReportKind::Result,
                    },
                    by: MemberId(report.by),
                },
            },
            Payload::AssignmentClosed { by, assignment } => Self::CloseAssignment {
                by: MemberId(by),
                assignment: AssignmentId(assignment),
            },
        }
    }
}
