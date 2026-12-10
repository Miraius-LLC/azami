//! Formation domain model.
//!
//! A Formation defines the Roles that organize a team. A Run is one execution
//! of that Formation, with Members seated in Roles. The coordinator gives
//! bounded Assignments to Members, receives their reports, and closes the work.
//! Persistence, transport, and terminal integration live in other crates.

mod definition;
mod run;

use serde::{Deserialize, Serialize};

pub use definition::{AssignmentDefaults, FormationDefinition, FormationParseError, Role, RoleId};
pub use run::{
    AssignmentState, DeliveryDeferralReason, DeliveryHookEvidence, DeliveryId,
    DeliveryInputAdmission, DeliveryInputBinding, DeliveryNativeRoute, DeliveryNonSubmission,
    DeliveryNonSubmissionReason, DeliveryNonSubmissionReport, DeliveryReceiptRecord,
    DeliveryReceiptSource, DeliveryReceiptStage, ReplayError, Report, ReportId, ReportKind, Run,
    RunEvent, RunId, RunStart, RunTransition, SeatBinding, SeatingActor, SeatingChange,
    SeatingError, SeatingPlanError, TransitionError,
};

/// Identifier of a formation.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FormationId(pub String);

/// Identifier of a Member in a Run.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MemberId(pub String);

/// Identifier of an assignment.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AssignmentId(pub String);

/// A bounded unit of work given to a Member.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Assignment {
    pub id: AssignmentId,
    pub member: MemberId,
    pub summary: String,
    /// Files the member may change. Empty means read-only work.
    pub touching: Vec<String>,
    /// Conditions the coordinator checks before closing the Assignment.
    pub acceptance: Vec<String>,
}

impl Assignment {
    /// An assignment must say what done means.
    pub fn is_well_formed(&self) -> bool {
        !self.summary.trim().is_empty()
            && !self.acceptance.is_empty()
            && self
                .acceptance
                .iter()
                .all(|criterion| !criterion.trim().is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assignment(acceptance: Vec<String>) -> Assignment {
        Assignment {
            id: AssignmentId("asg_1".into()),
            member: MemberId("member_a".into()),
            summary: "Write the README".into(),
            touching: vec!["README.md".into()],
            acceptance,
        }
    }

    #[test]
    fn assignment_without_acceptance_is_rejected() {
        assert!(!assignment(vec![]).is_well_formed());
        assert!(assignment(vec!["README renders".into()]).is_well_formed());
    }
}
