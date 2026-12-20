//! Bounded projections of committed Run events.

use std::collections::HashMap;

use azami_formation::{
    DeliveryDeferralReason, DeliveryId, DeliveryNonSubmission, DeliveryReceiptRecord, MemberId,
    Report, RoleId, Run, RunId, RunTransition, SeatBinding, SeatingChange, TaskId,
};
use azami_storage::{HistoryEvents, LedgerError, LedgerEvent, MemberReadScope};
use sha2::{Digest as _, Sha256};
use thiserror::Error;

use crate::{LoadRunError, RunIntent, RunLifecycle, RunPrincipal};

const INBOX_PAGE_SIZE: usize = 50;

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

fn inbox_cursor_scope(id: &RunId, recipient: &MemberId, events: HistoryEvents<'_>) -> String {
    let placement = events
        .iter()
        .rev()
        .find(|event| match &event.entry.event.transition {
            RunTransition::ChangeSeat(
                SeatingChange::Add { member, .. } | SeatingChange::Reseat { member, .. },
            )
            | RunTransition::SeatMember { member, .. } => member == recipient,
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
        self.inspect_read_projection(principal, id, RunIntent::Status, entry, |run, events| {
            self.project_status(principal, run, events)
        })
        .await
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
        let RunPrincipal::Member {
            member,
            role,
            binding,
            ..
        } = principal
        else {
            return Err(denied().into());
        };
        principal.check_run_scope(id).map_err(LoadRunError::from)?;
        if let Some(scope) = entry {
            if scope.placement.seat.member != *member
                || scope.placement.seat.role != *role
                || scope.binding != binding
            {
                return Err(denied().into());
            }
            return self
                .storage
                .read_member_entry_recipients(id, scope)
                .await
                .map_err(LoadRunError::from)
                .map_err(ReadRunError::from);
        }
        self.inspect_read_projection(principal, id, RunIntent::Status, None, |run, _| {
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
        let (run, events) = self
            .load_operator_named_team(principal, name)
            .await?
            .ok_or(ReadRunError::TeamNameNotFound)?;
        self.project_status(principal, &run, HistoryEvents::from_slice(&events))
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
        let cursor_scope = inbox_cursor_scope(run.id(), recipient, events);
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
        let mut page: Vec<_> = entries.by_ref().take(INBOX_PAGE_SIZE).collect();
        let next_after = entries
            .next()
            .and_then(|_| page.last().map(|entry| entry.sequence));
        let receipts = inbox_receipts(run, events, &page);
        let recovery = run.delivery_recovery_summaries();
        let notices = run.cancellation_notice_summaries();
        for entry in &mut page {
            if let Some(task) = run.task(&entry.task)
                && (coordinator || &task.task().member == recipient)
            {
                let status = if task.cancellation_reason().is_some() {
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

    /// Read a report using a held wait's existing body authorization.
    ///
    /// # Errors
    /// Returns a read or authorization failure without exposing a body.
    pub async fn read_waited_task_reports(
        &self,
        principal: &RunPrincipal,
        id: &RunId,
        task: &TaskId,
        page: Option<(i64, usize)>,
        scope: MemberReadScope<'_>,
    ) -> Result<TaskReportPage, ReadRunError> {
        if page.is_some_and(|(after, _)| after < 0) {
            return Err(ReadRunError::InvalidCursor);
        }
        let (_, events) = self
            .read_projection(principal, id, RunIntent::ReadReports { task }, Some(scope))
            .await?;
        let selection = page.map_or(TaskReportSelection::Latest, |(after, page_size)| {
            TaskReportSelection::History { after, page_size }
        });
        let page = Self::select_task_reports(HistoryEvents::from_slice(&events), task, selection)?;
        self.read_selected_report_bodies(principal, id, task, page, Some(scope), false)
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
        let page = self
            .inspect_read_projection(
                principal,
                id,
                RunIntent::ReadReports { task },
                entry,
                |_, events| Self::select_task_reports(events, task, selection),
            )
            .await?;
        self.read_selected_report_bodies(principal, id, task, page, entry, true)
            .await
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
            INBOX_PAGE_SIZE
        } else {
            page_size.min(INBOX_PAGE_SIZE)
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

    async fn read_selected_report_bodies(
        &self,
        principal: &RunPrincipal,
        id: &RunId,
        task: &TaskId,
        mut page: TaskReportPage,
        entry: Option<MemberReadScope<'_>>,
        reuse_history: bool,
    ) -> Result<TaskReportPage, ReadRunError> {
        let sequences: Vec<_> = page.entries.iter().map(|entry| entry.sequence).collect();
        let mut bodies = match entry {
            Some(scope) => {
                self.storage
                    .read_member_entry_report_bodies(
                        id,
                        &sequences,
                        scope,
                        reuse_history,
                        |current| {
                            principal
                                .authorize(current, RunIntent::ReadReports { task })
                                .map(|_| ())
                                .map_err(|_| LedgerError::SeatBindingChanged)
                        },
                    )
                    .await
            }
            None => self.storage.read_report_bodies(id, &sequences).await,
        }
        .map_err(LoadRunError::from)?;
        for entry in &mut page.entries {
            entry.body = bodies.remove(&entry.sequence);
        }
        Ok(page)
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
                if page.entries.len() < INBOX_PAGE_SIZE {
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
                .read_member_entry_report_bodies(id, &[entry.sequence], scope, false, |current| {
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

    async fn read_projection(
        &self,
        principal: &RunPrincipal,
        id: &RunId,
        intent: RunIntent<'_>,
        entry: Option<MemberReadScope<'_>>,
    ) -> Result<(Run, Vec<LedgerEvent>), ReadRunError> {
        principal.check_run_scope(id).map_err(LoadRunError::from)?;
        let (projection, events) = match entry {
            Some(scope) => {
                let (run, events) = self
                    .storage
                    .read_member_entry_history(id, scope)
                    .await
                    .map_err(LoadRunError::from)?;
                (Some(run), events)
            }
            None => (
                None,
                self.storage
                    .read_run_events(id)
                    .await
                    .map_err(LoadRunError::from)?,
            ),
        };
        if events.is_empty() {
            return Err(ReadRunError::NotFound);
        }
        let run = match projection {
            Some(run) => run,
            None => {
                let history: Vec<_> = events.iter().map(|row| row.entry.event.clone()).collect();
                Run::replay(&history).map_err(LoadRunError::from)?
            }
        };
        Self::authorize_read_projection(principal, intent, &run)?;
        Ok((run, events))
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
            RunIntent::ReadLateDeliveryReceipts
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
            RunTransition::RegisterDeliverySuccessor { delivery, .. } => {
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
        && let Some(notice) = run
            .cancellation_notice_summaries()
            .into_iter()
            .find(|n| n.delivery_id == id.0)
        && (is_coordinator || notice.member_id == recipient.0)
    {
        return Some(InboxEntry {
            cancellation_notices: Vec::new(),
            delivery_recovery: Vec::new(),
            sequence: event.sequence,
            task: TaskId(notice.task_id),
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
        state.cancellation_reason().map(|reason| TaskCancellation {
            task: task.clone(),
            reason: reason.to_owned(),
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
