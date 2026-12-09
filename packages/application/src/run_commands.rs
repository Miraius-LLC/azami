//! Authorization and ledger writes for Run commands.

use azami_formation::{
    Assignment, AssignmentId, MemberId, Report, ReportId, ReportKind, Run, RunEvent, RunId,
    RunTransition, SeatBinding, SeatingActor, SeatingChange,
};
use azami_storage::{LedgerActor, LedgerCommandResult, LedgerError, NewLedgerEvent};
use thiserror::Error;

use crate::{
    LoadRunError, RunAuthorizationError, RunIntent, RunLifecycle, RunPrincipal, SeatingCommand,
};

/// The target and retry identity supplied by the command caller.
pub struct RunCommand<'a> {
    pub run: &'a RunId,
    /// The stable, deployment-wide ID reused on retries.
    pub command_id: &'a str,
    pub occurred_at: i64,
}

/// A Run command could not be authorized or committed.
#[derive(Debug, Error)]
pub enum RunCommandError {
    #[error(transparent)]
    Authorization(#[from] RunAuthorizationError),
    #[error(transparent)]
    Load(#[from] LoadRunError),
    #[error("The Run does not exist")]
    MissingRun,
    #[error(transparent)]
    Ledger(#[from] LedgerError),
}

impl RunLifecycle {
    /// Issues an Assignment under the shared Run policy.
    ///
    /// # Errors
    /// Returns a typed error if authorization, Run loading, or the ledger write fails.
    pub async fn assign(
        &self,
        command: &RunCommand<'_>,
        principal: &RunPrincipal,
        assignment: Assignment,
    ) -> Result<LedgerCommandResult, RunCommandError> {
        let assignee = assignment.member.clone();
        self.write_member_command(
            command,
            principal,
            RunIntent::Assign {
                assignee: &assignee,
            },
            None,
            |by| RunTransition::IssueAssignment { by, assignment },
        )
        .await
    }

    /// Records the authenticated assignee's report under the shared Run policy.
    ///
    /// # Errors
    /// Returns a typed error if authorization, Run loading, or the ledger write fails.
    pub async fn report(
        &self,
        command: &RunCommand<'_>,
        principal: &RunPrincipal,
        assignment: &AssignmentId,
        id: ReportId,
        kind: ReportKind,
    ) -> Result<LedgerCommandResult, RunCommandError> {
        self.record_report(command, principal, assignment, id, kind, None)
            .await
    }

    /// Records a Member report with text stored under the ledger retention policy.
    ///
    /// # Errors
    /// Returns a typed error if the command is unauthorized, the body is invalid,
    /// or the ledger cannot commit it.
    pub async fn report_with_body(
        &self,
        command: &RunCommand<'_>,
        principal: &RunPrincipal,
        assignment: &AssignmentId,
        id: ReportId,
        kind: ReportKind,
        body: &str,
    ) -> Result<LedgerCommandResult, RunCommandError> {
        self.record_report(command, principal, assignment, id, kind, Some(body))
            .await
    }

    async fn record_report(
        &self,
        command: &RunCommand<'_>,
        principal: &RunPrincipal,
        assignment: &AssignmentId,
        id: ReportId,
        kind: ReportKind,
        body: Option<&str>,
    ) -> Result<LedgerCommandResult, RunCommandError> {
        self.write_member_command(
            command,
            principal,
            RunIntent::Report { assignment },
            body,
            |by| RunTransition::RecordReport {
                assignment: assignment.clone(),
                report: Report { id, kind, by },
            },
        )
        .await
    }

    /// Applies a confirmed seating plan under shared Run authorization.
    ///
    /// # Errors
    /// Returns a typed authorization, observation, or ledger error.
    pub async fn seat(
        &self,
        command: &RunCommand<'_>,
        principal: &RunPrincipal,
        revision: &[usize],
        changes: &[SeatingChange],
        binding_is_current: impl FnMut(&SeatBinding) -> bool + Send,
    ) -> Result<LedgerCommandResult, RunCommandError> {
        let actor = self
            .authorize_command(command, principal, RunIntent::Seat)
            .await?;
        Ok(self
            .apply_seating_plan(
                &SeatingCommand {
                    run: command.run,
                    command_id: command.command_id,
                    occurred_at: command.occurred_at,
                    actor: &actor,
                },
                revision,
                changes,
                binding_is_current,
            )
            .await?)
    }

    /// Ends a Run under the shared policy and the ledger's closure checks.
    ///
    /// # Errors
    /// Returns a typed error if authorization, Run loading, or the ledger write fails.
    pub async fn end(
        &self,
        command: &RunCommand<'_>,
        principal: &RunPrincipal,
    ) -> Result<LedgerCommandResult, RunCommandError> {
        let actor = self
            .authorize_command(command, principal, RunIntent::End)
            .await?;
        let expected = match principal {
            RunPrincipal::Member { binding, .. } => Some(binding),
            _ => None,
        };
        let entry = command.event(RunTransition::End, &actor, expected);
        Ok(self
            .storage
            .append_run_end(&entry, &actor, expected)
            .await?)
    }

    async fn write_member_command(
        &self,
        command: &RunCommand<'_>,
        principal: &RunPrincipal,
        intent: RunIntent<'_>,
        body: Option<&str>,
        transition: impl FnOnce(MemberId) -> RunTransition,
    ) -> Result<LedgerCommandResult, RunCommandError> {
        let actor = self.authorize_command(command, principal, intent).await?;
        let (SeatingActor::Member { member, .. }, RunPrincipal::Member { binding, .. }) =
            (&actor, principal)
        else {
            return Err(RunAuthorizationError::Denied.into());
        };

        let event = command.event(transition(member.clone()), &actor, Some(binding));
        let result = match body {
            Some(body) => {
                self.storage
                    .append_bound_member_report(&event, binding, body)
                    .await
            }
            None => {
                self.storage
                    .append_bound_member_command(&event, binding)
                    .await
            }
        };
        Ok(result?)
    }

    async fn authorize_command(
        &self,
        command: &RunCommand<'_>,
        principal: &RunPrincipal,
        intent: RunIntent<'_>,
    ) -> Result<SeatingActor, RunCommandError> {
        principal.check_run_scope(command.run)?;
        let mut history = self.storage.read_run_events(command.run).await?;
        if history.is_empty() {
            return Err(RunCommandError::MissingRun);
        }

        let recorded = history
            .iter()
            .position(|record| record.entry.command_id.as_deref() == Some(command.command_id));

        // A recorded seating plan can change its caller's own Role or binding.
        // Check the identity in the state preceding that plan. The ledger still
        // compares the stored actor and operation before returning its result.
        if let Some(index) = recorded.filter(|&index| {
            matches!(intent, RunIntent::Seat)
                && matches!(
                    history[index].entry.event.transition,
                    RunTransition::SeatingPlanApplied { .. }
                )
        }) {
            history.truncate(index);
        } else if recorded.is_some()
            && history
                .last()
                .is_some_and(|record| record.entry.event.transition == RunTransition::End)
        {
            history.pop();
        }

        let events: Vec<_> = history
            .into_iter()
            .map(|record| record.entry.event)
            .collect();
        let run = Run::replay(&events).map_err(LoadRunError::from)?;
        let intent = if recorded.is_some() {
            RunIntent::Status
        } else {
            intent
        };
        Ok(principal.authorize(&run, intent)?)
    }
}

impl RunCommand<'_> {
    fn event(
        &self,
        transition: RunTransition,
        actor: &SeatingActor,
        binding: Option<&SeatBinding>,
    ) -> NewLedgerEvent {
        let actor = match actor {
            SeatingActor::Member {
                member,
                role,
                session_id,
            } => LedgerActor {
                member: Some(member.clone()),
                role: Some(role.clone()),
                session_id: Some(session_id.clone()),
            },
            SeatingActor::Operator { .. } => LedgerActor::default(),
        };

        NewLedgerEvent {
            event_id: format!("run-command:{}", self.command_id),
            occurred_at: self.occurred_at,
            source_at: None,
            actor,
            node_id: binding.map(|seat| seat.node_id.clone()),
            command_id: Some(self.command_id.to_owned()),
            causation_id: None,
            event: RunEvent {
                run: self.run.clone(),
                transition,
            },
        }
    }
}
