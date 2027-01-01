//! Formation domain model.
//!
//! A Formation defines the Roles that organize a team. A Run is one execution
//! of that Formation, with Members seated in Roles. The coordinator gives
//! bounded Tasks to Members, receives their reports, and closes the work.
//! Persistence, transport, and terminal integration live in other crates.

mod definition;
pub mod message;
mod native_session;
mod run;
mod short_reference;
mod team_name;

pub use native_session::PlainClaudeSession;
pub use short_reference::ShortReference;

use serde::{Deserialize, Serialize};

pub use definition::{FormationDefinition, FormationParseError, Role, RoleId, TaskDefaults};
pub use run::EnrolledCreate;
pub use run::{
    CancellationNoticeSummary, DeliveryBindEvidence, DeliveryDeferralReason, DeliveryHookEvidence,
    DeliveryId, DeliveryInputAdmission, DeliveryInputBinding, DeliveryNativeRoute,
    DeliveryNonSubmission, DeliveryNonSubmissionReason, DeliveryNonSubmissionReport,
    DeliveryReceiptRecord, DeliveryReceiptSource, DeliveryReceiptStage, DeliveryRecoveryOutcome,
    DeliveryRecoveryProof, DeliveryRecoverySummary, DeliveryRoute, OwnedDeliveryEvidence,
    ReplayError, Report, ReportId, ReportKind, Run, RunEvent, RunId, RunStart, RunTransition,
    SeatBinding, SeatingActor, SeatingChange, SeatingError, SeatingPlanError, TaskDeliveryFailure,
    TaskState, TransitionError, WindowTaskOrder, WindowTaskProbe, WindowTaskProbeKind,
};
#[cfg(any(test, feature = "test-fixtures"))]
#[doc(hidden)]
pub use run::{
    begin_cancellation_summary_projection_count, count_cancellation_summary_projections,
    take_cancellation_summary_projection_count,
};
pub use team_name::{TeamName, TeamNameError};

/// Maximum UTF-8 byte length of a Report body.
pub const REPORT_BODY_LIMIT: usize = 64 * 1024;

/// Whether the tag can be recorded as a Team's communication language.
pub fn valid_communication_tag(tag: &str) -> bool {
    !tag.is_empty()
        && tag.len() <= 64
        && tag
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// Identifier of a formation.

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FormationId(pub String);

/// Identifier of a Member in a Run.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MemberId(pub String);

/// Split a Member selector into its text and whether only an exact ID may match.
#[must_use]
pub fn split_member_selector(selector: &str) -> (&str, bool) {
    selector
        .strip_prefix("id=")
        .map_or((selector, false), |id| (id, true))
}

/// Prefer an exact Member ID, then require a unique Role or short reference.
#[must_use]
pub fn select_member<'a, T>(
    selector: &str,
    seats: impl IntoIterator<Item = (&'a str, &'a str, T)>,
) -> Option<T> {
    let reference = ShortReference::parse(selector);
    let mut matches = 0;
    let mut candidate = None;
    for (member, role, value) in seats {
        if member == selector {
            return Some(value);
        }
        if role == selector
            || reference.is_some_and(|short| ShortReference::from_member_id(member) == Some(short))
        {
            matches += 1;
            candidate = Some(value);
        }
    }
    candidate.filter(|_| matches == 1)
}

/// Select one window by exact name or by an ID in the operation's scope.
pub fn unique_window<'a, T>(
    name: &str,
    windows: impl Iterator<Item = (T, Option<&'a str>, bool)>,
) -> Option<T> {
    let mut matching = windows.filter(|(_, label, id)| *label == Some(name) || *id);
    let (window, _, _) = matching.next()?;
    matching.next().is_none().then_some(window)
}

/// Whether a new Member ID would conflict with a built-in selector.
#[must_use]
pub fn is_reserved_member_id(value: &str) -> bool {
    value.eq_ignore_ascii_case("self") || value.eq_ignore_ascii_case("coordinator")
}

/// Identifier of a Task.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TaskId(pub String);

/// A bounded unit of work given to a Member.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    pub id: TaskId,
    pub member: MemberId,
    pub summary: String,
    /// Files the member may change. Empty means read-only work.
    pub touching: Vec<String>,
    /// Conditions the coordinator checks before closing the Task.
    pub acceptance: Vec<String>,
}

impl Task {
    /// A Task requires a summary and any supplied criterion must contain text.
    pub fn is_well_formed(&self) -> bool {
        !self.summary.trim().is_empty()
            && self
                .acceptance
                .iter()
                .all(|criterion| !criterion.trim().is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(acceptance: Vec<String>) -> Task {
        Task {
            id: TaskId("asg_1".into()),
            member: MemberId("member_a".into()),
            summary: "Write the README".into(),
            touching: vec!["README.md".into()],
            acceptance,
        }
    }

    #[test]
    fn task_allows_omitted_acceptance_but_rejects_blank_criteria() {
        assert!(task(vec![]).is_well_formed());
        assert!(!task(vec!["  ".into()]).is_well_formed());
        assert!(task(vec!["README renders".into()]).is_well_formed());
    }
}
