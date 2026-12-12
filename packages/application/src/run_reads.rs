//! Bounded projections of committed Run events.

use std::collections::HashMap;

use azami_formation::{
    AssignmentId, DeliveryDeferralReason, DeliveryId, DeliveryNonSubmission, DeliveryReceiptRecord,
    MemberId, Report, Run, RunId, RunTransition,
};
use azami_storage::LedgerEvent;
use thiserror::Error;

use crate::{LoadRunError, RunIntent, RunLifecycle, RunPrincipal};

const INBOX_PAGE_SIZE: usize = 50;

/// The current state of an authorized Run.
#[derive(Debug, PartialEq, Eq)]
pub struct RunStatus {
    pub run: RunId,
    pub formation_id: String,
    pub ended: bool,
    pub seated_roles: usize,
    pub open_assignments: usize,
    pub canceled_assignments: usize,
    pub latest_assignment_cancellation: Option<AssignmentCancellation>,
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
    pub assignment: AssignmentId,
}

/// A durable pre-input deferral for a pending Delivery.
#[derive(Debug, PartialEq, Eq)]
pub struct DeliveryDeferralNotice {
    pub delivery: DeliveryId,
    pub assignment: AssignmentId,
    pub reason: DeliveryDeferralReason,
    pub non_submission: Option<DeliveryNonSubmission>,
}

/// An Operator's durable record of an unknown input outcome.
#[derive(Debug, PartialEq, Eq)]
pub struct DeliveryAbandonmentNotice {
    pub delivery: DeliveryId,
    pub assignment: AssignmentId,
    pub detail: String,
}

/// The recorded lifecycle fact that placed work in a Member's inbox.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InboxKind {
    AssignmentIssued,
    AssignmentHandedOver,
    AssignmentCanceled,
    DeliveryDeferred,
    DeliveryPending,
    DeliveryAbandoned,
}

/// A recorded cancellation visible to the current reader.
#[derive(Debug, PartialEq, Eq)]
pub struct AssignmentCancellation {
    pub assignment: AssignmentId,
    pub reason: String,
}

/// A fact in a recipient's inbox, identified by its original ledger sequence.
#[derive(Debug, PartialEq, Eq)]
pub struct InboxEntry {
    pub sequence: i64,
    pub assignment: AssignmentId,
    pub kind: InboxKind,
    pub command_id: Option<String>,
    pub summary: String,
    pub touching: Vec<String>,
    pub acceptance: Vec<String>,
    pub delivery_deferral: Option<DeliveryDeferralNotice>,
    pub pending_delivery: Option<DeliveryPendingNotice>,
    pub delivery_abandonment: Option<DeliveryAbandonmentNotice>,
    pub assignment_cancellation: Option<AssignmentCancellation>,
    pub delivery_receipts: Vec<DeliveryReadReceipt>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct InboxPage {
    pub entries: Vec<InboxEntry>,
    pub next_after: Option<i64>,
}

/// A visible report and its available content.
#[derive(PartialEq, Eq)]
pub struct AssignmentReportEntry {
    pub sequence: i64,
    pub occurred_at: i64,
    pub report: Report,
    pub body: Option<String>,
}

#[derive(PartialEq, Eq)]
pub struct AssignmentReportPage {
    pub entries: Vec<AssignmentReportEntry>,
    pub next_after: Option<i64>,
}

#[derive(Debug, Error)]
pub enum ReadRunError {
    #[error(transparent)]
    Load(#[from] LoadRunError),
    #[error("The Run was not found")]
    NotFound,
    #[error("The ledger cursor must be nonnegative")]
    InvalidCursor,
}

impl RunLifecycle {
    /// Authorize and read current status from a single ledger snapshot.
    ///
    /// # Errors
    /// Returns an error if the Run cannot be read or accessed by the principal.
    pub async fn read_status(
        &self,
        principal: &RunPrincipal,
        id: &RunId,
    ) -> Result<RunStatus, ReadRunError> {
        let (run, events) = self
            .read_projection(principal, id, RunIntent::Status)
            .await?;
        let ledger_sequence = events.last().map_or(0, |event| event.sequence);
        let definition = &run.start_facts().definition;
        let can_see_deliveries = matches!(principal, RunPrincipal::Operator { .. })
            || matches!(principal, RunPrincipal::Member { role, .. } if role == &definition.coordinator);
        let ended_coordinator = run.is_ended() && matches!(principal, RunPrincipal::Member { .. });
        let can_see_delivery_state = can_see_deliveries && !ended_coordinator;
        let mut deferrals = events.iter().filter_map(|event| {
            can_see_delivery_state
                .then(|| delivery_deferral(&run, &event.entry.event.transition))
                .flatten()
        });
        let latest_delivery_deferral = deferrals.next_back();
        let deferred_deliveries =
            usize::from(latest_delivery_deferral.is_some()) + deferrals.count();
        let mut pending = events.iter().filter_map(|event| {
            can_see_delivery_state
                .then(|| delivery_pending(&run, &event.entry.event.transition))
                .flatten()
        });
        let latest_pending_delivery = pending.next_back();
        let pending_deliveries = usize::from(latest_pending_delivery.is_some()) + pending.count();
        let mut abandoned = events.iter().filter_map(|event| {
            can_see_delivery_state
                .then(|| delivery_abandonment(&run, &event.entry.event.transition))
                .flatten()
        });
        let latest_delivery_abandonment = abandoned.next_back();
        let abandoned_deliveries =
            usize::from(latest_delivery_abandonment.is_some()) + abandoned.count();
        let delivery_receipts = if can_see_deliveries {
            events
                .iter()
                .filter_map(|event| match &event.entry.event.transition {
                    RunTransition::RegisterDelivery { delivery, .. } => Some(delivery),
                    _ => None,
                })
                .flat_map(|delivery| receipts_for_delivery(&run, delivery))
                .filter(|entry| !ended_coordinator || entry.receipt.after_run_end)
                .collect()
        } else {
            Vec::new()
        };
        let mut cancellations = events.iter().filter_map(|event| {
            let RunTransition::CancelAssignment { assignment, reason } = &event.entry.event.transition else {
                return None;
            };
            let visible = can_see_delivery_state
                || (!ended_coordinator
                    && matches!(principal, RunPrincipal::Member { member, .. }
                        if run.assignment(assignment).is_some_and(|work| &work.assignment().member == member)));
            visible.then_some((assignment, reason))
        });
        let latest_assignment_cancellation =
            cancellations
                .next_back()
                .map(|(assignment, reason)| AssignmentCancellation {
                    assignment: assignment.clone(),
                    reason: reason.clone(),
                });
        let canceled_assignments =
            usize::from(latest_assignment_cancellation.is_some()) + cancellations.count();
        Ok(RunStatus {
            run: id.clone(),
            formation_id: definition.id.0.clone(),
            ended: run.is_ended(),
            seated_roles: definition
                .roles
                .iter()
                .filter(|role| run.occupant(&role.id).is_some())
                .count(),
            open_assignments: events
                .iter()
                .filter(|event| match &event.entry.event.transition {
                    RunTransition::IssueAssignment { assignment, .. } => run
                        .assignment(&assignment.id)
                        .is_some_and(|state| !state.is_closed()),
                    _ => false,
                })
                .count(),
            ledger_sequence,
            canceled_assignments,
            latest_assignment_cancellation,
            pending_deliveries,
            latest_pending_delivery,
            deferred_deliveries,
            latest_delivery_deferral,
            abandoned_deliveries,
            latest_delivery_abandonment,
            delivery_receipts,
        })
    }

    /// Read the authenticated Member's recorded Assignment notices.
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
        after: i64,
    ) -> Result<InboxPage, ReadRunError> {
        if after < 0 {
            return Err(ReadRunError::InvalidCursor);
        }
        let (run, events) = self
            .read_projection(principal, id, RunIntent::Inbox { recipient })
            .await?;
        let mut entries = events
            .iter()
            .filter(|event| event.sequence > after)
            .filter_map(|event| inbox_entry(&run, event, recipient));
        let mut page: Vec<_> = entries.by_ref().take(INBOX_PAGE_SIZE).collect();
        let next_after = entries
            .next()
            .and_then(|_| page.last().map(|entry| entry.sequence));
        let receipts = inbox_receipts(&run, &events, &page);
        for entry in &mut page {
            if let Some(deliveries) = receipts.get(&entry.sequence) {
                entry.delivery_receipts = deliveries
                    .iter()
                    .flat_map(|id| receipts_for_delivery(&run, id))
                    .collect();
            }
        }
        Ok(InboxPage {
            entries: page,
            next_after,
        })
    }

    /// Read one Assignment's reports in ascending Event order after the cursor.
    ///
    /// The owning Operator, current coordinator, and current assignee can read
    /// the page while the Run is active. Legacy and expired text is absent.
    ///
    /// # Errors
    /// Returns an error for an invalid cursor, failed authorization, or a ledger read failure.
    pub async fn read_assignment_reports(
        &self,
        principal: &RunPrincipal,
        id: &RunId,
        assignment: &AssignmentId,
        after: i64,
    ) -> Result<AssignmentReportPage, ReadRunError> {
        if after < 0 {
            return Err(ReadRunError::InvalidCursor);
        }
        let (_, events) = self
            .read_projection(principal, id, RunIntent::ReadReports { assignment })
            .await?;
        let mut reports = events.into_iter().filter_map(|event| {
            if event.sequence <= after {
                return None;
            }
            match event.entry.event.transition {
                RunTransition::RecordReport {
                    assignment: ref id,
                    report,
                } if id == assignment => Some(AssignmentReportEntry {
                    sequence: event.sequence,
                    occurred_at: event.entry.occurred_at,
                    report,
                    body: None,
                }),
                _ => None,
            }
        });
        let mut entries: Vec<_> = reports.by_ref().take(INBOX_PAGE_SIZE).collect();
        let next_after = reports
            .next()
            .and_then(|_| entries.last().map(|entry| entry.sequence));
        let sequences: Vec<_> = entries.iter().map(|entry| entry.sequence).collect();
        let mut bodies = self
            .storage
            .read_report_bodies(id, &sequences)
            .await
            .map_err(LoadRunError::from)?;
        for entry in &mut entries {
            entry.body = bodies.remove(&entry.sequence);
        }
        Ok(AssignmentReportPage {
            entries,
            next_after,
        })
    }

    async fn read_projection(
        &self,
        principal: &RunPrincipal,
        id: &RunId,
        intent: RunIntent<'_>,
    ) -> Result<(Run, Vec<LedgerEvent>), ReadRunError> {
        principal.check_run_scope(id).map_err(LoadRunError::from)?;
        let events = self
            .storage
            .read_run_events(id)
            .await
            .map_err(LoadRunError::from)?;
        if events.is_empty() {
            return Err(ReadRunError::NotFound);
        }
        let history: Vec<_> = events
            .iter()
            .map(|event| event.entry.event.clone())
            .collect();
        let run = Run::replay(&history).map_err(LoadRunError::from)?;
        let intent = if intent == RunIntent::Status
            && matches!(principal, RunPrincipal::Member { .. })
            && run.has_late_delivery_receipts()
        {
            RunIntent::ReadLateDeliveryReceipts
        } else {
            intent
        };
        principal
            .authorize(&run, intent)
            .map_err(LoadRunError::from)?;
        Ok((run, events))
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
    let (assignment, _) = run.delivery_binding(delivery)?;
    Some(DeliveryDeferralNotice {
        delivery: delivery.clone(),
        assignment: assignment.clone(),
        reason,
        non_submission,
    })
}

fn delivery_abandonment(
    run: &Run,
    transition: &RunTransition,
) -> Option<DeliveryAbandonmentNotice> {
    let RunTransition::AbandonDeliveryInput {
        delivery, reason, ..
    } = transition
    else {
        return None;
    };
    let (assignment, _) = run.delivery_binding(delivery)?;
    Some(DeliveryAbandonmentNotice {
        delivery: delivery.clone(),
        assignment: assignment.clone(),
        detail: reason.clone(),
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
    let (assignment, _) = run.delivery_binding(delivery)?;
    Some(DeliveryPendingNotice {
        delivery: delivery.clone(),
        assignment: assignment.clone(),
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
    events: &'a [LedgerEvent],
    page: &[InboxEntry],
) -> HashMap<i64, Vec<&'a DeliveryId>> {
    let mut receipts: HashMap<_, Vec<_>> = page
        .iter()
        .filter(|entry| {
            matches!(
                entry.kind,
                InboxKind::AssignmentIssued | InboxKind::AssignmentHandedOver
            )
        })
        .map(|entry| (entry.sequence, Vec::new()))
        .collect();
    let mut notices = HashMap::new();
    // Registration belongs to the Assignment notice in effect at that point
    // in the ledger. A later handover gets its own notice and evidence.
    for event in events {
        match &event.entry.event.transition {
            RunTransition::IssueAssignment { assignment, .. } => {
                notices.insert(&assignment.id, event.sequence);
            }
            RunTransition::HandoverAssignment { assignment, .. }
            | RunTransition::SeatingHandover { assignment, .. } => {
                notices.insert(assignment, event.sequence);
            }
            RunTransition::RegisterDelivery {
                delivery,
                assignment,
                ..
            } => {
                if !run.delivery_receipts(delivery).is_empty()
                    && let Some(sequence) = notices.get(assignment)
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
    if let RunTransition::CancelAssignment { assignment, reason } = transition {
        let work = run.assignment(assignment)?;
        if is_coordinator || &work.assignment().member == recipient {
            return Some(InboxEntry {
                sequence: event.sequence,
                assignment: assignment.clone(),
                kind: InboxKind::AssignmentCanceled,
                command_id: event.entry.command_id.clone(),
                summary: String::new(),
                touching: Vec::new(),
                acceptance: Vec::new(),
                delivery_deferral: None,
                pending_delivery: None,
                delivery_abandonment: None,
                assignment_cancellation: Some(AssignmentCancellation {
                    assignment: assignment.clone(),
                    reason: reason.clone(),
                }),
                delivery_receipts: Vec::new(),
            });
        }
    }
    if is_coordinator {
        let deferred = delivery_deferral(run, transition);
        let pending = delivery_pending(run, transition);
        let abandoned = delivery_abandonment(run, transition);
        let entry = deferred
            .as_ref()
            .map(|notice| (&notice.assignment, InboxKind::DeliveryDeferred))
            .or_else(|| {
                pending
                    .as_ref()
                    .map(|notice| (&notice.assignment, InboxKind::DeliveryPending))
            })
            .or_else(|| {
                abandoned
                    .as_ref()
                    .map(|notice| (&notice.assignment, InboxKind::DeliveryAbandoned))
            });
        if let Some((assignment, kind)) = entry {
            return Some(InboxEntry {
                sequence: event.sequence,
                assignment: assignment.clone(),
                kind,
                command_id: event.entry.command_id.clone(),
                summary: String::new(),
                touching: Vec::new(),
                acceptance: Vec::new(),
                delivery_deferral: deferred,
                pending_delivery: pending,
                delivery_abandonment: abandoned,
                assignment_cancellation: None,
                delivery_receipts: Vec::new(),
            });
        }
    }
    let (assignment, kind) = match &event.entry.event.transition {
        RunTransition::IssueAssignment { assignment, .. } if &assignment.member == recipient => {
            (&assignment.id, InboxKind::AssignmentIssued)
        }
        RunTransition::HandoverAssignment {
            assignment,
            successor,
            ..
        }
        | RunTransition::SeatingHandover {
            assignment,
            successor,
            ..
        } if successor == recipient => (assignment, InboxKind::AssignmentHandedOver),
        _ => return None,
    };
    let state = run.assignment(assignment)?;
    let work = state.assignment();
    let assignment_cancellation = if is_coordinator || &work.member == recipient {
        state
            .cancellation_reason()
            .map(|reason| AssignmentCancellation {
                assignment: assignment.clone(),
                reason: reason.to_owned(),
            })
    } else {
        None
    };
    Some(InboxEntry {
        sequence: event.sequence,
        assignment: assignment.clone(),
        kind,
        command_id: event.entry.command_id.clone(),
        summary: work.summary.clone(),
        touching: work.touching.clone(),
        acceptance: work.acceptance.clone(),
        delivery_deferral: None,
        pending_delivery: None,
        delivery_abandonment: None,
        assignment_cancellation,
        delivery_receipts: Vec::new(),
    })
}
