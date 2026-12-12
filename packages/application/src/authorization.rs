//! Shared authorization for authenticated Formation operations.

use azami_formation::{
    AssignmentId, FormationId, MemberId, RoleId, Run, RunId, SeatBinding, SeatingActor,
};
use thiserror::Error;

/// An identity established by the server's credential verifier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunPrincipal {
    Operator {
        operator_id: String,
    },
    Worker,
    Member {
        run: RunId,
        member: MemberId,
        role: RoleId,
        binding: SeatBinding,
    },
}

/// The operation for which the caller needs authority in an existing Run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunIntent<'a> {
    Status,
    ReadLateDeliveryReceipts,
    Inbox { recipient: &'a MemberId },
    Assign { assignee: &'a MemberId },
    Report { assignment: &'a AssignmentId },
    CloseAssignment,
    CancelAssignment,
    ReadReports { assignment: &'a AssignmentId },
    Seat,
    End,
}

/// The requested operation could not be authorized against the Run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum RunAuthorizationError {
    #[error("The authenticated caller is not authorized for this Run operation")]
    Denied,
    #[error("The Run has ended")]
    RunEnded,
}

/// The actor and owner to preserve when starting a Run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartAuthority {
    pub actor: SeatingActor,
    pub operator_id: String,
}

impl RunPrincipal {
    /// The existing Client credential identifies the single deployment Operator.
    pub fn deployment_operator() -> Self {
        Self::Operator {
            operator_id: "operator".into(),
        }
    }

    /// Reject credentials that cannot address this Run, even before loading it.
    ///
    /// # Errors
    /// Returns an error for Worker credentials and Member credentials scoped to another Run.
    pub fn check_run_scope(&self, run: &RunId) -> Result<(), RunAuthorizationError> {
        match self {
            Self::Operator { .. } => Ok(()),
            Self::Member { run: scope, .. } if scope == run => Ok(()),
            _ => Err(RunAuthorizationError::Denied),
        }
    }

    /// Derive authority from the authenticated identity and current Run projection.
    ///
    /// # Errors
    /// Returns an error if the scope, current seating, or requested operation is unauthorized.
    pub fn authorize(
        &self,
        run: &Run,
        intent: RunIntent<'_>,
    ) -> Result<SeatingActor, RunAuthorizationError> {
        self.check_run_scope(run.id())?;
        let actor = match self {
            Self::Operator { operator_id } if run.operator_id() == Some(operator_id.as_str()) => {
                SeatingActor::Operator {
                    operator_id: operator_id.clone(),
                }
            }
            Self::Member {
                member,
                role,
                binding,
                ..
            } if run.occupant(role) == Some(member)
                && run.seat_binding(member) == Some(binding) =>
            {
                SeatingActor::Member {
                    member: member.clone(),
                    role: role.clone(),
                    session_id: binding.session_id.clone(),
                }
            }
            _ => return Err(RunAuthorizationError::Denied),
        };
        let coordinator = matches!(
            &actor,
            SeatingActor::Member { role, .. } if role == &run.start_facts().definition.coordinator
        );
        let authorized = match intent {
            RunIntent::Status => true,
            RunIntent::ReadLateDeliveryReceipts => coordinator && run.has_late_delivery_receipts(),
            RunIntent::Inbox { recipient } => {
                matches!(&actor, SeatingActor::Member { member, .. } if member == recipient)
            }
            RunIntent::Assign { assignee } => {
                coordinator
                    && run
                        .member_role(assignee)
                        .and_then(|role| run.occupant(role))
                        == Some(assignee)
            }
            RunIntent::Report { assignment } | RunIntent::ReadReports { assignment } => {
                run.assignment(assignment).is_some_and(|state| {
                    matches!(&actor, SeatingActor::Member { member, .. }
                        if &state.assignment().member == member)
                        || (matches!(intent, RunIntent::ReadReports { .. })
                            && (coordinator || matches!(&actor, SeatingActor::Operator { .. })))
                })
            }
            RunIntent::CloseAssignment => coordinator,
            RunIntent::Seat | RunIntent::End | RunIntent::CancelAssignment => {
                coordinator || matches!(&actor, SeatingActor::Operator { .. })
            }
        };
        if !authorized {
            return Err(RunAuthorizationError::Denied);
        }
        if run.is_ended() {
            if !matches!(
                intent,
                RunIntent::Status
                    | RunIntent::ReadLateDeliveryReceipts
                    | RunIntent::Inbox { .. }
                    | RunIntent::ReadReports { .. }
            ) {
                return Err(RunAuthorizationError::RunEnded);
            }
            // Only the final coordinator can retrieve receipts through Run status.
            if matches!(actor, SeatingActor::Member { .. })
                && intent != RunIntent::ReadLateDeliveryReceipts
            {
                return Err(RunAuthorizationError::Denied);
            }
        }
        Ok(actor)
    }

    /// Derive the actor and owner for a first Run or a same-Formation follow-on.
    ///
    /// # Errors
    /// Returns an error if the caller lacks start authority or the source belongs
    /// to another Formation.
    pub fn authorize_start(
        &self,
        formation: &FormationId,
        source: Option<&Run>,
    ) -> Result<StartAuthority, RunAuthorizationError> {
        if let Some(run) = source {
            if !matches!(self, Self::Member { .. }) || &run.start_facts().definition.id != formation
            {
                return Err(RunAuthorizationError::Denied);
            }
            return Ok(StartAuthority {
                actor: self.authorize(run, RunIntent::Seat)?,
                operator_id: run
                    .operator_id()
                    .ok_or(RunAuthorizationError::Denied)?
                    .to_owned(),
            });
        }
        match self {
            Self::Operator { operator_id } if !operator_id.is_empty() => Ok(StartAuthority {
                actor: SeatingActor::Operator {
                    operator_id: operator_id.clone(),
                },
                operator_id: operator_id.clone(),
            }),
            _ => Err(RunAuthorizationError::Denied),
        }
    }
}
