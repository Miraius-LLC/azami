//! Authorization and ledger writes for Run commands.

use azami_formation::{
    DeliveryBindEvidence, DeliveryDeferralReason, DeliveryHookEvidence, DeliveryId,
    DeliveryNonSubmissionReport, DeliveryReceiptRecord, DeliveryReceiptSource,
    DeliveryReceiptStage, MemberId, Report, ReportId, ReportKind, Run, RunEvent, RunId,
    RunTransition, SeatBinding, SeatingActor, SeatingChange, Task, TaskId,
};
use azami_storage::{
    ClosureRecipient, LedgerActor, LedgerCommandResult, LedgerError, MemberWriteAdmission,
    NewLedgerEvent, TaskOfferChecks,
};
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
    #[error("No active Team has that name")]
    TeamNameNotFound,
    #[error("The target Member has no usable seat")]
    TargetNotSeated,
    #[error(transparent)]
    Ledger(#[from] LedgerError),
}

/// Identity and server time for a Worker write against an existing Delivery.
pub struct DeliveryCommand<'a> {
    pub command_id: &'a str,
    pub delivery: &'a DeliveryId,
    pub occurred_at: i64,
}

/// Proof of a completed pane handoff or a matching agent hook.
pub enum DeliveryReceiptEvidence {
    PaneHandoff,
    AgentHook(DeliveryHookEvidence),
    LateAgentHook(DeliveryHookEvidence),
    OwnedProvider(azami_formation::OwnedDeliveryEvidence),
}

#[derive(Debug, Error)]
pub enum DeliveryReceiptError {
    #[error("The command or Delivery ID is invalid.")]
    InvalidCommand,
    #[error("The Delivery is not available on this Worker Node.")]
    UnknownDelivery,
    #[error(transparent)]
    Ledger(#[from] LedgerError),
}

type WorkerCredential<'a> = (&'a str, &'a [u8; 32]);
type DeliveryWorker<'a> = (&'a str, Option<WorkerCredential<'a>>);

impl RunLifecycle {
    /// Use full commands if a Task Delivery's shorthand cannot be verified.
    pub async fn task_delivery_reference(
        &self,
        team: &RunId,
        task: &TaskId,
        member: &MemberId,
        destination: &SeatBinding,
    ) -> Option<azami_formation::ShortReference> {
        self.storage
            .task_delivery_reference(team, task, member, destination)
            .await
            .unwrap_or_default()
    }

    /// Persists hook correlation for an existing Delivery before handoff.
    ///
    /// # Errors
    /// Returns an error for a foreign Delivery, mismatched evidence, or a failed write.
    pub async fn bind_delivery_session(
        &self,
        node_id: &str,
        command: &DeliveryCommand<'_>,
        evidence: DeliveryHookEvidence,
        native_session_id: Option<String>,
    ) -> Result<String, DeliveryReceiptError> {
        self.bind_delivery_session_checked(node_id, command, evidence, native_session_id, || Ok(()))
            .await
    }

    /// Revalidates the original Worker generation before committing the write.
    ///
    /// # Errors
    /// Returns the ledger or connection check failure.
    pub async fn bind_delivery_session_checked(
        &self,
        node_id: &str,
        command: &DeliveryCommand<'_>,
        evidence: DeliveryHookEvidence,
        native_session_id: Option<String>,
        confirm_connection: impl FnOnce() -> Result<(), LedgerError> + Send,
    ) -> Result<String, DeliveryReceiptError> {
        self.bind_delivery_session_for_offer(
            node_id,
            command,
            evidence,
            native_session_id,
            None,
            confirm_connection,
        )
        .await
    }

    /// Correlates the hook with the reserved generation before allowing input.
    ///
    /// # Errors
    /// Returns the ledger or connection check failure.
    pub async fn bind_delivery_session_for_offer(
        &self,
        node_id: &str,
        command: &DeliveryCommand<'_>,
        evidence: DeliveryHookEvidence,
        native_session_id: Option<String>,
        generation: Option<&str>,
        confirm_connection: impl FnOnce() -> Result<(), LedgerError> + Send,
    ) -> Result<String, DeliveryReceiptError> {
        self.bind_delivery_session_with_credential(
            (node_id, None),
            command,
            DeliveryBindEvidence::native(evidence, native_session_id),
            false,
            generation,
            confirm_connection,
        )
        .await
    }

    /// Revalidates the supplied Worker credential in the ledger transaction.
    ///
    /// # Errors
    /// Returns a credential, delivery, connection, or ledger failure.
    pub async fn bind_delivery_session_with_credential(
        &self,
        (node_id, credential): DeliveryWorker<'_>,
        command: &DeliveryCommand<'_>,
        evidence: DeliveryBindEvidence,
        register_reference: bool,
        generation: Option<&str>,
        confirm_connection: impl FnOnce() -> Result<(), LedgerError> + Send,
    ) -> Result<String, DeliveryReceiptError> {
        self.write_delivery_command(
            (node_id, credential),
            command,
            (None, generation, false, register_reference),
            None,
            confirm_connection,
            |_| RunTransition::BindDeliverySession {
                delivery: command.delivery.clone(),
                evidence,
            },
        )
        .await
    }

    /// Records a receipt. A matching command retry returns the original Event ID.
    ///
    /// # Errors
    /// Returns an error for a foreign Delivery, mismatched evidence, or a failed write.
    pub async fn record_delivery_receipt(
        &self,
        node_id: &str,
        command: &DeliveryCommand<'_>,
        source_at: Option<i64>,
        evidence: DeliveryReceiptEvidence,
    ) -> Result<String, DeliveryReceiptError> {
        self.record_delivery_receipt_checked(node_id, command, source_at, evidence, || Ok(()))
            .await
    }

    /// Revalidates the original Worker generation before committing the write.
    ///
    /// # Errors
    /// Returns the ledger or connection check failure.
    pub async fn record_delivery_receipt_checked(
        &self,
        node_id: &str,
        command: &DeliveryCommand<'_>,
        source_at: Option<i64>,
        evidence: DeliveryReceiptEvidence,
        confirm_connection: impl FnOnce() -> Result<(), LedgerError> + Send,
    ) -> Result<String, DeliveryReceiptError> {
        self.record_delivery_receipt_with_credential(
            (node_id, None),
            command,
            source_at,
            evidence,
            None,
            confirm_connection,
        )
        .await
    }

    /// Revalidates the supplied Worker credential in the ledger transaction.
    ///
    /// # Errors
    /// Returns a credential, delivery, connection, or ledger failure.
    pub async fn record_delivery_receipt_with_credential(
        &self,
        (node_id, credential): DeliveryWorker<'_>,
        command: &DeliveryCommand<'_>,
        source_at: Option<i64>,
        evidence: DeliveryReceiptEvidence,
        check_route: Option<azami_storage::DeliveryRouteCheck<'_>>,
        confirm_connection: impl FnOnce() -> Result<(), LedgerError> + Send,
    ) -> Result<String, DeliveryReceiptError> {
        let require_input_admission = matches!(evidence, DeliveryReceiptEvidence::LateAgentHook(_));
        let (stage, source, hook_evidence, owned_evidence) = match evidence {
            DeliveryReceiptEvidence::PaneHandoff => (
                DeliveryReceiptStage::Received,
                DeliveryReceiptSource::Worker,
                None,
                None,
            ),
            DeliveryReceiptEvidence::AgentHook(hook)
            | DeliveryReceiptEvidence::LateAgentHook(hook) => (
                DeliveryReceiptStage::TurnStarted,
                DeliveryReceiptSource::AgentHook,
                Some(hook),
                None,
            ),
            DeliveryReceiptEvidence::OwnedProvider(proof) => (
                DeliveryReceiptStage::TurnStarted,
                DeliveryReceiptSource::OwnedProvider,
                None,
                Some(proof),
            ),
        };
        self.write_delivery_command(
            (node_id, credential),
            command,
            (source_at, None, require_input_admission, false),
            check_route,
            confirm_connection,
            |event_id| RunTransition::RecordDeliveryReceipt {
                delivery: command.delivery.clone(),
                receipt: DeliveryReceiptRecord {
                    event_id,
                    occurred_at: command.occurred_at,
                    source_at,
                    stage,
                    source,
                    after_run_end: false,
                },
                hook_evidence,
                owned_evidence,
            },
        )
        .await
    }

    /// Retains the outcome of a Delivery for which no input was sent.
    ///
    /// # Errors
    /// Returns an error for a foreign Delivery, a conflicting outcome, or a failed write.
    pub async fn defer_delivery(
        &self,
        node_id: &str,
        command: &DeliveryCommand<'_>,
        generation: &str,
        reason: DeliveryDeferralReason,
        non_submission: Option<DeliveryNonSubmissionReport<'_>>,
    ) -> Result<String, DeliveryReceiptError> {
        self.defer_delivery_checked(node_id, command, generation, reason, non_submission, || {
            Ok(())
        })
        .await
    }

    /// Revalidates the original Worker generation before committing the write.
    ///
    /// # Errors
    /// Returns the ledger or connection check failure.
    pub async fn defer_delivery_checked(
        &self,
        node_id: &str,
        command: &DeliveryCommand<'_>,
        generation: &str,
        reason: DeliveryDeferralReason,
        non_submission: Option<DeliveryNonSubmissionReport<'_>>,
        confirm_connection: impl FnOnce() -> Result<(), LedgerError> + Send,
    ) -> Result<String, DeliveryReceiptError> {
        self.defer_delivery_with_credential(
            (node_id, None),
            command,
            generation,
            reason,
            (non_submission, None),
            confirm_connection,
        )
        .await
        .map(|(event, _)| event)
    }

    /// Revalidates the supplied Worker credential in the ledger transaction.
    ///
    /// # Errors
    /// Returns a credential, delivery, connection, or ledger failure.
    pub async fn defer_delivery_with_credential(
        &self,
        (node_id, credential): DeliveryWorker<'_>,
        command: &DeliveryCommand<'_>,
        generation: &str,
        reason: DeliveryDeferralReason,
        (non_submission, check_route): (
            Option<DeliveryNonSubmissionReport<'_>>,
            Option<azami_storage::DeliveryRouteCheck<'_>>,
        ),
        confirm_connection: impl FnOnce() -> Result<(), LedgerError> + Send,
    ) -> Result<(String, Option<azami_formation::message::MessageEndpoint>), DeliveryReceiptError>
    {
        if command.command_id.trim().is_empty() || command.delivery.0.trim().is_empty() {
            return Err(DeliveryReceiptError::InvalidCommand);
        }
        self.storage
            .append_worker_deferral_with_credential(
                command.delivery,
                (node_id, generation),
                reason,
                command.occurred_at,
                (non_submission, credential, check_route),
                confirm_connection,
            )
            .await?
            .ok_or(DeliveryReceiptError::UnknownDelivery)
    }

    async fn write_delivery_command(
        &self,
        (node_id, credential): DeliveryWorker<'_>,
        command: &DeliveryCommand<'_>,
        (source_at, generation, require_input_admission, register_reference): (
            Option<i64>,
            Option<&str>,
            bool,
            bool,
        ),
        check_route: Option<azami_storage::DeliveryRouteCheck<'_>>,
        confirm_connection: impl FnOnce() -> Result<(), LedgerError> + Send,
        transition: impl FnOnce(String) -> RunTransition,
    ) -> Result<String, DeliveryReceiptError> {
        if command.command_id.trim().is_empty() || command.delivery.0.trim().is_empty() {
            return Err(DeliveryReceiptError::InvalidCommand);
        }
        let run = self
            .storage
            .delivery_run_for_node(command.delivery, node_id)
            .await?
            .ok_or(DeliveryReceiptError::UnknownDelivery)?;
        let event_id = format!("delivery-command:{}", command.command_id);
        let entry = NewLedgerEvent {
            event_id: event_id.clone(),
            occurred_at: command.occurred_at,
            source_at,
            actor: LedgerActor::default(),
            node_id: Some(node_id.to_owned()),
            command_id: Some(command.command_id.to_owned()),
            causation_id: Some(command.delivery.0.clone()),
            event: RunEvent {
                run,
                transition: transition(event_id.clone()),
            },
        };
        self.storage
            .append_worker_delivery_evidence_with_reference(
                &entry,
                generation,
                credential,
                require_input_admission,
                (register_reference, check_route),
                confirm_connection,
            )
            .await?;
        Ok(event_id)
    }

    /// Issues an Task under the shared Run policy.
    ///
    /// # Errors
    /// Returns a typed error if authorization, Run loading, or the ledger write fails.
    pub async fn create_task(
        &self,
        command: &RunCommand<'_>,
        principal: &RunPrincipal,
        task: Task,
    ) -> Result<LedgerCommandResult, RunCommandError> {
        let assignee = task.member.clone();
        self.write_member_command(
            command,
            principal,
            RunIntent::CreateTask {
                assignee: &assignee,
            },
            None,
            |by| RunTransition::IssueTask { by, task },
        )
        .await
        .map(|(result, _)| result)
    }

    /// Issues an Task with a Delivery to its current durable binding.
    ///
    /// # Errors
    /// Returns a typed error if authorization, Run loading, or either write fails.
    pub async fn create_task_with_delivery(
        &self,
        command: &RunCommand<'_>,
        principal: &RunPrincipal,
        task: Task,
        mut reserve: impl FnMut(&SeatBinding) -> Result<String, DeliveryDeferralReason> + Send,
    ) -> Result<LedgerCommandResult, RunCommandError> {
        self.create_task_with_fenced_delivery(command, principal, task, |destination, previous| {
            if previous.is_some() {
                return Err(DeliveryDeferralReason::WorkerUnavailable);
            }
            reserve(destination).map(|generation| (generation, false))
        })
        .await
    }

    /// Issues a Delivery with optional fenced recovery for a matching retry.
    ///
    /// # Errors
    /// Returns an authorization or ledger failure.
    pub async fn create_task_with_fenced_delivery(
        &self,
        command: &RunCommand<'_>,
        principal: &RunPrincipal,
        task: Task,
        reserve: impl FnMut(
            &SeatBinding,
            Option<&str>,
        ) -> Result<(String, bool), DeliveryDeferralReason>
        + Send,
    ) -> Result<LedgerCommandResult, RunCommandError> {
        self.create_task_with_fenced_delivery_ordered(
            command,
            principal,
            task,
            TaskOfferChecks::default(),
            reserve,
        )
        .await
    }

    /// Issue a fenced Task using the Worker's current publication order.
    pub async fn create_task_with_fenced_delivery_ordered(
        &self,
        command: &RunCommand<'_>,
        principal: &RunPrincipal,
        task: Task,
        checks: TaskOfferChecks<'_>,
        reserve: impl FnMut(
            &SeatBinding,
            Option<&str>,
        ) -> Result<(String, bool), DeliveryDeferralReason>
        + Send,
    ) -> Result<LedgerCommandResult, RunCommandError> {
        // Authorize the current coordinator independently of the supplied
        // assignee. The ledger compares retries before resolving the target.
        let actor = self
            .authorize_command(command, principal, RunIntent::Seat)
            .await?;
        let (SeatingActor::Member { member, .. }, RunPrincipal::Member { binding, .. }) =
            (&actor, principal)
        else {
            return Err(RunAuthorizationError::Denied.into());
        };
        let mut event = command.event(
            RunTransition::IssueTask {
                by: member.clone(),
                task,
            },
            &actor,
            Some(binding),
        );
        event.actor.expected_placement_event = principal.placement_event().map(str::to_owned);
        match self
            .storage
            .append_task_fenced_delivery_ordered(&event, binding, checks, reserve)
            .await
        {
            Err(LedgerError::DeliveryTransition(
                azami_formation::TransitionError::MemberNotSeated,
            )) => Err(RunCommandError::TargetNotSeated),
            result => Ok(result?),
        }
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
        task: &TaskId,
        id: ReportId,
        kind: ReportKind,
        body: &str,
    ) -> Result<LedgerCommandResult, RunCommandError> {
        self.report_with_notification(command, principal, task, id, kind, body)
            .await
            .map(|(result, _)| result)
    }

    /// Record a Member Report and return this attempt's notification registration.
    ///
    /// # Errors
    /// Returns the same failures as [Self::report_with_body].
    pub async fn report_with_notification(
        &self,
        command: &RunCommand<'_>,
        principal: &RunPrincipal,
        task: &TaskId,
        id: ReportId,
        kind: ReportKind,
        body: &str,
    ) -> Result<(LedgerCommandResult, Option<bool>), RunCommandError> {
        self.write_member_command(
            command,
            principal,
            RunIntent::Report { task },
            Some(body),
            |by| RunTransition::RecordReport {
                task: task.clone(),
                report: Report { id, kind, by },
            },
        )
        .await
    }

    /// Accepts a recorded result as the current coordinator.
    ///
    /// # Errors
    /// Returns a typed error if the coordinator is unauthorized, the Task
    /// cannot be closed, or the ledger write fails.
    pub async fn close_task(
        &self,
        command: &RunCommand<'_>,
        principal: &RunPrincipal,
        task: &TaskId,
        confirm_lease: impl Fn(&DeliveryId, i64, i64, i64) -> Result<(), LedgerError> + Sync,
    ) -> Result<LedgerCommandResult, RunCommandError> {
        self.close_task_with_entry(command, principal, task, confirm_lease, None)
            .await
    }

    /// Close a Task with optional prepared Member admission.
    /// # Errors
    /// Returns a typed authorization, Task state, or ledger failure.
    pub async fn close_task_with_entry(
        &self,
        command: &RunCommand<'_>,
        principal: &RunPrincipal,
        task: &TaskId,
        confirm_lease: impl Fn(&DeliveryId, i64, i64, i64) -> Result<(), LedgerError> + Sync,
        admission: Option<MemberWriteAdmission<'_>>,
    ) -> Result<LedgerCommandResult, RunCommandError> {
        let actor = self
            .authorize_command(command, principal, RunIntent::CloseTask)
            .await?;
        let (SeatingActor::Member { member, .. }, RunPrincipal::Member { binding, .. }) =
            (&actor, principal)
        else {
            return Err(RunAuthorizationError::Denied.into());
        };
        let mut entry = command.event(
            RunTransition::CloseTask {
                by: member.clone(),
                task: task.clone(),
            },
            &actor,
            Some(binding),
        );
        entry.actor.expected_placement_event = principal.placement_event().map(str::to_owned);
        Ok(self
            .storage
            .append_task_close_with_admission(&entry, binding, confirm_lease, admission)
            .await?)
    }

    /// Cancels open work as its Run Operator or current coordinator.
    ///
    /// # Errors
    /// Returns a typed failure for authorization, Task state, or a
    /// rejected write to the ledger.
    pub async fn cancel_task(
        &self,
        command: &RunCommand<'_>,
        principal: &RunPrincipal,
        task: TaskId,
        reason: String,
    ) -> Result<LedgerCommandResult, RunCommandError> {
        self.cancel_task_with_entry(command, principal, task, reason, None)
            .await
    }

    /// Cancel a Task with optional prepared Member admission.
    /// # Errors
    /// Returns a typed authorization, Task state, or ledger failure.
    pub async fn cancel_task_with_entry(
        &self,
        command: &RunCommand<'_>,
        principal: &RunPrincipal,
        task: TaskId,
        reason: String,
        admission: Option<MemberWriteAdmission<'_>>,
    ) -> Result<LedgerCommandResult, RunCommandError> {
        let actor = self
            .authorize_command(command, principal, RunIntent::CancelTask)
            .await?;
        let expected = match principal {
            RunPrincipal::Member { binding, .. } => Some(binding),
            _ => None,
        };
        let mut entry = command.event(RunTransition::CancelTask { task, reason }, &actor, expected);
        entry.actor.expected_placement_event = principal.placement_event().map(str::to_owned);
        Ok(self
            .storage
            .append_task_cancellation_with_admission(&entry, &actor, expected, admission)
            .await?)
    }

    /// Cancels a Task in the active Team named by its owning Operator.
    ///
    /// # Errors
    /// Rejects unowned names and applies the same Task checks as cancellation by ID.
    pub async fn cancel_named_task(
        &self,
        principal: &RunPrincipal,
        name: &azami_formation::TeamName,
        command_id: &str,
        occurred_at: i64,
        task: TaskId,
        reason: String,
    ) -> Result<LedgerCommandResult, RunCommandError> {
        let (run, _) = self
            .load_operator_named_team(principal, name)
            .await?
            .ok_or(RunCommandError::TeamNameNotFound)?;
        let actor = principal.authorize(&run, RunIntent::CancelTask)?;
        let command = RunCommand {
            run: run.id(),
            command_id,
            occurred_at,
        };
        let entry = command.event(RunTransition::CancelTask { task, reason }, &actor, None);
        Ok(self
            .storage
            .append_task_cancellation(&entry, &actor, None)
            .await?)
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
        intent_digest: Option<[u8; 32]>,
        binding_is_current: impl FnMut(&SeatBinding) -> bool + Send,
    ) -> Result<LedgerCommandResult, RunCommandError> {
        self.seat_with_admission(
            command,
            principal,
            revision,
            changes,
            intent_digest,
            azami_storage::SeatingAdmission::new(binding_is_current),
        )
        .await
    }

    /// Applies a plan with an additional final check for owned targets.
    ///
    /// # Errors
    /// Rejects incompatible, stale or unauthorized seating.
    pub async fn seat_with_admission(
        &self,
        command: &RunCommand<'_>,
        principal: &RunPrincipal,
        revision: &[usize],
        changes: &[SeatingChange],
        intent_digest: Option<[u8; 32]>,
        admission: azami_storage::SeatingAdmission<'_>,
    ) -> Result<LedgerCommandResult, RunCommandError> {
        let actor = if admission.member.is_some() {
            prepared_seating_actor(command, principal)?
        } else {
            self.authorize_command(command, principal, RunIntent::Seat)
                .await?
        };
        let event = if admission.member.is_some() {
            None
        } else {
            principal.placement_event()
        };
        Ok(self
            .apply_seating_plan_with_intent(
                &SeatingCommand {
                    run: command.run,
                    command_id: command.command_id,
                    occurred_at: command.occurred_at,
                    actor: &actor,
                },
                revision,
                changes,
                (intent_digest, event),
                admission,
            )
            .await?)
    }

    /// Adds new Roles and their initial seats as one command.
    ///
    /// # Errors
    /// Rejects unauthorized, incompatible, stale or invalid additions.
    #[expect(
        clippy::too_many_arguments,
        reason = "actor and target checks guard distinct boundaries"
    )]
    pub async fn add_roles(
        &self,
        command: &RunCommand<'_>,
        principal: &RunPrincipal,
        revision: &[usize],
        changes: &[SeatingChange],
        intent_digest: [u8; 32],
        admission: azami_storage::SeatingAdmission<'_>,
        confirm_actor: impl FnOnce() -> Result<(), LedgerError> + Send,
    ) -> Result<LedgerCommandResult, RunCommandError> {
        let roles = changes
            .iter()
            .map(|change| match change {
                SeatingChange::Add { role, .. } => Ok(role.clone()),
                _ => Err(LedgerError::InvalidCommand),
            })
            .collect::<Result<Vec<_>, _>>()?;
        let (actor, binding) = if admission.member.is_some() {
            let actor = prepared_seating_actor(command, principal)?;
            let RunPrincipal::Member { binding, .. } = principal else {
                return Err(RunAuthorizationError::Denied.into());
            };
            (actor, Some(binding))
        } else {
            self.role_add_actor(command.run, principal).await?
        };
        let header = RunTransition::RolesAdded {
            roles,
            intent_digest,
            actor_binding: binding.cloned(),
        };
        let events = std::iter::once(RunTransition::SeatingPlanApplied {
            entries: changes.len(),
        })
        .chain(changes.iter().cloned().map(RunTransition::ChangeSeat));
        let mut entries = azami_storage::seating_entries(
            &SeatingCommand {
                run: command.run,
                command_id: command.command_id,
                occurred_at: command.occurred_at,
                actor: &actor,
            },
            header,
            events,
        );
        if admission.member.is_none() {
            entries[0].actor.expected_placement_event =
                principal.placement_event().map(str::to_owned);
        }
        Ok(self
            .storage
            .append_role_add_with_notice(
                &entries,
                &actor,
                revision,
                admission,
                (confirm_actor, self.formation_notice.as_deref()),
            )
            .await?)
    }

    /// Looks up an addition using current authority and the recorded actor.
    ///
    /// # Errors
    /// Rejects unauthorized callers, conflicting intent or invalid history.
    pub async fn read_role_add_intent(
        &self,
        run: &RunId,
        command: &str,
        principal: &RunPrincipal,
        digest: [u8; 32],
        confirm_actor: impl FnOnce() -> Result<(), LedgerError> + Send,
    ) -> Result<Option<Run>, RunCommandError> {
        let (actor, binding) = self.role_add_actor(run, principal).await?;
        Ok(self
            .storage
            .read_role_add_intent(run, command, &actor, binding, digest, confirm_actor)
            .await?)
    }

    async fn role_add_actor<'a>(
        &self,
        run: &RunId,
        principal: &'a RunPrincipal,
    ) -> Result<(SeatingActor, Option<&'a SeatBinding>), RunCommandError> {
        let current = self
            .load_authorized_run(principal, run, RunIntent::Seat)
            .await?
            .ok_or(RunCommandError::MissingRun)?;
        let actor = principal.authorize(&current, RunIntent::Seat)?;
        let binding = match principal {
            RunPrincipal::Member { binding, .. } => Some(binding),
            _ => None,
        };
        Ok((actor, binding))
    }

    /// Looks up a seating result before resolving the current selection.
    /// # Errors
    /// Returns a typed authorization or ledger error, including an intent conflict.
    pub async fn read_seating_intent(
        &self,
        run: &RunId,
        command_id: &str,
        principal: &RunPrincipal,
        digest: [u8; 32],
    ) -> Result<Option<Run>, RunCommandError> {
        let actor = self
            .authorize_run_command(run, command_id, principal, RunIntent::Seat)
            .await?;
        Ok(self
            .storage
            .read_seating_intent(run, command_id, &actor, digest)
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
        self.end_with_entry(command, principal, None, None).await
    }

    /// Register the announcement before closing.
    ///
    /// # Errors
    /// Returns a typed failure from the existing Close authorization or writer checks.
    pub async fn register_end_notices(
        &self,
        command: &RunCommand<'_>,
        principal: &RunPrincipal,
        confirmed_seating_revision: Option<u64>,
        render: impl FnMut(&Run) -> Option<String> + Send,
        admission: Option<MemberWriteAdmission<'_>>,
    ) -> Result<Option<Vec<ClosureRecipient>>, RunCommandError> {
        let actor = self
            .authorize_command(command, principal, RunIntent::End)
            .await?;
        let expected = match principal {
            RunPrincipal::Member { binding, .. } => Some(binding),
            _ => None,
        };
        let mut entry = command.event(RunTransition::End, &actor, expected);
        entry.actor.expected_placement_event = principal.placement_event().map(str::to_owned);
        Ok(self
            .storage
            .register_run_end_notices(
                &entry,
                &actor,
                expected,
                confirmed_seating_revision,
                render,
                admission,
            )
            .await?)
    }

    /// Close a Team with optional prepared Member admission.
    ///
    /// # Errors
    /// Returns a typed authorization, Team state, or ledger failure.
    pub async fn end_with_entry(
        &self,
        command: &RunCommand<'_>,
        principal: &RunPrincipal,
        admission: Option<MemberWriteAdmission<'_>>,
        announced: Option<&[ClosureRecipient]>,
    ) -> Result<LedgerCommandResult, RunCommandError> {
        let actor = self
            .authorize_command(command, principal, RunIntent::End)
            .await?;
        let expected = match principal {
            RunPrincipal::Member { binding, .. } => Some(binding),
            _ => None,
        };
        let mut entry = command.event(RunTransition::End, &actor, expected);
        entry.actor.expected_placement_event = principal.placement_event().map(str::to_owned);
        Ok(self
            .storage
            .append_run_end_with_admission(&entry, &actor, expected, admission, announced)
            .await?)
    }

    /// Read lease timing after an authorized command identifies a blocking Delivery.
    pub async fn delivery_input_lease_times(
        &self,
        delivery: &DeliveryId,
    ) -> Result<Option<(i64, i64, i64)>, LedgerError> {
        self.storage.delivery_input_lease_times(delivery).await
    }

    /// Records an admitted Delivery as unknown for the current coordinator or owning Operator.
    ///
    /// # Errors
    /// Returns a typed error for an unauthorized caller or unresolved lease.
    pub async fn abandon_delivery_input(
        &self,
        command: &RunCommand<'_>,
        principal: &RunPrincipal,
        delivery: DeliveryId,
        reason: String,
        confirm_lease: impl Fn(&DeliveryId, i64, i64, i64) -> Result<(), LedgerError> + Sync,
    ) -> Result<DeliveryId, RunCommandError> {
        use sha2::{Digest as _, Sha256};

        let actor = self
            .authorize_command(command, principal, RunIntent::AbandonInput)
            .await?;
        let delivery = match azami_formation::ShortReference::parse(&delivery.0) {
            Some(reference) => self
                .storage
                .delivery_for_reference(&Sha256::digest(reference.to_string()).into())
                .await?
                .ok_or(LedgerError::DeliveryTransition(
                    azami_formation::TransitionError::UnknownDelivery,
                ))?,
            None => delivery,
        };
        let expected = match principal {
            RunPrincipal::Member { binding, .. } => Some(binding),
            _ => None,
        };
        let mut entry = command.event(
            RunTransition::AbandonDeliveryInput {
                delivery: delivery.clone(),
                reason,
                checked_at_ms: command.occurred_at,
            },
            &actor,
            expected,
        );
        entry.actor.expected_placement_event = principal.placement_event().map(str::to_owned);
        self.storage
            .append_delivery_input_abandonment(
                &entry,
                &actor,
                expected,
                |admitted, deadline, now| confirm_lease(&delivery, admitted, deadline, now),
            )
            .await?;
        Ok(delivery)
    }

    async fn write_member_command(
        &self,
        command: &RunCommand<'_>,
        principal: &RunPrincipal,
        intent: RunIntent<'_>,
        body: Option<&str>,
        transition: impl FnOnce(MemberId) -> RunTransition,
    ) -> Result<(LedgerCommandResult, Option<bool>), RunCommandError> {
        let actor = self.authorize_command(command, principal, intent).await?;
        let (SeatingActor::Member { member, .. }, RunPrincipal::Member { binding, .. }) =
            (&actor, principal)
        else {
            return Err(RunAuthorizationError::Denied.into());
        };

        let mut event = command.event(transition(member.clone()), &actor, Some(binding));
        event.actor.expected_placement_event = principal.placement_event().map(str::to_owned);
        let result = match body {
            Some(body) => {
                self.storage
                    .append_member_report_with_notification(&event, binding, body, None)
                    .await
            }
            None => self
                .storage
                .append_bound_member_command(&event, binding)
                .await
                .map(|result| (result, None)),
        };
        Ok(result?)
    }

    async fn authorize_command(
        &self,
        command: &RunCommand<'_>,
        principal: &RunPrincipal,
        intent: RunIntent<'_>,
    ) -> Result<SeatingActor, RunCommandError> {
        self.authorize_run_command(command.run, command.command_id, principal, intent)
            .await
    }

    async fn authorize_run_command(
        &self,
        run: &RunId,
        command_id: &str,
        principal: &RunPrincipal,
        intent: RunIntent<'_>,
    ) -> Result<SeatingActor, RunCommandError> {
        principal.check_run_scope(run)?;
        self.storage
            .with_run_history(run, |current, history| {
                // Closure always requires the current coordinator, even for a retry.
                if intent == RunIntent::CloseTask {
                    return Ok(principal.authorize(current, intent)?);
                }
                let Some(recorded) = history
                    .iter()
                    .find(|record| record.entry.command_id.as_deref() == Some(command_id))
                else {
                    return Ok(principal.authorize(current, intent)?);
                };

                // A seating plan can move its caller. After End, retry checks use
                // the last live state. The writer still compares the stored intent.
                let before = if matches!(intent, RunIntent::Seat)
                    && matches!(
                        recorded.entry.event.transition,
                        RunTransition::SeatingPlanApplied { .. }
                    ) {
                    Some(recorded.sequence)
                } else {
                    history.iter().find_map(|row| {
                        (row.entry.event.transition == RunTransition::End).then_some(row.sequence)
                    })
                };
                let intent = if intent == RunIntent::AbandonInput {
                    intent
                } else {
                    RunIntent::Status
                };
                if let Some(sequence) = before {
                    let events = history
                        .iter()
                        .take_while(|row| row.sequence < sequence)
                        .map(|row| row.entry.event.clone())
                        .collect::<Vec<_>>();
                    let previous = Run::replay(&events).map_err(LoadRunError::from)?;
                    return Ok(principal.authorize(&previous, intent)?);
                }
                Ok(principal.authorize(current, intent)?)
            })
            .await?
            .ok_or(RunCommandError::MissingRun)?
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
                expected_placement_event: None,
                member: Some(member.clone()),
                role: Some(role.clone()),
                session_id: Some(session_id.clone()),
            },
            SeatingActor::Operator { .. } | SeatingActor::EnrolledWorker { .. } => {
                LedgerActor::default()
            }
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

impl RunLifecycle {
    /// Issue a Task after authenticating the pinned actor in the writer transaction.
    ///
    /// # Errors
    /// Returns a scope, admission, intent, or ledger failure.
    pub async fn create_task_with_entry(
        &self,
        command: &RunCommand<'_>,
        principal: &RunPrincipal,
        task: Task,
        checks: TaskOfferChecks<'_>,
        reserve: impl FnMut(
            &SeatBinding,
            Option<&str>,
        ) -> Result<(String, bool), DeliveryDeferralReason>
        + Send,
        admission: MemberWriteAdmission<'_>,
    ) -> Result<LedgerCommandResult, RunCommandError> {
        let actor = prepared_seating_actor(command, principal)?;
        let SeatingActor::Member { member, .. } = &actor else {
            return Err(RunAuthorizationError::Denied.into());
        };
        let entry = command.event(
            RunTransition::IssueTask {
                by: member.clone(),
                task,
            },
            &actor,
            Some(admission.query.binding),
        );
        match self
            .storage
            .append_prepared_task_fenced_delivery(&entry, checks, reserve, admission)
            .await
        {
            Err(LedgerError::DeliveryTransition(
                azami_formation::TransitionError::MemberNotSeated,
            )) => Err(RunCommandError::TargetNotSeated),
            result => Ok(result?),
        }
    }

    /// Record a Report after validating the pinned actor under the same writer fence.
    ///
    /// # Errors
    /// Returns a scope, admission, intent, or ledger failure.
    pub async fn report_with_entry(
        &self,
        command: &RunCommand<'_>,
        principal: &RunPrincipal,
        task: &TaskId,
        report: Report,
        body: &str,
        admission: MemberWriteAdmission<'_>,
    ) -> Result<(LedgerCommandResult, Option<bool>), RunCommandError> {
        let actor = prepared_seating_actor(command, principal)?;
        let entry = command.event(
            RunTransition::RecordReport {
                task: task.clone(),
                report,
            },
            &actor,
            Some(admission.query.binding),
        );
        Ok(self
            .storage
            .append_member_report_with_notification(
                &entry,
                admission.query.binding,
                body,
                Some(admission),
            )
            .await?)
    }
}

fn prepared_seating_actor(
    command: &RunCommand<'_>,
    principal: &RunPrincipal,
) -> Result<SeatingActor, RunAuthorizationError> {
    principal.check_run_scope(command.run)?;
    match principal {
        RunPrincipal::Member {
            member,
            role,
            binding,
            ..
        } => Ok(SeatingActor::Member {
            member: member.clone(),
            role: role.clone(),
            session_id: binding.session_id.clone(),
        }),
        _ => Err(RunAuthorizationError::Denied),
    }
}
