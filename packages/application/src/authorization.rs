//! Shared authorization for authenticated Formation operations.

use azami_formation::{
    FormationId, MemberId, RoleId, Run, RunId, SeatBinding, SeatingActor, TaskId,
};
use thiserror::Error;

/// An identity established by the server's credential verifier.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum RunPrincipal {
    #[cfg(any(test, feature = "test-fixtures"))]
    Operator { operator_id: String },
    #[cfg(any(test, feature = "test-fixtures"))]
    Worker,
    Member {
        run: RunId,
        member: MemberId,
        role: RoleId,
        binding: SeatBinding,
        placement_event: Option<String>,
    },
}

/// The operation for which the caller needs authority in an existing Run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunIntent<'a> {
    Status,
    ReadEndedTeamStatus,
    Inbox { recipient: &'a MemberId },
    CreateTask { assignee: &'a MemberId },
    Report { task: &'a TaskId },
    CloseTask,
    CancelTask,
    ReadReports { task: &'a TaskId },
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
    #[error("A follow-on Team must use the source Team's Formation")]
    SourceFormationMismatch,
}

/// The actor and owner to preserve when starting a Run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartAuthority {
    pub actor: SeatingActor,
    pub operator_id: String,
}

impl RunPrincipal {
    /// The existing Client credential identifies the single deployment Operator.
    #[cfg(any(test, feature = "test-fixtures"))]
    pub fn deployment_operator() -> Self {
        Self::Operator {
            operator_id: "operator".into(),
        }
    }

    /// The original placement proved by a legacy Member credential.
    pub fn placement_event(&self) -> Option<&str> {
        match self {
            Self::Member {
                placement_event, ..
            } => placement_event.as_deref(),
            #[cfg(any(test, feature = "test-fixtures"))]
            Self::Operator { .. } | Self::Worker => None,
        }
    }

    /// Reject credentials that cannot address this Run, even before loading it.
    ///
    /// # Errors
    /// Returns an error for Worker credentials and Member credentials scoped to another Run.
    pub fn check_run_scope(&self, run: &RunId) -> Result<(), RunAuthorizationError> {
        match self {
            #[cfg(any(test, feature = "test-fixtures"))]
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
            #[cfg(any(test, feature = "test-fixtures"))]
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
            RunIntent::ReadEndedTeamStatus => coordinator && run.is_ended(),
            RunIntent::Inbox { recipient } => {
                matches!(&actor, SeatingActor::Member { member, .. } if member == recipient)
            }
            RunIntent::CreateTask { assignee } => {
                coordinator
                    && run
                        .member_role(assignee)
                        .and_then(|role| run.occupant(role))
                        == Some(assignee)
            }
            RunIntent::Report { task } | RunIntent::ReadReports { task } => {
                run.task(task).is_some_and(|state| {
                    matches!(&actor, SeatingActor::Member { member, .. }
                        if &state.task().member == member)
                        || (matches!(intent, RunIntent::ReadReports { .. })
                            && (coordinator || matches!(&actor, SeatingActor::Operator { .. })))
                })
            }
            RunIntent::CloseTask => coordinator,
            RunIntent::Seat | RunIntent::End | RunIntent::CancelTask => {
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
                    | RunIntent::ReadEndedTeamStatus
                    | RunIntent::Inbox { .. }
                    | RunIntent::ReadReports { .. }
            ) {
                return Err(RunAuthorizationError::RunEnded);
            }
            // The final coordinator retains only the ended-Team status read.
            if matches!(actor, SeatingActor::Member { .. })
                && intent != RunIntent::ReadEndedTeamStatus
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
            if !matches!(self, Self::Member { .. }) {
                return Err(RunAuthorizationError::Denied);
            }
            let actor = self.authorize(run, RunIntent::Seat)?;
            if &run.start_facts().definition.id != formation {
                return Err(RunAuthorizationError::SourceFormationMismatch);
            }
            return Ok(StartAuthority {
                actor,
                operator_id: run
                    .operator_id()
                    .ok_or(RunAuthorizationError::Denied)?
                    .to_owned(),
            });
        }
        #[cfg(any(test, feature = "test-fixtures"))]
        if let Self::Operator { operator_id } = self
            && !operator_id.is_empty()
        {
            return Ok(StartAuthority {
                actor: SeatingActor::Operator {
                    operator_id: operator_id.clone(),
                },
                operator_id: operator_id.clone(),
            });
        }
        Err(RunAuthorizationError::Denied)
    }
}
