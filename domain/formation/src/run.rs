use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{Assignment, AssignmentId, FormationDefinition, MemberId, RoleId};

/// Identifier of one execution of a Formation.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RunId(pub String);

/// The validated definition and version facts captured at Run start.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunStart {
    pub definition: FormationDefinition,
    pub definition_digest: String,
    pub azami_version: String,
    pub policy_version: String,
}

/// Identifier of a report within a Run.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ReportId(pub String);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReportKind {
    Progress,
    Result,
}

/// Report metadata retained independently of the report body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    pub id: ReportId,
    pub kind: ReportKind,
    pub by: MemberId,
}

/// The domain facts from a lifecycle Event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunEvent {
    pub run: RunId,
    pub transition: RunTransition,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunTransition {
    Start(RunStart),
    /// A new Member may take over an occupied Role.
    SeatMember {
        member: MemberId,
        role: RoleId,
    },
    IssueAssignment {
        by: MemberId,
        assignment: Assignment,
    },
    /// Transfers open work to the new occupant of the assignee's Role.
    HandoverAssignment {
        by: MemberId,
        assignment: AssignmentId,
        successor: MemberId,
    },
    AcknowledgeAssignment {
        by: MemberId,
        assignment: AssignmentId,
    },
    RecordReport {
        assignment: AssignmentId,
        report: Report,
    },
    /// Records the coordinator's acceptance of the result.
    CloseAssignment {
        by: MemberId,
        assignment: AssignmentId,
    },
}

impl RunTransition {
    /// The acting Member recorded by the transition, if it names one.
    pub fn acting_member(&self) -> Option<&MemberId> {
        match self {
            Self::IssueAssignment { by, .. }
            | Self::HandoverAssignment { by, .. }
            | Self::AcknowledgeAssignment { by, .. }
            | Self::CloseAssignment { by, .. } => Some(by),
            Self::RecordReport { report, .. } => Some(&report.by),
            Self::Start(_) | Self::SeatMember { .. } => None,
        }
    }
}

/// Current state and retained report metadata for one Assignment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssignmentState {
    assignment: Assignment,
    acknowledged: bool,
    closed: bool,
    reports: Vec<Report>,
}

impl AssignmentState {
    pub fn assignment(&self) -> &Assignment {
        &self.assignment
    }

    pub fn is_acknowledged(&self) -> bool {
        self.acknowledged
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    pub fn reports(&self) -> &[Report] {
        &self.reports
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum TransitionError {
    #[error("The event belongs to another Run.")]
    WrongRun,
    #[error("The Run has already started.")]
    AlreadyStarted,
    #[error(
        "The Formation definition needs a nonblank ID, distinct nonblank Role IDs, and a defined coordinator Role."
    )]
    InvalidFormation,
    #[error("The Role is not defined in the Formation.")]
    UnknownRole,
    #[error("The Member has already been seated in this Run.")]
    DuplicateMember,
    #[error("The target Member does not currently occupy a Role in this Run.")]
    MemberNotSeated,
    #[error("Only the current coordinator can perform this transition.")]
    CoordinatorRequired,
    #[error("The Assignment needs a summary and nonblank acceptance criteria.")]
    InvalidAssignment,
    #[error("The Assignment identifier already exists in this Run.")]
    DuplicateAssignment,
    #[error("The Assignment does not exist in this Run.")]
    UnknownAssignment,
    #[error("Only the currently seated assignee can perform this transition.")]
    AssigneeRequired,
    #[error("The successor must be the new occupant of the assigned Member's Role.")]
    SuccessorRequired,
    #[error("The Assignment has already been acknowledged.")]
    AlreadyAcknowledged,
    #[error("The Assignment is closed.")]
    AssignmentClosed,
    #[error("The report identifier already exists in this Run.")]
    DuplicateReport,
    #[error("The coordinator needs a result report before closing the Assignment.")]
    ResultRequired,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ReplayError {
    #[error("Run history must begin with a start event.")]
    MissingStart,
    #[error("Invalid Run event at index {index}: {source}")]
    InvalidEvent {
        index: usize,
        #[source]
        source: TransitionError,
    },
}

/// The current state derived from the ordered lifecycle Events of a Run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    id: RunId,
    start: RunStart,
    member_roles: HashMap<MemberId, RoleId>,
    occupants: HashMap<RoleId, MemberId>,
    assignments: HashMap<AssignmentId, AssignmentState>,
    report_ids: HashSet<ReportId>,
}

impl Run {
    pub fn start(id: RunId, start: RunStart) -> Result<Self, TransitionError> {
        if !start.definition.is_valid() {
            return Err(TransitionError::InvalidFormation);
        }

        Ok(Self {
            id,
            start,
            member_roles: HashMap::new(),
            occupants: HashMap::new(),
            assignments: HashMap::new(),
            report_ids: HashSet::new(),
        })
    }

    pub fn id(&self) -> &RunId {
        &self.id
    }

    pub fn start_facts(&self) -> &RunStart {
        &self.start
    }

    /// Returns the Member's recorded Role, including after a takeover.
    pub fn member_role(&self, member: &MemberId) -> Option<&RoleId> {
        self.member_roles.get(member)
    }

    /// Returns the Member currently seated in the Role.
    pub fn occupant(&self, role: &RoleId) -> Option<&MemberId> {
        self.occupants.get(role)
    }

    pub fn assignment(&self, assignment: &AssignmentId) -> Option<&AssignmentState> {
        self.assignments.get(assignment)
    }

    /// Reconstructs a Run from its Events in ledger order.
    ///
    /// An invalid history returns the first failing position as a zero-based
    /// index. An empty history or one without an initial start is rejected.
    pub fn replay(events: &[RunEvent]) -> Result<Self, ReplayError> {
        let Some((first, rest)) = events.split_first() else {
            return Err(ReplayError::MissingStart);
        };
        let RunTransition::Start(start) = &first.transition else {
            return Err(ReplayError::MissingStart);
        };
        let mut run = Self::start(first.run.clone(), start.clone())
            .map_err(|source| ReplayError::InvalidEvent { index: 0, source })?;
        for (index, event) in rest.iter().enumerate() {
            run.apply(event)
                .map_err(|source| ReplayError::InvalidEvent {
                    index: index + 1,
                    source,
                })?;
        }
        Ok(run)
    }

    /// Validates and applies an Event. Rejected Events leave the Run unchanged.
    pub fn apply(&mut self, event: &RunEvent) -> Result<(), TransitionError> {
        if event.run != self.id {
            return Err(TransitionError::WrongRun);
        }
        match &event.transition {
            RunTransition::Start(_) => Err(TransitionError::AlreadyStarted),
            RunTransition::SeatMember { member, role } => self.seat_member(member, role),
            RunTransition::IssueAssignment { by, assignment } => {
                self.issue_assignment(by, assignment)
            }
            RunTransition::HandoverAssignment {
                by,
                assignment,
                successor,
            } => self.handover_assignment(by, assignment, successor),
            RunTransition::AcknowledgeAssignment { by, assignment } => {
                self.require_assignee(assignment, by)?;
                let state = self.open_assignment_mut(assignment)?;
                if state.acknowledged {
                    return Err(TransitionError::AlreadyAcknowledged);
                }
                state.acknowledged = true;
                Ok(())
            }
            RunTransition::RecordReport { assignment, report } => {
                self.record_report(assignment, report)
            }
            RunTransition::CloseAssignment { by, assignment } => {
                self.require_coordinator(by)?;
                let state = self.open_assignment_mut(assignment)?;
                if !state
                    .reports
                    .iter()
                    .any(|report| report.kind == ReportKind::Result)
                {
                    return Err(TransitionError::ResultRequired);
                }
                state.closed = true;
                Ok(())
            }
        }
    }

    fn seat_member(&mut self, member: &MemberId, role: &RoleId) -> Result<(), TransitionError> {
        if !self
            .start
            .definition
            .roles
            .iter()
            .any(|candidate| candidate.id == *role)
        {
            return Err(TransitionError::UnknownRole);
        }
        if self.member_roles.contains_key(member) {
            return Err(TransitionError::DuplicateMember);
        }
        self.member_roles.insert(member.clone(), role.clone());
        self.occupants.insert(role.clone(), member.clone());
        Ok(())
    }

    fn issue_assignment(
        &mut self,
        by: &MemberId,
        assignment: &Assignment,
    ) -> Result<(), TransitionError> {
        self.require_coordinator(by)?;
        if !self.is_seated(&assignment.member) {
            return Err(TransitionError::MemberNotSeated);
        }
        if !assignment.is_well_formed() {
            return Err(TransitionError::InvalidAssignment);
        }
        if self.assignments.contains_key(&assignment.id) {
            return Err(TransitionError::DuplicateAssignment);
        }

        self.assignments.insert(
            assignment.id.clone(),
            AssignmentState {
                assignment: assignment.clone(),
                acknowledged: false,
                closed: false,
                reports: Vec::new(),
            },
        );
        Ok(())
    }

    fn handover_assignment(
        &mut self,
        by: &MemberId,
        assignment: &AssignmentId,
        successor: &MemberId,
    ) -> Result<(), TransitionError> {
        self.require_coordinator(by)?;
        let previous = &self.open_assignment(assignment)?.assignment.member;
        if previous == successor
            || self
                .member_role(previous)
                .and_then(|role| self.occupant(role))
                != Some(successor)
        {
            return Err(TransitionError::SuccessorRequired);
        }

        let state = self.open_assignment_mut(assignment)?;
        state.assignment.member = successor.clone();
        // The recorded acknowledgment belongs to the previous assignee.
        state.acknowledged = false;
        Ok(())
    }

    fn record_report(
        &mut self,
        assignment: &AssignmentId,
        report: &Report,
    ) -> Result<(), TransitionError> {
        self.require_assignee(assignment, &report.by)?;
        if self.report_ids.contains(&report.id) {
            return Err(TransitionError::DuplicateReport);
        }
        self.open_assignment_mut(assignment)?
            .reports
            .push(report.clone());
        self.report_ids.insert(report.id.clone());
        Ok(())
    }

    fn is_seated(&self, member: &MemberId) -> bool {
        self.member_role(member)
            .and_then(|role| self.occupant(role))
            == Some(member)
    }

    fn require_assignee(
        &self,
        assignment: &AssignmentId,
        by: &MemberId,
    ) -> Result<(), TransitionError> {
        if self.open_assignment(assignment)?.assignment.member != *by || !self.is_seated(by) {
            return Err(TransitionError::AssigneeRequired);
        }
        Ok(())
    }

    fn require_coordinator(&self, by: &MemberId) -> Result<(), TransitionError> {
        if self.occupant(&self.start.definition.coordinator) != Some(by) {
            return Err(TransitionError::CoordinatorRequired);
        }
        Ok(())
    }

    fn open_assignment(&self, id: &AssignmentId) -> Result<&AssignmentState, TransitionError> {
        self.assignment(id)
            .ok_or(TransitionError::UnknownAssignment)?
            .require_open()
    }

    fn open_assignment_mut(
        &mut self,
        id: &AssignmentId,
    ) -> Result<&mut AssignmentState, TransitionError> {
        let state = self
            .assignments
            .get_mut(id)
            .ok_or(TransitionError::UnknownAssignment)?;
        state.require_open()?;
        Ok(state)
    }
}

impl AssignmentState {
    fn require_open(&self) -> Result<&Self, TransitionError> {
        if self.closed {
            return Err(TransitionError::AssignmentClosed);
        }
        Ok(self)
    }
}
