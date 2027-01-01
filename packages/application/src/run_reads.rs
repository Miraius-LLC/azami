//! Bounded projections of committed Run events.

use std::collections::HashMap;

use azami_formation::{
    DeliveryDeferralReason, DeliveryId, DeliveryNonSubmission, DeliveryReceiptRecord, MemberId,
    Report, RoleId, Run, RunId, RunTransition, SeatBinding, SeatingChange, TaskId,
};
use azami_storage::{
    HistoryEvents, LedgerError, LedgerEvent, MemberReadScope, StatusHistoryTarget,
};
use sha2::{Digest as _, Sha256};
use thiserror::Error;

use crate::{LoadRunError, RunIntent, RunLifecycle, RunPrincipal};

const TASK_LIST_PAGE_SIZE: usize = 50;
const REPORT_PAGE_SIZE: usize = 50;

enum TaskReportSelection {
    History { after: i64, page_size: usize },
    Latest,
}

/// One authorized open-Task wait snapshot and the proof for its returned position.
pub struct OpenTaskWaitSnapshot {
    pub has_open_tasks: bool,
    pub matched: Option<(TaskId, TaskReportEntry, i64)>,
    pub history_proof: Option<[u8; 32]>,
}

fn open_wait_history<'a>(
    events: impl Iterator<Item = &'a LedgerEvent>,
    sequence: i64,
    placement: &str,
    progress: bool,
) -> Option<[u8; 32]> {
    let mut hash = Sha256::new();
    hash.update(b"azami-open-task-wait-history-v2");
    hash.update([u8::from(progress)]);
    hash.update((placement.len() as u64).to_be_bytes());
    hash.update(placement.as_bytes());
    for row in events.take_while(|row| row.sequence <= sequence) {
        hash.update(row.sequence.to_be_bytes());
        hash.update(row.schema_version.to_be_bytes());
        hash.update(row.entry.occurred_at.to_be_bytes());
        hash.update((row.entry.event_id.len() as u64).to_be_bytes());
        hash.update(row.entry.event_id.as_bytes());
        if row.sequence == sequence
            && matches!(
                row.entry.event.transition,
                RunTransition::RecordReport { .. }
            )
        {
            return Some(hash.finalize().into());
        }
    }
    None
}

/// The current state of an authorized Run.
#[derive(Debug, PartialEq, Eq)]
pub struct RunStatus {
    pub window_notices: Vec<azami_storage::messages::WindowNoticeStatus>,
    pub member_overview: crate::MemberOverview,
    pub cancellation_notices: Vec<azami_formation::CancellationNoticeSummary>,
    pub delivery_recovery: Vec<azami_formation::DeliveryRecoverySummary>,
    pub run: RunId,
    pub team_name: Option<String>,
    pub communication_tag: Option<String>,
    pub close_ready: Option<bool>,
    pub closure_seating_revision: Option<u64>,
    pub close_unresolved_input: Option<String>,
    pub formation_id: String,
    pub ended: bool,
    pub seated_roles: usize,
    pub added_role_ids: Vec<String>,
    pub vacant_role_ids: Vec<String>,
    pub open_tasks: usize,
    pub canceled_tasks: usize,
    pub latest_task_cancellation: Option<TaskCancellation>,
    pub ledger_sequence: i64,
    pub pending_deliveries: usize,
    pub latest_pending_delivery: Option<DeliveryPendingNotice>,
    pub deferred_deliveries: usize,
    pub latest_delivery_deferral: Option<DeliveryDeferralNotice>,
    pub abandoned_deliveries: usize,
    pub latest_delivery_abandonment: Option<DeliveryAbandonmentNotice>,
    pub delivery_receipts: Vec<DeliveryReadReceipt>,
}

/// Persisted evidence with the Delivery it describes.
#[derive(Debug, PartialEq, Eq)]
pub struct DeliveryReadReceipt {
    pub delivery: DeliveryId,
    pub receipt: DeliveryReceiptRecord,
}

/// A reserved Delivery with no known handoff outcome.
#[derive(Debug, PartialEq, Eq)]
pub struct DeliveryPendingNotice {
    pub delivery: DeliveryId,
    pub task: TaskId,
}

/// A durable pre-input deferral for a pending Delivery.
#[derive(Debug, PartialEq, Eq)]
pub struct DeliveryDeferralNotice {
    pub delivery: DeliveryId,
    pub task: TaskId,
    pub reason: DeliveryDeferralReason,
    pub non_submission: Option<DeliveryNonSubmission>,
}

/// A durable record of an unknown input outcome.
#[derive(Debug, PartialEq, Eq)]
pub struct DeliveryAbandonmentNotice {
    pub delivery: DeliveryId,
    pub task: TaskId,
    pub detail: String,
    pub source: DeliveryAbandonmentSource,
}

/// Authority that explicitly recorded an unknown Delivery input outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeliveryAbandonmentSource {
    Unspecified,
    Operator,
    Coordinator,
}

/// The recorded lifecycle fact that placed work in a Member's inbox.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InboxKind {
    CancellationNotice,
    DeliveryRecovery,
    TaskIssued,
    TaskHandedOver,
    TaskCanceled,
    DeliveryDeferred,
    DeliveryPending,
    DeliveryAbandoned,
}

/// A recorded cancellation visible to the current reader.
#[derive(Debug, PartialEq, Eq)]
pub struct TaskCancellation {
    pub task: TaskId,
    pub reason: String,
}

/// A fact in a recipient's inbox, identified by its original ledger sequence.
#[derive(Debug, PartialEq, Eq)]
pub struct InboxEntry {
    pub cancellation_notices: Vec<azami_formation::CancellationNoticeSummary>,
    pub delivery_recovery: Vec<azami_formation::DeliveryRecoverySummary>,
    pub sequence: i64,
    pub task: TaskId,
    /// Current status and assignee when visible to the reader.
    pub task_details: Option<(&'static str, MemberId)>,
    pub kind: InboxKind,
    pub command_id: Option<String>,
    pub summary: String,
    pub touching: Vec<String>,
    pub acceptance: Vec<String>,
    pub delivery_deferral: Option<DeliveryDeferralNotice>,
    pub pending_delivery: Option<DeliveryPendingNotice>,
    pub delivery_abandonment: Option<DeliveryAbandonmentNotice>,
    pub task_cancellation: Option<TaskCancellation>,
    pub delivery_receipts: Vec<DeliveryReadReceipt>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct InboxPage {
    pub entries: Vec<InboxEntry>,
    pub next_after: Option<i64>,
    cursor_scope: String,
}

impl InboxPage {
    /// Return the exclusive continuation for a sequence in this seat's read.
    pub fn cursor_after(&self, sequence: i64) -> String {
        format!("v1:{}:{sequence}", self.cursor_scope)
    }

    /// Return a continuation only when this page has more entries.
    pub fn next_cursor(&self) -> Option<String> {
        self.next_after.map(|after| self.cursor_after(after))
    }
}

fn inbox_cursor_scope(
    id: &RunId,
    recipient: &MemberId,
    events: HistoryEvents<'_>,
    open_only: bool,
) -> String {
    let placement = events
        .iter()
        .rev()
        .find(|event| match &event.entry.event.transition {
            RunTransition::ChangeSeat(
                SeatingChange::Add { member, .. } | SeatingChange::Reseat { member, .. },
            )
            | RunTransition::SeatMember { member, .. }
            | RunTransition::MemberRebound { member, .. } => member == recipient,
            RunTransition::ChangeSeat(SeatingChange::Transfer { successor, .. }) => {
                successor == recipient
            }
            _ => false,
        });
    let mut hash = Sha256::new();
    for field in [&id.0, &recipient.0] {
        hash.update((field.len() as u64).to_le_bytes());
        hash.update(field.as_bytes());
    }
    // An authorized active recipient has a placement in this same snapshot.
    // The sequence is stable through unrelated writes and changes on reseating.
    hash.update(placement.map_or(0, |event| event.sequence).to_le_bytes());
    hash.update([u8::from(open_only)]);
    hex::encode(hash.finalize())
}

fn inbox_cursor_sequence(cursor: Option<&str>, scope: &str) -> Result<i64, ReadRunError> {
    let Some(cursor) = cursor else {
        return Ok(0);
    };
    let (version_scope, after) = cursor.rsplit_once(':').ok_or(ReadRunError::InvalidCursor)?;
    let supplied = version_scope
        .strip_prefix("v1:")
        .ok_or(ReadRunError::InvalidCursor)?;
    if supplied != scope || after.len() > 19 || !after.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(ReadRunError::InvalidCursor);
    }
    after
        .parse::<i64>()
        .ok()
        .filter(|sequence| *sequence > 0)
        .ok_or(ReadRunError::InvalidCursor)
}

/// A definitive rejection within a prepared wait batch.
#[derive(Debug, Error)]
pub enum WaitReportItemError {
    #[error("Task report read is not authorized")]
    Denied,
    #[error("Invalid report page position")]
    InvalidPosition,
}

/// A visible report and its available content.
#[derive(PartialEq, Eq)]
pub struct TaskReportEntry {
    pub sequence: i64,
    pub occurred_at: i64,
    pub report: Report,
    pub body: Option<String>,
}

fn report_entry(row: &LedgerEvent) -> Option<(&TaskId, TaskReportEntry)> {
    let RunTransition::RecordReport { task, report } = &row.entry.event.transition else {
        return None;
    };
    let entry = TaskReportEntry {
        sequence: row.sequence,
        occurred_at: row.entry.occurred_at,
        report: report.clone(),
        body: None,
    };
    Some((task, entry))
}

#[derive(PartialEq, Eq)]
pub struct TaskReportPage {
    pub entries: Vec<TaskReportEntry>,
    pub next_after: Option<i64>,
}

#[derive(Debug, Error)]
pub enum ReadRunError {
    #[error(transparent)]
    Load(#[from] LoadRunError),
    #[error("The Run was not found")]
    NotFound,
    #[error("No authorized active Team has that name")]
    TeamNameNotFound,
    #[error("The cursor is invalid for this read")]
    InvalidCursor,
}

impl RunLifecycle {
    /// Look up display names for seat bindings already authorized by a status read.
    ///
    /// # Errors
    /// Returns an error if registrations cannot be read.
    pub async fn worker_display_names(
        &self,
        nodes: &[String],
    ) -> Result<std::collections::HashMap<String, String>, azami_storage::WorkerRegistryError> {
        self.storage.worker_display_names(nodes).await
    }

    /// Authorize and read current status from a single ledger snapshot.
    ///
    /// # Errors
    /// Returns an error if the Run cannot be read or accessed by the principal.
    pub async fn read_status(
        &self,
        principal: &RunPrincipal,
        id: &RunId,
    ) -> Result<RunStatus, ReadRunError> {
        self.read_status_with_entry(principal, id, None).await
    }

    /// Read status with optional current shared-entry scope verification.
    ///
    /// # Errors
    /// Returns a ledger or authorization error.
    pub async fn read_status_with_entry(
        &self,
        principal: &RunPrincipal,
        id: &RunId,
        entry: Option<MemberReadScope<'_>>,
    ) -> Result<RunStatus, ReadRunError> {
        principal.check_run_scope(id).map_err(LoadRunError::from)?;
        self.read_status_history(principal, StatusHistoryTarget::Team(id, entry))
            .await?
            .ok_or(ReadRunError::NotFound)
    }

    /// Read the current Message recipient seats for a verified Member.
    ///
    /// # Errors
    /// Rejects ended Teams, non-Member callers, and stale or foreign seats.
    pub async fn read_message_recipients(
        &self,
        principal: &RunPrincipal,
        id: &RunId,
        entry: Option<MemberReadScope<'_>>,
    ) -> Result<Vec<(MemberId, RoleId, SeatBinding)>, ReadRunError> {
        let denied = || LoadRunError::from(crate::RunAuthorizationError::Denied);
        let RunPrincipal::Member { member, role, .. } = principal else {
            return Err(denied().into());
        };
        self.inspect_read_projection(principal, id, RunIntent::Status, entry, |run, _| {
            if run.is_ended() {
                return Err(denied().into());
            }
            let coordinator = role == &run.start_facts().definition.coordinator;
            let include_self = azami_formation::message::MessageRoute::OwnMember(member.clone())
                .allows(true, true, coordinator, member);
            let mut recipients: Vec<_> = run
                .effective_roles()
                .filter_map(|role| {
                    let id = run.occupant(&role.id)?;
                    let binding = run.seat_binding(id)?;
                    (include_self || id != member)
                        .then(|| (id.clone(), role.id.clone(), binding.clone()))
                })
                .collect();
            recipients.sort_unstable_by(|(left, _, _), (right, _, _)| left.0.cmp(&right.0));
            Ok(recipients)
        })
        .await
    }

    /// Read a named Team in the authenticated Operator namespace.
    ///
    /// # Errors
    /// Rejects missing or unauthorized names and invalid ledger data.
    pub async fn read_operator_team_status_by_name(
        &self,
        principal: &RunPrincipal,
        name: &azami_formation::TeamName,
    ) -> Result<RunStatus, ReadRunError> {
        let RunPrincipal::Operator { operator_id } = principal else {
            return Err(LoadRunError::from(crate::RunAuthorizationError::Denied).into());
        };
        self.read_status_history(
            principal,
            StatusHistoryTarget::OperatorName(operator_id, name),
        )
        .await?
        .ok_or(ReadRunError::TeamNameNotFound)
    }

    async fn read_status_history(
        &self,
        principal: &RunPrincipal,
        target: StatusHistoryTarget<'_>,
    ) -> Result<Option<RunStatus>, ReadRunError> {
        let prepared_ended_read = matches!(
            &target,
            StatusHistoryTarget::Team(_, Some(scope)) if scope.placement.ended
        );
        let snapshot = self
            .storage
            .with_status_history(target, |run, events| {
                let intent = if prepared_ended_read {
                    RunIntent::ReadEndedTeamStatus
                } else {
                    RunIntent::Status
                };
                Self::authorize_read_projection(principal, intent, run)?;
                let coordinator = &run.start_facts().definition.coordinator;
                let show_notices = matches!(principal, RunPrincipal::Operator { .. })
                    || (!run.is_ended() && matches!(principal, RunPrincipal::Member { role, .. } if role == coordinator));
                Ok::<_, ReadRunError>((self.project_status(principal, run, events)?, show_notices))
            })
            .await
            .map_err(LoadRunError::from)?
            .transpose()?;
        Ok(snapshot.map(|(mut status, notices)| {
            status.window_notices = notices;
            status
        }))
    }

    fn project_status(
        &self,
        principal: &RunPrincipal,
        run: &Run,
        events: HistoryEvents<'_>,
    ) -> Result<RunStatus, ReadRunError> {
        let ledger_sequence = events.iter().next_back().map_or(0, |event| event.sequence);
        let definition = &run.start_facts().definition;
        let can_see_deliveries = matches!(principal, RunPrincipal::Operator { .. })
            || matches!(principal, RunPrincipal::Member { role, .. } if role == &definition.coordinator);
        let ended_coordinator = run.is_ended() && matches!(principal, RunPrincipal::Member { .. });
        let can_see_delivery_state = can_see_deliveries && !ended_coordinator;
        let mut deferrals = events.iter().filter_map(|event| {
            can_see_delivery_state
                .then(|| delivery_deferral(run, &event.entry.event.transition))
                .flatten()
        });
        let latest_delivery_deferral = deferrals.next_back();
        let deferred_deliveries =
            usize::from(latest_delivery_deferral.is_some()) + deferrals.count();
        let mut pending = events.iter().filter_map(|event| {
            can_see_delivery_state
                .then(|| delivery_pending(run, &event.entry.event.transition))
                .flatten()
        });
        let latest_pending_delivery = pending.next_back();
        let pending_deliveries = usize::from(latest_pending_delivery.is_some()) + pending.count();
        let mut abandoned = events.iter().filter_map(|event| {
            can_see_delivery_state
                .then(|| delivery_abandonment(run, event))
                .flatten()
        });
        let latest_delivery_abandonment = abandoned.next_back();
        let abandoned_deliveries =
            usize::from(latest_delivery_abandonment.is_some()) + abandoned.count();
        let mut delivery_receipts: Vec<_> = if can_see_deliveries {
            events
                .iter()
                .filter_map(|event| match &event.entry.event.transition {
                    RunTransition::RegisterDelivery { delivery, .. }
                    | RunTransition::RegisterCancellationNotice { delivery, .. }
                    | RunTransition::RegisterReboundDelivery { delivery, .. }
                    | RunTransition::RegisterDeliverySuccessor { delivery, .. } => Some(delivery),
                    _ => None,
                })
                .flat_map(|delivery| receipts_for_delivery(run, delivery))
                .filter(|entry| !ended_coordinator || entry.receipt.after_run_end)
                .collect()
        } else {
            Vec::new()
        };
        let mut cancellations = events.iter().filter_map(|event| {
            let RunTransition::CancelTask { task, reason } = &event.entry.event.transition else {
                return None;
            };
            let visible = can_see_delivery_state
                || (!ended_coordinator
                    && matches!(principal, RunPrincipal::Member { member, .. }
                        if run.task(task).is_some_and(|work| &work.task().member == member)));
            visible.then_some((task, reason))
        });
        let latest_task_cancellation =
            cancellations
                .next_back()
                .map(|(task, reason)| TaskCancellation {
                    task: task.clone(),
                    reason: reason.clone(),
                });
        let canceled_tasks =
            usize::from(latest_task_cancellation.is_some()) + cancellations.count();
        let cancellation_notices: Vec<_> = run.cancellation_notice_summaries().into_iter().filter(|notice| {
            can_see_delivery_state || (!ended_coordinator && matches!(principal, RunPrincipal::Member { member, .. } if member.0 == notice.member_id))
        }).collect();
        if !can_see_deliveries {
            for notice in &cancellation_notices {
                delivery_receipts.extend(receipts_for_delivery(
                    run,
                    &DeliveryId(notice.delivery_id.clone()),
                ));
            }
        }
        let closure = (can_see_delivery_state && !run.is_ended()).then(|| run.close_readiness());
        let close_unresolved_input = match &closure {
            Some(Err(azami_formation::TransitionError::DeliveryInputUnresolved { delivery })) => {
                Some(delivery.0.clone())
            }
            _ => None,
        };
        Ok(RunStatus {
            window_notices: Vec::new(),
            member_overview: crate::member_status::member_overview(run, events, principal),
            cancellation_notices,
            delivery_recovery: if can_see_delivery_state {
                run.delivery_recovery_summaries()
            } else {
                Vec::new()
            },
            run: run.id().clone(),
            team_name: run.name().map(|name| name.as_str().to_owned()),
            communication_tag: run.communication_tag().map(str::to_owned),
            closure_seating_revision: closure
                .as_ref()
                .and_then(|_| u64::try_from(run.seating_revision_snapshot().0).ok()),
            close_ready: closure.map(|result| result.is_ok()),
            close_unresolved_input,
            formation_id: definition.id.0.clone(),
            ended: run.is_ended(),
            seated_roles: run.effective_roles()
                .filter(|role| run.occupant(&role.id).is_some())
                .count(),
            added_role_ids: run.added_roles().iter().filter(|role| can_see_delivery_state
                || (!run.is_ended() && matches!(principal, RunPrincipal::Member { role: own, .. } if own == &role.id)))
                .map(|role| role.id.0.clone()).collect(),
            vacant_role_ids: if !run.is_ended() && can_see_deliveries {
                run.effective_roles()
                    .filter(|role| run.occupant(&role.id).is_none())
                    .map(|role| role.id.0.clone())
                    .collect()
            } else {
                Vec::new()
            },
            open_tasks: events
                .iter()
                .filter(|event| match &event.entry.event.transition {
                    RunTransition::IssueTask { task, .. } => {
                        run.task(&task.id).is_some_and(|state| !state.is_closed())
                    }
                    _ => false,
                })
                .count(),
            ledger_sequence,
            canceled_tasks,
            latest_task_cancellation,
            pending_deliveries,
            latest_pending_delivery,
            deferred_deliveries,
            latest_delivery_deferral,
            abandoned_deliveries,
            latest_delivery_abandonment,
            delivery_receipts,
        })
    }

    /// Read the authenticated Member's recorded Task notices.
    ///
    /// The cursor is exclusive. Unrelated events neither consume a page slot
    /// nor advance the cursor. A committed notice establishes no Delivery stage.
    ///
    /// # Errors
    /// Returns an error for an invalid cursor or a Run that cannot be read or accessed.
    pub async fn read_inbox(
        &self,
        principal: &RunPrincipal,
        id: &RunId,
        recipient: &MemberId,
        cursor: Option<&str>,
    ) -> Result<InboxPage, ReadRunError> {
        self.read_inbox_with_entry(principal, id, recipient, cursor, false, None)
            .await
    }

    /// Read an inbox with optional current shared-entry scope verification.
    ///
    /// # Errors
    /// Returns an invalid cursor, ledger or authorization error.
    pub async fn read_inbox_with_entry(
        &self,
        principal: &RunPrincipal,
        id: &RunId,
        recipient: &MemberId,
        cursor: Option<&str>,
        open_only: bool,
        entry: Option<MemberReadScope<'_>>,
    ) -> Result<InboxPage, ReadRunError> {
        self.inspect_read_projection(
            principal,
            id,
            RunIntent::Inbox { recipient },
            entry,
            |run, events| Self::project_inbox(run, events, recipient, cursor, open_only),
        )
        .await
    }

    fn project_inbox(
        run: &Run,
        events: HistoryEvents<'_>,
        recipient: &MemberId,
        cursor: Option<&str>,
        open_only: bool,
    ) -> Result<InboxPage, ReadRunError> {
        let cursor_scope = inbox_cursor_scope(run.id(), recipient, events, open_only);
        let after = inbox_cursor_sequence(cursor, &cursor_scope)?;
        let coordinator =
            run.occupant(&run.start_facts().definition.coordinator) == Some(recipient);
        let assignments: HashMap<_, _> = if open_only {
            events
                .iter()
                .filter_map(|event| {
                    let (task, _, _) = inbox_assignment(&event.entry.event.transition)?;
                    let state = run.task(task)?;
                    (!state.is_closed() && (coordinator || &state.task().member == recipient))
                        .then_some((task, event.sequence))
                })
                .collect()
        } else {
            HashMap::new()
        };
        let mut entries = events
            .iter()
            .filter(|event| event.sequence > after)
            .filter_map(|event| {
                if open_only {
                    let (task, _, kind) = inbox_assignment(&event.entry.event.transition)?;
                    (assignments.get(task) == Some(&event.sequence))
                        .then(|| inbox_assignment_entry(run, event, recipient, task, kind))
                        .flatten()
                } else {
                    inbox_entry(run, event, recipient)
                }
            });
        let mut page: Vec<_> = entries.by_ref().take(TASK_LIST_PAGE_SIZE).collect();
        let next_after = entries
            .next()
            .and_then(|_| page.last().map(|entry| entry.sequence));
        let receipts = inbox_receipts(run, events, &page);
        let mut recovery = run.delivery_recovery_summaries();
        for summary in &mut recovery {
            if matches!(
                summary.reason_code.as_str(),
                "input_outcome_unknown" | "awaiting_input_confirmation"
            ) && (coordinator
                || run
                    .task(&TaskId(summary.task_id.clone()))
                    .is_some_and(|task| task.has_current_result()))
                && run.delivery_has_current_assignment_report(&DeliveryId(
                    summary.current_delivery_id.clone(),
                ))
            {
                summary.reason_code = "report_recorded_input_unconfirmed".into();
            }
        }
        let notices = run.cancellation_notice_summaries();
        for entry in &mut page {
            if let Some(task) = run.task(&entry.task)
                && (coordinator || &task.task().member == recipient)
            {
                let status = if task.is_canceled() {
                    "canceled"
                } else if task.is_closed() {
                    "closed"
                } else if task.has_current_result() {
                    "result_submitted"
                } else {
                    "open"
                };
                entry.task_details = Some((status, task.task().member.clone()));
            }
            entry.cancellation_notices = notices
                .iter()
                .filter(|n| {
                    n.task_id == entry.task.0 && (n.member_id == recipient.0 || coordinator)
                })
                .cloned()
                .collect();
            entry.delivery_recovery = recovery
                .iter()
                .filter(|summary| summary.task_id == entry.task.0)
                .cloned()
                .collect();
            if let Some(deliveries) = receipts.get(&entry.sequence) {
                entry.delivery_receipts = deliveries
                    .iter()
                    .flat_map(|id| receipts_for_delivery(run, id))
                    .collect();
            }
            for notice in &entry.cancellation_notices {
                entry.delivery_receipts.extend(receipts_for_delivery(
                    run,
                    &DeliveryId(notice.delivery_id.clone()),
                ));
            }
        }
        Ok(InboxPage {
            entries: page,
            next_after,
            cursor_scope,
        })
    }

    /// Read one Task's reports in ascending Event order after the cursor.
    ///
    /// The owning Operator, current coordinator, and current assignee can read
    /// the page while the Run is active. Legacy and expired text is absent.
    ///
    /// # Errors
    /// Returns an error for an invalid cursor, failed authorization, or a ledger read failure.
    pub async fn read_task_reports(
        &self,
        principal: &RunPrincipal,
        id: &RunId,
        task: &TaskId,
        after: i64,
    ) -> Result<TaskReportPage, ReadRunError> {
        self.read_task_reports_with_entry(principal, id, task, after, 0, None)
            .await
    }

    /// Apply the same report policy with a current placement check at each read.
    ///
    /// # Errors
    /// Returns a read or authorization failure without exposing a body.
    pub async fn read_task_reports_with_entry(
        &self,
        principal: &RunPrincipal,
        id: &RunId,
        task: &TaskId,
        after: i64,
        page_size: usize,
        entry: Option<MemberReadScope<'_>>,
    ) -> Result<TaskReportPage, ReadRunError> {
        self.read_selected_task_reports(
            principal,
            id,
            task,
            TaskReportSelection::History { after, page_size },
            entry,
        )
        .await
    }

    /// Read at most the latest Report in one authorized Task.
    ///
    /// # Errors
    /// Returns a read or authorization failure without exposing a body.
    pub async fn read_latest_task_report(
        &self,
        principal: &RunPrincipal,
        id: &RunId,
        task: &TaskId,
        entry: Option<MemberReadScope<'_>>,
    ) -> Result<TaskReportPage, ReadRunError> {
        self.read_selected_task_reports(principal, id, task, TaskReportSelection::Latest, entry)
            .await
    }

    async fn read_selected_task_reports(
        &self,
        principal: &RunPrincipal,
        id: &RunId,
        task: &TaskId,
        selection: TaskReportSelection,
        entry: Option<MemberReadScope<'_>>,
    ) -> Result<TaskReportPage, ReadRunError> {
        if matches!(selection, TaskReportSelection::History { after, .. } if after < 0) {
            return Err(ReadRunError::InvalidCursor);
        }
        principal.check_run_scope(id).map_err(LoadRunError::from)?;
        let (mut page, mut bodies) = self
            .storage
            .with_report_bodies_history(id, entry, |run, events| {
                Self::authorize_read_projection(principal, RunIntent::ReadReports { task }, run)?;
                let page = Self::select_task_reports(events, task, selection)?;
                let sequences = page.entries.iter().map(|entry| entry.sequence).collect();
                Ok::<_, ReadRunError>((page, sequences))
            })
            .await
            .map_err(LoadRunError::from)?
            .ok_or(ReadRunError::NotFound)??;
        for entry in &mut page.entries {
            entry.body = bodies.remove(&entry.sequence);
        }
        Ok(page)
    }

    fn select_task_reports(
        events: HistoryEvents<'_>,
        task: &TaskId,
        selection: TaskReportSelection,
    ) -> Result<TaskReportPage, ReadRunError> {
        let TaskReportSelection::History { after, page_size } = selection else {
            let latest = events
                .iter()
                .rev()
                .filter_map(report_entry)
                .find_map(|(id, entry)| (id == task).then_some(entry));
            return Ok(TaskReportPage {
                entries: latest.into_iter().collect(),
                next_after: None,
            });
        };
        if after < 0
            || (after > 0
                && !events.after(after - 1).next().is_some_and(|event| {
                    event.sequence == after
                        && matches!(
                            &event.entry.event.transition,
                            RunTransition::RecordReport { task: recorded, .. } if recorded == task
                        )
                }))
        {
            return Err(ReadRunError::InvalidCursor);
        }
        let mut reports = events
            .after(after)
            .filter_map(report_entry)
            .filter_map(|(id, entry)| (id == task).then_some(entry));
        let limit = if page_size == 0 {
            REPORT_PAGE_SIZE
        } else {
            page_size.min(REPORT_PAGE_SIZE)
        };
        let entries: Vec<_> = reports.by_ref().take(limit).collect();
        let next_after = reports
            .next()
            .and_then(|_| entries.last().map(|entry| entry.sequence));
        Ok(TaskReportPage {
            entries,
            next_after,
        })
    }

    /// Read an authorized prefix of metadata pages in one ledger snapshot.
    ///
    /// # Errors
    /// Returns a request-wide authorization or ledger read failure.
    pub async fn read_wait_report_batch(
        &self,
        principal: &RunPrincipal,
        id: &RunId,
        visits: &[(TaskId, Option<i64>)],
        entry: MemberReadScope<'_>,
    ) -> Result<Vec<Result<TaskReportPage, WaitReportItemError>>, ReadRunError> {
        principal.check_run_scope(id).map_err(LoadRunError::from)?;
        self.storage
            .with_member_wait_history(id, entry, |run, rows| {
                Self::wait_report_pages(principal, run, rows, visits)
            })
            .await
            .map_err(|error| LoadRunError::from(error).into())
    }

    fn wait_report_pages(
        principal: &RunPrincipal,
        run: &Run,
        rows: HistoryEvents<'_>,
        visits: &[(TaskId, Option<i64>)],
    ) -> Vec<Result<TaskReportPage, WaitReportItemError>> {
        let mut pages = Vec::with_capacity(visits.len());
        let mut positions = HashMap::new();
        for (task, after) in visits {
            if principal
                .authorize(run, RunIntent::ReadReports { task })
                .is_err()
            {
                pages.push(Err(WaitReportItemError::Denied));
                break;
            }
            let Some(after) = after.filter(|sequence| *sequence >= 0) else {
                pages.push(Err(WaitReportItemError::InvalidPosition));
                break;
            };
            positions.insert(task, (after, pages.len()));
            pages.push(Ok(TaskReportPage {
                entries: Vec::new(),
                next_after: None,
            }));
        }
        let Some(first) = positions.values().map(|(after, _)| *after).min() else {
            return pages;
        };
        for row in rows.after(first) {
            if let RunTransition::RecordReport { task, report } = &row.entry.event.transition
                && let Some(&(after, index)) = positions.get(task)
                && row.sequence > after
                && let Ok(page) = &mut pages[index]
            {
                if page.entries.len() < REPORT_PAGE_SIZE {
                    page.entries.push(TaskReportEntry {
                        sequence: row.sequence,
                        occurred_at: row.entry.occurred_at,
                        report: report.clone(),
                        body: None,
                    });
                } else {
                    page.next_after = page.entries.last().map(|entry| entry.sequence);
                }
            }
        }
        pages
    }

    /// Select the first eligible Report and recheck its authority before reading the body.
    /// # Errors
    /// Returns a typed read failure when the Team or coordinator seat cannot be verified.
    pub async fn read_open_task_wait(
        &self,
        principal: &RunPrincipal,
        id: &RunId,
        after: i64,
        progress: bool,
        checkpoint: Option<(i64, &[u8])>,
        scope: MemberReadScope<'_>,
    ) -> Result<OpenTaskWaitSnapshot, ReadRunError> {
        principal.check_run_scope(id).map_err(LoadRunError::from)?;
        loop {
            let snapshot = self
                .storage
                .with_member_wait_history(id, scope, |run, rows| {
                    principal
                        .authorize(run, RunIntent::CloseTask)
                        .map_err(LoadRunError::from)?;
                    Ok::<_, LoadRunError>(Self::open_wait_snapshot(
                        run,
                        rows,
                        after,
                        progress,
                        checkpoint,
                        &scope.placement.event_id,
                    ))
                })
                .await
                .map_err(LoadRunError::from)??;
            let OpenTaskWaitSnapshot {
                matched: Some((task, mut entry, predecessor)),
                history_proof,
                ..
            } = snapshot
            else {
                return Ok(snapshot);
            };
            let bodies = self
                .storage
                .read_member_entry_report_bodies(id, &[entry.sequence], scope, |current| {
                    principal
                        .authorize(current, RunIntent::CloseTask)
                        .and_then(|_| {
                            principal.authorize(current, RunIntent::ReadReports { task: &task })
                        })
                        .map_err(|_| LedgerError::RunActorRequired)?;
                    if current.task(&task).is_some_and(|state| !state.is_closed()) {
                        Ok(())
                    } else {
                        Err(LedgerError::TaskClosure(
                            azami_formation::TransitionError::TaskClosed,
                        ))
                    }
                })
                .await;
            match bodies {
                Ok(mut bodies) => {
                    entry.body = bodies.remove(&entry.sequence);
                    return Ok(OpenTaskWaitSnapshot {
                        has_open_tasks: true,
                        matched: Some((task, entry, predecessor)),
                        history_proof,
                    });
                }
                Err(LedgerError::TaskClosure(azami_formation::TransitionError::TaskClosed)) => {}
                Err(LedgerError::RunActorRequired) => {
                    return Err(LoadRunError::from(crate::RunAuthorizationError::Denied).into());
                }
                Err(error) => return Err(LoadRunError::from(error).into()),
            }
        }
    }

    fn open_wait_snapshot(
        run: &Run,
        rows: HistoryEvents<'_>,
        after: i64,
        progress: bool,
        checkpoint: Option<(i64, &[u8])>,
        placement: &str,
    ) -> OpenTaskWaitSnapshot {
        let mut snapshot = OpenTaskWaitSnapshot {
            has_open_tasks: run.has_open_tasks(),
            matched: None,
            history_proof: None,
        };
        if !snapshot.has_open_tasks {
            return snapshot;
        }
        let after = checkpoint.map_or(after, |(sequence, proof)| {
            open_wait_history(rows.iter(), sequence, placement, progress)
                .filter(|expected| expected.as_slice() == proof)
                .map_or(0, |_| sequence)
        });
        let Some((row, task, report)) =
            rows.after(after)
                .find_map(|row| match &row.entry.event.transition {
                    RunTransition::RecordReport { task, report }
                        if (progress || report.kind == azami_formation::ReportKind::Result)
                            && run.task(task).is_some_and(|state| !state.is_closed()) =>
                    {
                        Some((row, task, report))
                    }
                    _ => None,
                })
        else {
            return snapshot;
        };
        snapshot.history_proof = checkpoint
            .and_then(|_| open_wait_history(rows.iter(), row.sequence, placement, progress));
        let predecessor = rows
            .iter()
            .rev()
            .find_map(|earlier| match &earlier.entry.event.transition {
                RunTransition::RecordReport { task: previous, .. }
                    if earlier.sequence < row.sequence && previous == task =>
                {
                    Some(earlier.sequence)
                }
                _ => None,
            })
            .unwrap_or(0);
        snapshot.matched = Some((
            task.clone(),
            TaskReportEntry {
                sequence: row.sequence,
                occurred_at: row.entry.occurred_at,
                report: report.clone(),
                body: None,
            },
            predecessor,
        ));
        snapshot
    }

    async fn inspect_read_projection<T: Send>(
        &self,
        principal: &RunPrincipal,
        id: &RunId,
        intent: RunIntent<'_>,
        entry: Option<MemberReadScope<'_>>,
        inspect: impl FnOnce(&Run, HistoryEvents<'_>) -> Result<T, ReadRunError> + Send,
    ) -> Result<T, ReadRunError> {
        principal.check_run_scope(id).map_err(LoadRunError::from)?;
        let authorize = |run: &Run, events: HistoryEvents<'_>| {
            Self::authorize_read_projection(principal, intent, run)?;
            inspect(run, events)
        };
        match entry {
            Some(scope) => self
                .storage
                .with_member_read_history(id, scope, authorize)
                .await
                .map_err(LoadRunError::from)?,
            None => self
                .storage
                .with_run_history(id, authorize)
                .await
                .map_err(LoadRunError::from)?
                .ok_or(ReadRunError::NotFound)?,
        }
    }

    fn authorize_read_projection(
        principal: &RunPrincipal,
        intent: RunIntent<'_>,
        run: &Run,
    ) -> Result<(), LoadRunError> {
        let intent = if intent == RunIntent::Status
            && matches!(principal, RunPrincipal::Member { .. })
            && run.has_late_delivery_receipts()
        {
            RunIntent::ReadEndedTeamStatus
        } else {
            intent
        };
        principal
            .authorize(run, intent)
            .map(|_| ())
            .map_err(LoadRunError::from)
    }
}

fn delivery_deferral(run: &Run, transition: &RunTransition) -> Option<DeliveryDeferralNotice> {
    let (delivery, reason, non_submission) = match transition {
        RunTransition::DeferDelivery {
            delivery, reason, ..
        } => (delivery, *reason, None),
        RunTransition::ConfirmDeliveryNoInput {
            delivery, details, ..
        } => (
            delivery,
            DeliveryDeferralReason::NoEligibleNativeRoute,
            Some(*details),
        ),
        _ => return None,
    };
    let (task, _) = run.delivery_binding(delivery)?;
    Some(DeliveryDeferralNotice {
        delivery: delivery.clone(),
        task: task.clone(),
        reason,
        non_submission,
    })
}

fn delivery_abandonment(run: &Run, event: &LedgerEvent) -> Option<DeliveryAbandonmentNotice> {
    let RunTransition::AbandonDeliveryInput {
        delivery, reason, ..
    } = &event.entry.event.transition
    else {
        return None;
    };
    let (task, _) = run.delivery_binding(delivery)?;
    Some(DeliveryAbandonmentNotice {
        delivery: delivery.clone(),
        task: task.clone(),
        detail: reason.clone(),
        source: match &event.seating_actor {
            Some(azami_formation::SeatingActor::Operator { .. }) => {
                DeliveryAbandonmentSource::Operator
            }
            Some(azami_formation::SeatingActor::Member { .. })
                if event.entry.command_id.is_some() =>
            {
                DeliveryAbandonmentSource::Coordinator
            }
            _ => DeliveryAbandonmentSource::Unspecified,
        },
    })
}

fn delivery_pending(run: &Run, transition: &RunTransition) -> Option<DeliveryPendingNotice> {
    let delivery = match transition {
        RunTransition::ReserveDeliveryOffer { delivery, .. }
        | RunTransition::ReserveFencedDeliveryOffer {
            delivery,
            previous_generation: None,
            ..
        } => delivery,
        _ => return None,
    };
    if !run.delivery_is_pending(delivery) {
        return None;
    }
    let (task, _) = run.delivery_binding(delivery)?;
    Some(DeliveryPendingNotice {
        delivery: delivery.clone(),
        task: task.clone(),
    })
}

fn receipts_for_delivery<'a>(
    run: &'a Run,
    delivery: &'a DeliveryId,
) -> impl Iterator<Item = DeliveryReadReceipt> + 'a {
    run.delivery_receipts(delivery)
        .iter()
        .cloned()
        .map(|receipt| DeliveryReadReceipt {
            delivery: delivery.clone(),
            receipt,
        })
}

fn inbox_receipts<'a>(
    run: &Run,
    events: HistoryEvents<'a>,
    page: &[InboxEntry],
) -> HashMap<i64, Vec<&'a DeliveryId>> {
    let mut receipts: HashMap<_, Vec<_>> = page
        .iter()
        .filter(|entry| {
            matches!(
                entry.kind,
                InboxKind::TaskIssued | InboxKind::TaskHandedOver
            )
        })
        .map(|entry| (entry.sequence, Vec::new()))
        .collect();
    let mut notices = HashMap::new();
    // Registration belongs to the Task notice in effect at that point
    // in the ledger. A later handover gets its own notice and evidence.
    for event in events.iter() {
        match &event.entry.event.transition {
            RunTransition::IssueTask { task, .. } => {
                notices.insert(&task.id, event.sequence);
            }
            RunTransition::HandoverTask { task, .. }
            | RunTransition::SeatingHandover { task, .. } => {
                notices.insert(task, event.sequence);
            }
            RunTransition::RegisterDeliverySuccessor { delivery, .. }
            | RunTransition::RegisterReboundDelivery { delivery, .. } => {
                if let Some((task, _)) = run.delivery_binding(delivery)
                    && !run.delivery_receipts(delivery).is_empty()
                    && let Some(sequence) = notices.get(task)
                    && let Some(deliveries) = receipts.get_mut(sequence)
                {
                    deliveries.push(delivery);
                }
            }
            RunTransition::RegisterDelivery { delivery, task, .. } => {
                if !run.delivery_receipts(delivery).is_empty()
                    && let Some(sequence) = notices.get(task)
                    && let Some(deliveries) = receipts.get_mut(sequence)
                {
                    deliveries.push(delivery);
                }
            }
            _ => {}
        }
    }
    receipts
}

fn inbox_entry(run: &Run, event: &LedgerEvent, recipient: &MemberId) -> Option<InboxEntry> {
    let is_coordinator = run.occupant(&run.start_facts().definition.coordinator) == Some(recipient);
    let transition = &event.entry.event.transition;
    let notice_delivery = match transition {
        RunTransition::RegisterCancellationNotice { delivery, .. }
        | RunTransition::ReserveFencedDeliveryOffer { delivery, .. }
        | RunTransition::DeferDelivery { delivery, .. }
        | RunTransition::AdmitDeliveryInput { delivery, .. }
        | RunTransition::RecordDeliveryReceipt { delivery, .. }
        | RunTransition::AbandonDeliveryInput { delivery, .. }
        | RunTransition::ConfirmDeliveryNoInput { delivery, .. } => Some(delivery),
        _ => None,
    };
    if let Some(id) = notice_delivery
        && let Some((task, member)) = run.cancellation_notice_target(id)
        && (is_coordinator || member == recipient)
    {
        return Some(InboxEntry {
            cancellation_notices: Vec::new(),
            delivery_recovery: Vec::new(),
            sequence: event.sequence,
            task: task.clone(),
            task_details: None,
            kind: InboxKind::CancellationNotice,
            command_id: event.entry.command_id.clone(),
            summary: String::new(),
            touching: Vec::new(),
            acceptance: Vec::new(),
            delivery_deferral: delivery_deferral(run, transition),
            pending_delivery: None,
            delivery_abandonment: None,
            task_cancellation: None,
            delivery_receipts: Vec::new(),
        });
    }
    if let RunTransition::CancelTask { task, reason } = transition {
        let work = run.task(task)?;
        if is_coordinator || &work.task().member == recipient {
            return Some(InboxEntry {
                cancellation_notices: Vec::new(),
                delivery_recovery: Vec::new(),
                sequence: event.sequence,
                task: task.clone(),
                kind: InboxKind::TaskCanceled,
                task_details: None,
                command_id: event.entry.command_id.clone(),
                summary: String::new(),
                touching: Vec::new(),
                acceptance: Vec::new(),
                delivery_deferral: None,
                pending_delivery: None,
                delivery_abandonment: None,
                task_cancellation: Some(TaskCancellation {
                    task: task.clone(),
                    reason: reason.clone(),
                }),
                delivery_receipts: Vec::new(),
            });
        }
    }
    if is_coordinator {
        let recovery_delivery = match transition {
            RunTransition::RecordDeliveryRecovery { delivery, .. }
            | RunTransition::RegisterDeliverySuccessor { delivery, .. } => Some(delivery),
            RunTransition::RecordDeliveryReceipt { delivery, .. }
                if run
                    .delivery_root(delivery)
                    .is_some_and(|root| root != delivery) =>
            {
                Some(delivery)
            }
            _ => None,
        };
        if let Some(delivery) = recovery_delivery {
            let (task, _) = run.delivery_binding(delivery)?;
            return Some(InboxEntry {
                cancellation_notices: Vec::new(),
                delivery_recovery: Vec::new(),
                sequence: event.sequence,
                task: task.clone(),
                kind: InboxKind::DeliveryRecovery,
                task_details: None,
                command_id: event.entry.command_id.clone(),
                summary: String::new(),
                touching: Vec::new(),
                acceptance: Vec::new(),
                delivery_deferral: None,
                pending_delivery: None,
                delivery_abandonment: None,
                task_cancellation: None,
                delivery_receipts: receipts_for_delivery(run, delivery).collect(),
            });
        }
        let deferred = delivery_deferral(run, transition);
        let pending = delivery_pending(run, transition);
        let abandoned = delivery_abandonment(run, event);
        let entry = deferred
            .as_ref()
            .map(|notice| (&notice.task, InboxKind::DeliveryDeferred))
            .or_else(|| {
                pending
                    .as_ref()
                    .map(|notice| (&notice.task, InboxKind::DeliveryPending))
            })
            .or_else(|| {
                abandoned
                    .as_ref()
                    .map(|notice| (&notice.task, InboxKind::DeliveryAbandoned))
            });
        if let Some((task, kind)) = entry {
            return Some(InboxEntry {
                cancellation_notices: Vec::new(),
                delivery_recovery: Vec::new(),
                sequence: event.sequence,
                task: task.clone(),
                kind,
                task_details: None,
                command_id: event.entry.command_id.clone(),
                summary: String::new(),
                touching: Vec::new(),
                acceptance: Vec::new(),
                delivery_deferral: deferred,
                pending_delivery: pending,
                delivery_abandonment: abandoned,
                task_cancellation: None,
                delivery_receipts: Vec::new(),
            });
        }
    }
    let (task, assignee, kind) = inbox_assignment(&event.entry.event.transition)?;
    (is_coordinator || assignee == recipient)
        .then(|| inbox_assignment_entry(run, event, recipient, task, kind))
        .flatten()
}

fn inbox_assignment(transition: &RunTransition) -> Option<(&TaskId, &MemberId, InboxKind)> {
    match transition {
        RunTransition::IssueTask { task, .. } => {
            Some((&task.id, &task.member, InboxKind::TaskIssued))
        }
        RunTransition::HandoverTask {
            task, successor, ..
        }
        | RunTransition::SeatingHandover {
            task, successor, ..
        } => Some((task, successor, InboxKind::TaskHandedOver)),
        _ => None,
    }
}

fn inbox_assignment_entry(
    run: &Run,
    event: &LedgerEvent,
    recipient: &MemberId,
    task: &TaskId,
    kind: InboxKind,
) -> Option<InboxEntry> {
    let state = run.task(task)?;
    let work = state.task();
    let task_cancellation = if run.occupant(&run.start_facts().definition.coordinator)
        == Some(recipient)
        || &work.member == recipient
    {
        state.is_canceled().then(|| TaskCancellation {
            task: task.clone(),
            reason: state.cancellation_reason().unwrap_or_default().to_owned(),
        })
    } else {
        None
    };
    Some(InboxEntry {
        cancellation_notices: Vec::new(),
        delivery_recovery: Vec::new(),
        sequence: event.sequence,
        task: task.clone(),
        kind,
        task_details: None,
        command_id: event.entry.command_id.clone(),
        summary: work.summary.clone(),
        touching: work.touching.clone(),
        acceptance: work.acceptance.clone(),
        delivery_deferral: None,
        pending_delivery: None,
        delivery_abandonment: None,
        task_cancellation,
        delivery_receipts: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    use std::time::{SystemTime, UNIX_EPOCH};

    use azami_formation::{
        DeliveryDeferralReason, FormationDefinition, MemberId, ReportId, ReportKind, RoleId, RunId,
        RunStart, SeatBinding, SeatingActor, SeatingChange, Task, TaskId,
    };
    use azami_storage::{
        LedgerError, MemberEntryQuery, MemberPlacement, MemberReadScope, MigrationMode, Storage,
        test_fixtures::{count_member_read_snapshots, ledger_read_count, seed_enrolled_worker},
    };

    use crate::{
        InitialSeating, LoadRunError, ReadRunError, RunAuthorizationError, RunCommand,
        RunLifecycle, RunPrincipal, SeatingCommand, authorization::count_authorizations,
    };

    async fn count_read_passes<T>(
        storage: &Storage,
        live_checks: &AtomicUsize,
        operation: impl std::future::Future<Output = T>,
    ) -> (T, (u64, usize, usize, usize)) {
        live_checks.store(0, Ordering::SeqCst);
        let before_reads = ledger_read_count(storage);
        let ((result, authorizations), snapshots) =
            count_member_read_snapshots(count_authorizations(operation)).await;
        let reads = ledger_read_count(storage) - before_reads;
        (
            result,
            (
                reads,
                snapshots,
                authorizations,
                live_checks.load(Ordering::SeqCst),
            ),
        )
    }

    async fn placement_for(
        storage: &Storage,
        run: &RunId,
        binding: &SeatBinding,
        credential: (&str, &[u8; 32]),
    ) -> MemberPlacement {
        let mut placements = storage
            .with_member_entry(
                MemberEntryQuery {
                    binding,
                    team: Some(run),
                    team_name: None,
                    authorize: None,
                    allow_ended_coordinator: false,
                    infer_task: false,
                },
                credential,
                Ok,
            )
            .await
            .unwrap();
        assert_eq!(placements.len(), 1);
        placements.remove(0)
    }

    async fn assert_task_read_single_snapshot_and_guards(storage: Arc<Storage>) {
        storage.migrate(MigrationMode::Explicit).await.unwrap();
        let _reader = storage.register_ledger_reader().await.unwrap();
        let lifecycle = RunLifecycle::new(Arc::clone(&storage));
        let origin = "http://127.0.0.1:8000";
        let worker_digest = [41u8; 32];
        seed_enrolled_worker(&storage, "node", origin, &worker_digest)
            .await
            .unwrap();

        let run = RunId("run:task-read-snapshot".into());
        let lead = MemberId("lead-member".into());
        let worker = MemberId("worker-member".into());
        let bystander = MemberId("bystander-member".into());
        let binding = |pane: &str| SeatBinding {
            window_id: None,
            node_id: "node".into(),
            pane_id: pane.into(),
            session_id: format!("session-{pane}"),
        };
        let lead_binding = binding("lead");
        let worker_binding = binding("worker");
        let bystander_binding = binding("bystander");
        let now_ms = i64::try_from(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_millis(),
        )
        .unwrap();

        lifecycle
            .start_with_seating(
                &SeatingCommand {
                    run: &run,
                    command_id: "start",
                    occurred_at: now_ms,
                    actor: &SeatingActor::Operator {
                        operator_id: "operator".into(),
                    },
                },
                InitialSeating {
                    start: RunStart {
                        definition: FormationDefinition::from_toml(
                            "version = 1\nid = 'team'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'work'\n[[roles]]\nid = 'peer'\n",
                        )
                        .unwrap(),
                        definition_digest: "fixture-digest".into(),
                        azami_version: "0.0.3".into(),
                        policy_version: "1".into(),
                        enrolled_create: None,
                    },
                    operator_id: "operator".into(),
                    communication_tag: None,
                    source_run: None,
                    seats: vec![
                        SeatingChange::Add {
                            role: RoleId("lead".into()),
                            member: lead.clone(),
                            binding: lead_binding.clone(),
                        },
                        SeatingChange::Add {
                            role: RoleId("work".into()),
                            member: worker.clone(),
                            binding: worker_binding.clone(),
                        },
                        SeatingChange::Add {
                            role: RoleId("peer".into()),
                            member: bystander.clone(),
                            binding: bystander_binding.clone(),
                        },
                    ],
                },
                |_| true,
            )
            .await
            .unwrap();

        let lead_principal = RunPrincipal::Member {
            run: run.clone(),
            member: lead.clone(),
            role: RoleId("lead".into()),
            binding: lead_binding.clone(),
            placement_event: None,
        };
        let worker_principal = RunPrincipal::Member {
            run: run.clone(),
            member: worker.clone(),
            role: RoleId("work".into()),
            binding: worker_binding.clone(),
            placement_event: None,
        };
        let bystander_principal = RunPrincipal::Member {
            run: run.clone(),
            member: bystander.clone(),
            role: RoleId("peer".into()),
            binding: bystander_binding.clone(),
            placement_event: None,
        };
        let operator = RunPrincipal::deployment_operator();

        let task_work = TaskId("task:work".into());
        let task_open = TaskId("task:open".into());
        let task_empty = TaskId("task:empty".into());
        for (index, id) in [(1, &task_work), (2, &task_open), (3, &task_empty)] {
            lifecycle
                .create_task_with_delivery(
                    &RunCommand {
                        run: &run,
                        command_id: &format!("issue-{index}"),
                        occurred_at: now_ms + index,
                    },
                    &lead_principal,
                    Task {
                        id: id.clone(),
                        member: worker.clone(),
                        summary: "Deliver the fixture".into(),
                        touching: vec![],
                        acceptance: vec!["Verify report read".into()],
                    },
                    |_| Err(DeliveryDeferralReason::WorkerUnavailable),
                )
                .await
                .unwrap();
        }

        for (offset, task, report_id, kind, body) in [
            (
                10,
                &task_work,
                "report:work-1",
                ReportKind::Progress,
                "first body",
            ),
            (
                11,
                &task_work,
                "report:work-2",
                ReportKind::Result,
                "final body",
            ),
            (
                12,
                &task_open,
                "report:open-1",
                ReportKind::Progress,
                "open progress",
            ),
        ] {
            lifecycle
                .report_with_body(
                    &RunCommand {
                        run: &run,
                        command_id: report_id,
                        occurred_at: now_ms + offset,
                    },
                    &worker_principal,
                    task,
                    ReportId(report_id.into()),
                    kind,
                    body,
                )
                .await
                .unwrap();
        }

        let credential = (origin, &worker_digest);
        let lead_placement = placement_for(&storage, &run, &lead_binding, credential).await;
        let worker_placement = placement_for(&storage, &run, &worker_binding, credential).await;
        let bystander_placement =
            placement_for(&storage, &run, &bystander_binding, credential).await;

        let live_checks = AtomicUsize::new(0);
        let confirm_live = || {
            live_checks.fetch_add(1, Ordering::SeqCst);
            Ok(())
        };
        let scope = |placement, binding| MemberReadScope {
            placement,
            binding,
            credential,
            confirm_live: &confirm_live,
            proof_access: None,
        };

        let (page, counts) = count_read_passes(
            &storage,
            &live_checks,
            lifecycle.read_task_reports_with_entry(
                &lead_principal,
                &run,
                &task_work,
                0,
                0,
                Some(scope(&lead_placement, &lead_binding)),
            ),
        )
        .await;
        let page = page.unwrap();
        let bodies: Vec<_> = page.entries.iter().map(|e| e.body.as_deref()).collect();
        assert_eq!(bodies, [Some("first body"), Some("final body")]);
        assert_eq!(page.next_after, None);
        assert_eq!(
            counts,
            (1, 1, 1, 1),
            "read_task_reports_with_entry (reads, member_snapshots, authorizations, confirm_live)"
        );

        let (latest, latest_counts) = count_read_passes(
            &storage,
            &live_checks,
            lifecycle.read_latest_task_report(
                &worker_principal,
                &run,
                &task_work,
                Some(scope(&worker_placement, &worker_binding)),
            ),
        )
        .await;
        let latest = latest.unwrap();
        assert_eq!(latest.entries.len(), 1);
        assert_eq!(latest.entries[0].body.as_deref(), Some("final body"));
        assert_eq!(
            latest_counts,
            (1, 1, 1, 1),
            "read_latest_task_report (reads, member_snapshots, authorizations, confirm_live)"
        );

        let (operator_page, operator_counts) = count_read_passes(
            &storage,
            &live_checks,
            lifecycle.read_task_reports(&operator, &run, &task_work, 0),
        )
        .await;
        let operator_page = operator_page.unwrap();
        assert_eq!(operator_page.entries.len(), 2);
        assert_eq!(operator_page.entries[0].body.as_deref(), Some("first body"));
        assert_eq!(operator_page.entries[1].body.as_deref(), Some("final body"));
        assert_eq!(
            operator_counts,
            (1, 0, 1, 0),
            "read_task_reports without entry (reads, member_snapshots, authorizations, confirm_live)"
        );

        let (first_page, first_counts) = count_read_passes(
            &storage,
            &live_checks,
            lifecycle.read_task_reports_with_entry(
                &lead_principal,
                &run,
                &task_work,
                0,
                1,
                Some(scope(&lead_placement, &lead_binding)),
            ),
        )
        .await;
        let first_page = first_page.unwrap();
        assert_eq!(first_page.entries.len(), 1);
        assert_eq!(first_page.entries[0].body.as_deref(), Some("first body"));
        let cursor = first_page.next_after.expect("second page cursor");
        assert_eq!(first_counts, (1, 1, 1, 1));

        let (second_page, second_counts) = count_read_passes(
            &storage,
            &live_checks,
            lifecycle.read_task_reports_with_entry(
                &lead_principal,
                &run,
                &task_work,
                cursor,
                1,
                Some(scope(&lead_placement, &lead_binding)),
            ),
        )
        .await;
        let second_page = second_page.unwrap();
        assert_eq!(second_page.entries.len(), 1);
        assert_eq!(second_page.entries[0].body.as_deref(), Some("final body"));
        assert_eq!(second_page.next_after, None);
        assert_eq!(second_counts, (1, 1, 1, 1));

        let (empty_page, empty_counts) = count_read_passes(
            &storage,
            &live_checks,
            lifecycle.read_task_reports_with_entry(
                &lead_principal,
                &run,
                &task_empty,
                0,
                0,
                Some(scope(&lead_placement, &lead_binding)),
            ),
        )
        .await;
        assert!(empty_page.unwrap().entries.is_empty());
        assert_eq!(empty_counts, (1, 1, 1, 1));

        // Targetless task wait must keep its separate authority recheck before reading the body.
        let (wait_snapshot, wait_counts) = count_read_passes(
            &storage,
            &live_checks,
            lifecycle.read_open_task_wait(
                &lead_principal,
                &run,
                0,
                true,
                None,
                scope(&lead_placement, &lead_binding),
            ),
        )
        .await;
        let matched = wait_snapshot
            .unwrap()
            .matched
            .expect("first open Task report");
        assert_eq!(matched.0, task_work);
        assert_eq!(matched.1.body.as_deref(), Some("first body"));
        assert_eq!(
            wait_counts,
            (2, 2, 3, 2),
            "read_open_task_wait must retain its separate recheck transaction"
        );

        // Unauthorized peer Member must still be denied without exposing bodies.
        let (denied, denied_counts) = count_read_passes(
            &storage,
            &live_checks,
            lifecycle.read_task_reports_with_entry(
                &bystander_principal,
                &run,
                &task_work,
                0,
                0,
                Some(scope(&bystander_placement, &bystander_binding)),
            ),
        )
        .await;
        assert!(matches!(
            denied,
            Err(ReadRunError::Load(LoadRunError::Authorization(
                RunAuthorizationError::Denied
            )))
        ));
        assert_eq!(denied_counts, (1, 1, 1, 1));

        // Live seat failure must still take precedence even for an unauthorized peer Member.
        let dead_live = || Err(LedgerError::MemberObservationUnavailable);
        let dead_scope = MemberReadScope {
            placement: &bystander_placement,
            binding: &bystander_binding,
            credential,
            confirm_live: &dead_live,
            proof_access: None,
        };
        let dead = lifecycle
            .read_task_reports_with_entry(
                &bystander_principal,
                &run,
                &task_work,
                0,
                0,
                Some(dead_scope),
            )
            .await;
        assert!(matches!(
            dead,
            Err(ReadRunError::Load(LoadRunError::Ledger(
                LedgerError::MemberObservationUnavailable
            )))
        ));

        // Invalid worker credential and stale placement must reject before confirm_live.
        let bad_digest = [99u8; 32];
        let (bad_cred, bad_cred_counts) = count_read_passes(
            &storage,
            &live_checks,
            lifecycle.read_task_reports_with_entry(
                &lead_principal,
                &run,
                &task_work,
                0,
                0,
                Some(MemberReadScope {
                    placement: &lead_placement,
                    binding: &lead_binding,
                    credential: (origin, &bad_digest),
                    confirm_live: &confirm_live,
                    proof_access: None,
                }),
            ),
        )
        .await;
        assert!(matches!(
            bad_cred,
            Err(ReadRunError::Load(LoadRunError::Ledger(
                LedgerError::WorkerCredentialRejected
            )))
        ));
        assert_eq!(bad_cred_counts, (1, 1, 0, 0));

        let mut stale_placement = lead_placement.clone();
        stale_placement.event_id = "stale-placement-event".into();
        let (stale, stale_counts) = count_read_passes(
            &storage,
            &live_checks,
            lifecycle.read_task_reports_with_entry(
                &lead_principal,
                &run,
                &task_work,
                0,
                0,
                Some(scope(&stale_placement, &lead_binding)),
            ),
        )
        .await;
        assert!(matches!(
            stale,
            Err(ReadRunError::Load(LoadRunError::Ledger(
                LedgerError::SeatBindingChanged
            )))
        ));
        assert_eq!(stale_counts, (1, 1, 0, 0));

        assert!(matches!(
            lifecycle
                .read_task_reports_with_entry(
                    &lead_principal,
                    &run,
                    &task_work,
                    -1,
                    0,
                    Some(scope(&lead_placement, &lead_binding)),
                )
                .await,
            Err(ReadRunError::InvalidCursor)
        ));
        assert!(matches!(
            lifecycle
                .read_task_reports_with_entry(
                    &lead_principal,
                    &run,
                    &task_work,
                    1,
                    0,
                    Some(scope(&lead_placement, &lead_binding)),
                )
                .await,
            Err(ReadRunError::InvalidCursor)
        ));
    }

    #[tokio::test]
    async fn task_read_uses_one_read_transaction_and_single_authority_pass() {
        let sqlite = azami_storage::test_fixtures::SqliteFixture::new()
            .await
            .unwrap();
        let storage = Arc::new(Storage::connect(sqlite.url()).await.unwrap());
        assert_task_read_single_snapshot_and_guards(storage).await;
    }

    #[tokio::test]
    #[ignore = "requires a disposable PostgreSQL cluster"]
    async fn postgres_task_read_uses_one_read_transaction_and_single_authority_pass() {
        let database = azami_storage::PostgresDatabase::create().await.unwrap();
        let storage = Arc::new(Storage::connect(database.url()).await.unwrap());
        assert_task_read_single_snapshot_and_guards(storage).await;
    }
}
