//! Shared authorization for authenticated Formation operations.

use azami_formation::{
    FormationId, MemberId, RoleId, Run, RunId, SeatBinding, SeatingActor, TaskId,
};
use thiserror::Error;

/// A Member seat identity established by the server's credential verifier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunPrincipal {
    pub run: RunId,
    pub member: MemberId,
    pub role: RoleId,
    pub binding: SeatBinding,
    pub placement_event: Option<String>,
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

#[cfg(test)]
tokio::task_local! {
    static AUTHORIZATION_CHECKS: std::cell::Cell<usize>;
}

#[cfg(test)]
pub(crate) async fn count_authorizations<T>(
    operation: impl std::future::Future<Output = T>,
) -> (T, usize) {
    AUTHORIZATION_CHECKS
        .scope(std::cell::Cell::new(0), async {
            let result = operation.await;
            (result, AUTHORIZATION_CHECKS.with(std::cell::Cell::get))
        })
        .await
}

/// The actor and owner to preserve when starting a Run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartAuthority {
    pub actor: SeatingActor,
    pub operator_id: String,
}

impl RunPrincipal {
    /// The original placement proved by a Member credential.
    pub fn placement_event(&self) -> Option<&str> {
        self.placement_event.as_deref()
    }

    /// Reject credentials scoped to another Run before loading it.
    ///
    /// # Errors
    /// Returns an error for Member credentials scoped to another Run.
    pub fn check_run_scope(&self, run: &RunId) -> Result<(), RunAuthorizationError> {
        (&self.run == run)
            .then_some(())
            .ok_or(RunAuthorizationError::Denied)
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
        #[cfg(test)]
        let _ = AUTHORIZATION_CHECKS.try_with(|count| count.set(count.get() + 1));
        self.check_run_scope(run.id())?;
        if run.occupant(&self.role) != Some(&self.member)
            || run.seat_binding(&self.member) != Some(&self.binding)
        {
            return Err(RunAuthorizationError::Denied);
        }
        let actor = SeatingActor::Member {
            member: self.member.clone(),
            role: self.role.clone(),
            session_id: self.binding.session_id.clone(),
        };
        let coordinator = self.role == run.start_facts().definition.coordinator;
        let authorized = match intent {
            RunIntent::Status => true,
            RunIntent::ReadEndedTeamStatus => coordinator && run.is_ended(),
            RunIntent::Inbox { recipient } => &self.member == recipient,
            RunIntent::CreateTask { assignee } => {
                coordinator
                    && run
                        .member_role(assignee)
                        .and_then(|role| run.occupant(role))
                        == Some(assignee)
            }
            RunIntent::Report { task } | RunIntent::ReadReports { task } => {
                run.task(task).is_some_and(|state| {
                    state.task().member == self.member
                        || (matches!(intent, RunIntent::ReadReports { .. }) && coordinator)
                })
            }
            RunIntent::CloseTask | RunIntent::Seat | RunIntent::End | RunIntent::CancelTask => {
                coordinator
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
            if intent != RunIntent::ReadEndedTeamStatus {
                return Err(RunAuthorizationError::Denied);
            }
        }
        Ok(actor)
    }

    /// Derive the actor and owner for a same-Formation follow-on Run.
    ///
    /// # Errors
    /// Returns an error if the caller lacks start authority or the source belongs
    /// to another Formation.
    pub fn authorize_start(
        &self,
        formation: &FormationId,
        source: Option<&Run>,
    ) -> Result<StartAuthority, RunAuthorizationError> {
        let Some(run) = source else {
            return Err(RunAuthorizationError::Denied);
        };
        let actor = self.authorize(run, RunIntent::Seat)?;
        if &run.start_facts().definition.id != formation {
            return Err(RunAuthorizationError::SourceFormationMismatch);
        }
        Ok(StartAuthority {
            actor,
            operator_id: run
                .operator_id()
                .ok_or(RunAuthorizationError::Denied)?
                .to_owned(),
        })
    }
}
