//! Bounded projections of committed Run events.

use azami_formation::{AssignmentId, MemberId, Report, Run, RunId, RunTransition};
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
    pub ledger_sequence: i64,
}

/// The recorded lifecycle fact that placed work in a Member's inbox.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InboxKind {
    AssignmentIssued,
    AssignmentHandedOver,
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
            .into_iter()
            .filter(|event| event.sequence > after)
            .filter_map(|event| inbox_entry(&run, event, recipient));
        let page: Vec<_> = entries.by_ref().take(INBOX_PAGE_SIZE).collect();
        let next_after = entries
            .next()
            .and_then(|_| page.last().map(|entry| entry.sequence));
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
        principal
            .authorize(&run, intent)
            .map_err(LoadRunError::from)?;
        Ok((run, events))
    }
}

fn inbox_entry(run: &Run, event: LedgerEvent, recipient: &MemberId) -> Option<InboxEntry> {
    let (assignment, kind) = match event.entry.event.transition {
        RunTransition::IssueAssignment { assignment, .. } if &assignment.member == recipient => {
            (assignment.id, InboxKind::AssignmentIssued)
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
        } if &successor == recipient => (assignment, InboxKind::AssignmentHandedOver),
        _ => return None,
    };
    let work = run.assignment(&assignment)?.assignment();
    Some(InboxEntry {
        sequence: event.sequence,
        assignment,
        kind,
        command_id: event.entry.command_id,
        summary: work.summary.clone(),
        touching: work.touching.clone(),
        acceptance: work.acceptance.clone(),
    })
}
