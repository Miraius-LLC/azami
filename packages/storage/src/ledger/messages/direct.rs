//! Waiting deliveries joined to their recipient's current pane.
pub(in crate::ledger) mod socket_start;
use super::*;
use crate::ledger::{POSTGRES_DATABASE_TIME, SQLITE_DATABASE_TIME};
use azami_formation::{DeliveryDeferralReason, DeliveryId, SeatingActor};
use message_notices::{
    CODEX_PICKUP_UNCONFIRMED, LEGACY_EXPIRED_UNCONFIRMED, direct_waiting_after_legacy_expiry,
};
use std::collections::{HashMap, HashSet};

pub(in crate::ledger) mod first_input;
pub(in crate::ledger) mod reason;
#[cfg(test)]
mod waiting_tests;
mod window_notices;
pub(in crate::ledger) use window_notices::read_window_notice_status;
pub use window_notices::{WindowNoticeStatus, WindowTaskNoticeBatch, WindowTaskNoticeRenderer};

/// The short retry after a Message was refused before input.
pub const AGENT_UNAVAILABLE_RETRY_MS: u32 = 250;

#[derive(sqlx::FromRow)]
#[cfg_attr(test, derive(Debug, PartialEq, Eq))]
struct WaitingRow {
    delivery_id: String,
    team_id: String,
    member_id: String,
    pane_id: String,
    window_id: Option<String>,
    placement_event_id: String,
    kind: String,
    command_id: String,
    source_team: String,
    source_member: String,
    announcement: i32,
    body: Option<Vec<u8>>,
    notice_body: Option<String>,
    report_body: Option<String>,
    report_event: Option<String>,
    unscoped_report_session: Option<String>,
    team_start: Option<String>,
    original_team: Option<String>,
    original_member: Option<String>,
    original_team_name: Option<String>,
    sender_team_name: Option<String>,
    written_ms: Option<i64>,
    original_unknown: Option<bool>,
    legacy_expiry_waiting: bool,
    original_body_expired: bool,
    original_delivered: Option<bool>,
    first_input_notice: bool,
    require_loaded_codex: bool,
    waiting_for_codex_load: bool,
    message_needs_reconciliation: bool,
    offered: bool,
    agent_unavailable_ms: Option<i64>,
    expires_ms: Option<i64>,
}

/// A waiting direct delivery for a currently seated recipient.
pub struct DirectMessage {
    pub delivery_id: String,
    pub recipient: MessageEndpoint,
    pub pane_id: String,
    pub window_id: Option<String>,
    pub placement_event_id: String,
    pub message_id: String,
    pub source_team: String,
    pub source_member: String,
    pub announcement: bool,
    pub body: String,
    pub report: Option<DirectReport>,
    pub notice: Option<DirectDeliveryNotice>,
    pub socket_start_notice: Option<(Option<String>, String, bool)>,
    pub first_input_notice: bool,
    pub require_loaded_codex: bool,
    pub waiting_for_codex_load: bool,
    pub message_needs_reconciliation: bool,
    /// Its input was already offered and may have arrived.
    pub offered: bool,
    pub agent_unavailable_ms: Option<i64>,
    pub expires_ms: Option<i64>,
}

/// The recorded notice and original delivery facts available to presentation.
pub struct DirectDeliveryNotice {
    pub language: Option<String>,
    pub recipient_team: String,
    pub recipient_member: String,
    pub sender_team: String,
    pub sender_member: String,
    pub written_ms: i64,
    pub report: bool,
    pub excerpt: String,
    pub reason: String,
    pub issue: Option<DeliveryIssue>,
    pub input_unknown: bool,
    pub delivered: bool,
}

/// Prefix for the sender notice associated with a direct delivery ID.
pub const NON_DELIVERY_PREFIX: &str = "non-delivery:";
const TASK_FAILURE_PREFIX: &str = "non-delivery:task-notice:";
const FIRST_INPUT_NOTICE: &str = "first-input:";
const NON_DELIVERY_REASON: &str = " is waiting. It could not reach the recipient's window: ";
const NON_DELIVERY_EXPIRED: &str = ": ";
const NON_DELIVERY_UNCONFIRMED: &str = ": delivery could not be confirmed. ";
const NON_DELIVERY_STATUS_HINT: &str = " Check azami message list for the latest status.";
// Earlier Ledger rows contain the complete notice, including the old spelling.
const RETAINED_NON_DELIVERY_STATUS_HINT: &str =
    " Check azami message list --sent for the latest status.";

pub(super) const CLOSING_NOTICE_COMMAND_PREFIX: &str = "team-close-notice:";

/// Whether this Delivery addresses a frozen closure destination.
pub fn is_closing_notice(delivery: &str) -> bool {
    delivery
        .strip_prefix("delivery:message:")
        .is_some_and(|command| command.starts_with(CLOSING_NOTICE_COMMAND_PREFIX))
}

#[derive(serde::Deserialize, serde::Serialize)]
pub(super) struct ClosingNoticeTarget {
    pub node_id: String,
    pub pane_id: String,
    pub session_id: String,
    pub window_id: Option<String>,
    pub placement_event_id: String,
}

async fn closing_notice_target(
    tx: &mut LedgerTransaction,
    delivery: &str,
) -> Result<Option<ClosingNoticeTarget>, MessageError> {
    if !is_closing_notice(delivery) {
        return Ok(None);
    }
    let intent = query!(tx, |conn| {
        sqlx::query_scalar::<_, String>(
            "SELECT m.intent FROM azami_direct_deliveries d
             JOIN azami_messages m ON m.sequence = d.message_sequence
             WHERE d.delivery_id = $1",
        )
        .bind(delivery)
        .fetch_optional(conn)
    })?;
    intent
        .map(|intent| serde_json::from_str(&intent).map_err(|_| MessageError::Storage))
        .transpose()
}

/// Metadata for rendering the Report header at dispatch.
pub struct DirectReport {
    pub task: String,
    pub kind: azami_formation::ReportKind,
    /// The original pane had only this seat in the waiting-delivery snapshot.
    pub unscoped_session: Option<String>,
    pub language: Option<String>,
}

/// The readable deliveries and row-local failures from a successful query.
#[derive(Default)]
pub struct WaitingDirectMessages {
    pub ready: Vec<DirectMessage>,
    pub malformed: Vec<MalformedDirectDelivery>,
    pub as_of_ms: i64,
}

/// A waiting delivery that could not be decoded.
pub struct MalformedDirectDelivery {
    pub delivery_id: String,
    pub error: DirectDeliveryDecodeError,
}

#[derive(Debug, thiserror::Error)]
pub enum DirectDeliveryDecodeError {
    #[error("missing or invalid Report Event")]
    ReportEvent,
    #[error("missing delivery body")]
    MissingBody,
    #[error("delivery body is not UTF-8")]
    InvalidUtf8,
}

impl WaitingRow {
    fn into_message(mut self) -> Result<DirectMessage, MalformedDirectDelivery> {
        let notice = self.delivery_notice();
        let socket_start_notice = self.delivery_id.starts_with(socket_start::PREFIX).then(|| {
            let task = self.report_event.is_some()
                && !self
                    .delivery_id
                    .starts_with("start-unconfirmed:delivery:report:");
            (self.communication_language(), self.command_id.clone(), task)
        });
        let (body, report) = match self.read_content() {
            Ok(content) => content,
            Err(error) => {
                return Err(MalformedDirectDelivery {
                    delivery_id: self.delivery_id,
                    error,
                });
            }
        };
        let is_notice = self.kind == "non_delivery";
        Ok(DirectMessage {
            message_id: if is_notice || report.is_some() {
                self.delivery_id.clone()
            } else {
                message_id(&self.command_id)
            },
            delivery_id: self.delivery_id,
            recipient: MessageEndpoint {
                team: RunId(self.team_id),
                member: MemberId(self.member_id),
            },
            pane_id: self.pane_id,
            window_id: self.window_id,
            placement_event_id: self.placement_event_id,
            source_team: if is_notice {
                String::new()
            } else {
                self.source_team
            },
            source_member: if is_notice {
                String::new()
            } else {
                self.source_member
            },
            announcement: !is_notice && self.announcement != 0,
            body,
            report,
            notice,
            socket_start_notice,
            first_input_notice: self.first_input_notice,
            require_loaded_codex: self.require_loaded_codex,
            waiting_for_codex_load: self.waiting_for_codex_load,
            message_needs_reconciliation: self.message_needs_reconciliation,
            offered: self.offered,
            agent_unavailable_ms: self.agent_unavailable_ms,
            expires_ms: self.expires_ms,
        })
    }

    fn communication_language(&self) -> Option<String> {
        match crate::ledger::v1::decode(self.team_start.as_deref()?).ok()? {
            RunTransition::StartWithSeating {
                communication_tag, ..
            } => communication_tag,
            _ => None,
        }
    }

    fn delivery_notice(&self) -> Option<DirectDeliveryNotice> {
        let original_id = self.delivery_id.strip_prefix(NON_DELIVERY_PREFIX)?;
        let report = self.report_event.is_some();
        let kind = if report { "Report " } else { "Message " };
        // This text is the original reason snapshot, even when a later attempt
        // changes the delivery row. Leave older or unrecognized text readable.
        let message = self
            .notice_body
            .as_deref()?
            .strip_prefix(kind)?
            .strip_prefix(original_id)?;
        let reason = message
            .strip_prefix(NON_DELIVERY_REASON)
            .or_else(|| {
                let unconfirmed = message.strip_prefix(NON_DELIVERY_UNCONFIRMED)?;
                unconfirmed
                    .strip_suffix(NON_DELIVERY_STATUS_HINT)
                    .or_else(|| unconfirmed.strip_suffix(RETAINED_NON_DELIVERY_STATUS_HINT))
            })
            .or_else(|| {
                let text = message.strip_prefix(NON_DELIVERY_EXPIRED)?;
                [CODEX_PICKUP_UNCONFIRMED, DELIVERY_BODY_EXPIRED]
                    .into_iter()
                    .find(|&reason| text.starts_with(reason))
            })?;
        let legacy_unconfirmed = !report
            && !self.legacy_expiry_waiting
            && matches!(reason, LEGACY_EXPIRED_UNCONFIRMED | DELIVERY_BODY_EXPIRED);
        let reason = if self.original_body_expired
            && matches!(reason, reason::CODEX_THREAD_MISSING | CODEX_HOLD_EXPIRED)
        {
            CODEX_HOLD_EXPIRED
        } else if self.original_body_expired && reason != CODEX_PICKUP_UNCONFIRMED {
            DELIVERY_BODY_EXPIRED
        } else if reason == LEGACY_EXPIRED_UNCONFIRMED && self.legacy_expiry_waiting {
            LEGACY_EXPIRED_WAITING
        } else {
            reason
        };
        let issue = DeliveryIssue::from_legacy_reason(reason);
        let body = if self.original_body_expired {
            None
        } else if report {
            self.report_body.as_deref()
        } else {
            self.body
                .as_deref()
                .and_then(|body| std::str::from_utf8(body).ok())
        };
        Some(DirectDeliveryNotice {
            language: self.communication_language(),
            recipient_team: self
                .original_team_name
                .clone()
                .or_else(|| self.original_team.clone())?,
            recipient_member: self.original_member.clone()?,
            sender_team: self
                .sender_team_name
                .as_ref()
                .unwrap_or(&self.team_id)
                .clone(),
            sender_member: self.member_id.clone(),
            written_ms: self.written_ms?,
            report,
            excerpt: body
                .unwrap_or_default()
                .split(['\r', '\n', '\u{0085}', '\u{2028}', '\u{2029}'])
                .next()
                .unwrap_or_default()
                .chars()
                .take(81)
                .collect(),
            reason: reason::display(reason).to_owned(),
            issue,
            input_unknown: issue != Some(DeliveryIssue::CodexAwaitingPickup)
                && (self.original_unknown.unwrap_or(true) || legacy_unconfirmed),
            delivered: self.original_delivered.unwrap_or(false),
        })
    }

    fn read_content(
        &mut self,
    ) -> Result<(String, Option<DirectReport>), DirectDeliveryDecodeError> {
        use DirectDeliveryDecodeError::{InvalidUtf8, MissingBody, ReportEvent};
        match self.kind.as_str() {
            "report" => {
                let event = self.report_event.as_deref().ok_or(ReportEvent)?;
                let (transition, _) =
                    crate::ledger::report_content::decode(event).map_err(|_| ReportEvent)?;
                let RunTransition::RecordReport { task, report } = transition else {
                    return Err(ReportEvent);
                };
                let language = self.communication_language();
                let body = self.report_body.take().ok_or(MissingBody)?;
                Ok((
                    body,
                    Some(DirectReport {
                        task: task.0,
                        kind: report.kind,
                        unscoped_session: self.unscoped_report_session.take(),
                        language,
                    }),
                ))
            }
            "non_delivery" if self.delivery_id.starts_with(socket_start::PREFIX) => {
                Ok((format!("Start unconfirmed ({})", self.delivery_id), None))
            }
            "non_delivery" => Ok((self.notice_body.take().ok_or(MissingBody)?, None)),
            _ => {
                let body = String::from_utf8(self.body.take().ok_or(MissingBody)?)
                    .map_err(|_| InvalidUtf8)?;
                Ok((body, None))
            }
        }
    }
}

pub(super) async fn register(
    tx: &mut LedgerWriteTx,
    sequence: i64,
    command: &str,
    recipient: &MessageEndpoint,
) -> Result<MessageNotice, MessageError> {
    execute!(tx, |conn| {
        sqlx::query(
            "INSERT INTO azami_direct_deliveries
                (delivery_id, kind, team_id, member_id, message_sequence)
             VALUES ($1, 'message', $2, $3, $4)",
        )
        .bind(format!("delivery:{}", message_id(command)))
        .bind(&recipient.team.0)
        .bind(&recipient.member.0)
        .bind(sequence)
        .execute(conn)
    })?;
    state(&mut tx.0, command)
        .await?
        .ok_or(MessageError::Storage)
}

pub(in crate::ledger) async fn register_report(
    tx: &mut LedgerWriteTx,
    run: &RunId,
    recipient: &MemberId,
    report: &azami_formation::Report,
    sequence: i64,
) -> Result<(), LedgerError> {
    execute!(tx, |conn| {
        sqlx::query(
            "INSERT INTO azami_direct_deliveries
                (delivery_id, kind, team_id, member_id, event_sequence)
             VALUES ($1, 'report', $2, $3, $4)",
        )
        .bind(format!("delivery:{}", report.id.0))
        .bind(&run.0)
        .bind(&recipient.0)
        .bind(sequence)
        .execute(conn)
    })
    .map_err(|_| LedgerError::Write)?;
    Ok(())
}

pub(in crate::ledger) async fn record_seating_window(
    tx: &mut LedgerWriteTx,
    team: &RunId,
    member: &MemberId,
    placement: &str,
    window: &str,
) -> Result<(), LedgerError> {
    execute!(tx, |conn| {
        sqlx::query(
            "UPDATE azami_delivery_seats SET window_id = $4
             WHERE team_id = $1 AND member_id = $2 AND placement_event_id = $3 AND window_id IS NULL",
        )
        .bind(&team.0)
        .bind(&member.0)
        .bind(placement)
        .bind(window)
        .execute(conn)
    }).map_err(|_| LedgerError::Write)?;
    Ok(())
}

pub(in crate::ledger) async fn register_task_failure(
    tx: &mut LedgerWriteTx,
    run: &Run,
    delivery: &DeliveryId,
    blocked_window: bool,
) -> Result<Option<MessageEndpoint>, LedgerError> {
    if blocked_window {
        if run.window_rebind_input_unconfirmed(delivery).is_none() {
            return Ok(None);
        }
        return register_task_failure_notice(tx, run, delivery, None, &delivery.0).await;
    }
    let Some(failure) = run.task_delivery_failure(delivery) else {
        return Ok(None);
    };
    // Each window can stop on its own, so an earlier notice must not hide this one.
    let stopped = (failure == azami_formation::TaskDeliveryFailure::NoticesExpired)
        .then_some(delivery.0.as_str());
    register_task_failure_notice(tx, run, delivery, stopped, "").await
}

/// Keep one notice per Task, or one per stopped delivery when `stopped` names it.
async fn register_task_failure_notice(
    tx: &mut LedgerWriteTx,
    run: &Run,
    delivery: &DeliveryId,
    stopped: Option<&str>,
    evidence: &str,
) -> Result<Option<MessageEndpoint>, LedgerError> {
    let Some((task, _)) = run.delivery_binding(delivery) else {
        return Ok(None);
    };
    let Some(coordinator) = run.occupant(&run.start_facts().definition.coordinator) else {
        return Ok(None);
    };
    let inserted = query!(tx, |conn| {
        sqlx::query_scalar::<_, String>(
            "INSERT INTO azami_direct_deliveries
                (delivery_id, kind, team_id, member_id, event_sequence, notice_body)
             SELECT $1, 'non_delivery', run_id, $4, sequence, $5
             FROM azami_ledger_events
             WHERE run_id = $2 AND assignment_id = $3 AND event_type = 'assignment_issued'
               AND NOT EXISTS (SELECT 1 FROM azami_delivery_references WHERE delivery_id = $1)
             ON CONFLICT (delivery_id) DO NOTHING RETURNING delivery_id",
        )
        .bind(format!(
            "{TASK_FAILURE_PREFIX}{}",
            stopped.unwrap_or(&task.0)
        ))
        .bind(&run.id().0)
        .bind(&task.0)
        .bind(&coordinator.0)
        .bind(evidence)
        .fetch_optional(conn)
    })
    .map_err(|_| LedgerError::Write)?;
    Ok(inserted.map(|_| MessageEndpoint {
        team: run.id().clone(),
        member: coordinator.clone(),
    }))
}

pub(in crate::ledger) async fn record_expired_message_input(
    tx: &mut LedgerWriteTx,
    delivery: &DeliveryId,
) -> Result<Option<MessageEndpoint>, MessageError> {
    execute!(tx, |conn| {
        sqlx::query(
            "UPDATE azami_message_notices SET state = 'expired'
             WHERE delivery_id = $1 AND state = 'admitted'",
        )
        .bind(&delivery.0)
        .execute(conn)
    })?;
    execute!(tx, |conn| {
        sqlx::query(
            "UPDATE azami_continuation_notices SET state = 'expired'
             WHERE delivery_id = $1 AND state = 'admitted'",
        )
        .bind(&delivery.0)
        .execute(conn)
    })?;
    let reason = reason::INPUT_UNCONFIRMED;
    let now = database_time_ms(tx).await?;
    let changed = execute!(tx, |conn| {
        sqlx::query(
            "UPDATE azami_direct_deliveries
             SET input_unknown = 1, reason = $2, outcome_ms = $3
             WHERE delivery_id = $1 AND kind = 'message' AND state = 'waiting'
               AND started_ms IS NULL AND input_unknown <> 2",
        )
        .bind(&delivery.0)
        .bind(reason)
        .bind(now)
        .execute(conn)
    })?;
    if changed == 0 {
        return Ok(None);
    }
    register_non_delivery(tx, &delivery.0, reason).await
}

fn first_task_input_unconfirmed(run: &Run, delivery: &DeliveryId) -> bool {
    run.delivery_has_open_assignment(delivery)
        && !run.delivery_has_current_assignment_report(delivery)
        && run.delivery_receipts(delivery).is_empty()
        && run.delivery_successor(delivery).is_none()
}

fn task_failure_body(
    team: &RunId,
    task: &azami_formation::Task,
    failure: azami_formation::TaskDeliveryFailure,
) -> String {
    use azami_formation::TaskDeliveryFailure as Failure;
    let quote = |value: &str| format!("'{}'", value.replace('\'', "'\\''"));
    let team = quote(&team.0);
    let next = match failure {
        Failure::BindingChanged | Failure::InvalidIdentity => format!(
            "azami member move --team={team} --member {} --help",
            quote(&task.member.0)
        ),
        Failure::UnsupportedRuntime | Failure::NoticesExpired => {
            format!("azami member list {team}")
        }
        Failure::PayloadTooLarge => {
            format!("azami task read --team={team} -- {}", quote(&task.id.0))
        }
    };
    let task = &task.id.0;
    let (english, japanese) = match failure {
        Failure::BindingChanged => (
            "The assignee's seated conversation changed.",
            "担当者の席の会話が変わりました。",
        ),
        Failure::InvalidIdentity => (
            "The assignee's conversation identity could not be verified.",
            "担当者の会話の識別情報を確認できませんでした。",
        ),
        Failure::UnsupportedRuntime => (
            "The assignee's Worker or agent does not support this delivery.",
            "担当者の Worker またはエージェントがこの配送に対応していません。",
        ),
        Failure::PayloadTooLarge => (
            "The Task message is too large for the assignee's delivery route.",
            "Task の本文が担当者の配送経路で扱える大きさを超えています。",
        ),
        Failure::NoticesExpired => (
            "The assignee's agent did not pick up the notice 3 times. Azami stopped sending it. Check the assignee's window, then create the Task again or move the assignee to another window.",
            "担当者のエージェントが、知らせを 3 回受け取りませんでした。自動の送り直しは止めました。担当者の窓を確認し、Task を作り直すか、担当者を別の窓へ移してください。",
        ),
    };
    format!(
        "Task {task} has not reached the assignee. {english}\nTask {task} は担当者にまだ届いていません。{japanese}\n{next}"
    )
}

pub(in crate::ledger) async fn moved_message_senders(
    tx: &mut LedgerTransaction,
    team: &RunId,
) -> Result<Vec<MessageEndpoint>, MessageError> {
    // Older moved-seat notices carry the original marker as a suffix. The
    // stored notice retains that marker while its structured display can change.
    let rows = query!(tx, |conn| {
        sqlx::query_as::<_, (String, String)>(
            "SELECT DISTINCT n.team_id, n.member_id
                 FROM azami_direct_deliveries d
                 JOIN azami_direct_deliveries n ON n.delivery_id = $2 || d.delivery_id
                 WHERE d.team_id = $1 AND d.state = 'waiting' AND n.state = 'waiting'
                   AND ((d.kind = 'message'
                     AND (d.reason = $3 OR (d.reason = $4 AND n.notice_body LIKE '%' || $3)))
                     OR (d.kind = 'report' AND d.offer_route = 'direct' AND d.input_unknown <> 2))",
        )
        .bind(&team.0)
        .bind(NON_DELIVERY_PREFIX)
        .bind(reason::SEAT_MOVED)
        .bind(reason::CODEX_THREAD_MISSING)
        .fetch_all(conn)
    })?;
    Ok(rows
        .into_iter()
        .map(|(team, member)| MessageEndpoint {
            team: RunId(team),
            member: MemberId(member),
        })
        .collect())
}

/// Tell the authors of Reports whose input was in progress at a window the recipient left.
/// `include_former` also covers Reports still addressed to an earlier coordinator.
async fn notify_reports_in_progress(
    tx: &mut LedgerWriteTx,
    team: &RunId,
    recipient: &MemberId,
    include_former: bool,
) -> Result<Vec<MessageEndpoint>, LedgerError> {
    let cutoff = crate::ledger::report_content::retention_cutoff().ok_or(LedgerError::Write)?;
    let withheld = query!(tx, |conn| {
        sqlx::query_scalar::<_, String>(
            "SELECT d.delivery_id FROM azami_direct_deliveries d
             JOIN azami_ledger_events e ON e.sequence = d.event_sequence
             JOIN azami_report_content body ON body.event_sequence = e.sequence
             WHERE d.team_id = $1 AND d.kind = 'report' AND d.state = 'waiting'
               AND e.occurred_at > $2 AND d.started_ms IS NULL
               AND d.offer_route = 'direct' AND d.input_unknown <> 2
               AND (d.member_id = $3 OR $5)
               AND (d.member_id <> $3 OR NOT EXISTS (
                   SELECT 1 FROM azami_delivery_references r
                   JOIN azami_delivery_seats s ON s.team_id = d.team_id AND s.member_id = d.member_id
                     AND s.node_id = r.direct_node AND s.window_id = r.direct_window
                     AND s.session_id = r.direct_session
                   WHERE r.delivery_id = d.delivery_id AND r.direct_reference IS NOT NULL))
               AND NOT EXISTS (SELECT 1 FROM azami_direct_deliveries n
                   WHERE n.delivery_id = $4 || d.delivery_id)",
        )
        .bind(&team.0)
        .bind(cutoff)
        .bind(&recipient.0)
        .bind(NON_DELIVERY_PREFIX)
        .bind(include_former)
        .fetch_all(conn)
    }).map_err(|_| LedgerError::Write)?;
    let mut authors = Vec::new();
    for delivery in withheld {
        authors.extend(
            register_non_delivery(tx, &delivery, reason::SEAT_MOVED)
                .await
                .map_err(|_| LedgerError::Write)?,
        );
    }
    Ok(authors)
}

/// Move eligible Reports and Task failure notices under the coordinator's placement fence.
pub(in crate::ledger) async fn retarget_coordinator_deliveries(
    tx: &mut LedgerWriteTx,
    run: &Run,
) -> Result<(), LedgerError> {
    let Some(coordinator) = run.occupant(&run.start_facts().definition.coordinator) else {
        return Err(LedgerError::InvalidEvent);
    };
    let cutoff = crate::ledger::report_content::retention_cutoff().ok_or(LedgerError::Write)?;
    let now = database_time_ms(tx).await.map_err(|_| LedgerError::Write)?;
    notify_reports_in_progress(tx, run.id(), coordinator, true).await?;
    const MOVABLE: &str = "d.team_id = $1 AND d.state = 'waiting'
        AND (d.delivery_id NOT LIKE 'start-unconfirmed:%'
             OR d.offer_route IS NULL OR d.offer_route = 'socket_start_pending') AND (
        (e.occurred_at > $2 AND (
            (d.kind = 'report' AND d.started_ms IS NULL
                AND (d.input_unknown = 2 OR (d.input_unknown = 0 AND d.offer_route IS NULL))
                AND EXISTS (SELECT 1 FROM azami_report_content r WHERE r.event_sequence = e.sequence))
            OR (d.kind = 'non_delivery' AND e.event_type = 'assignment_issued')))
        OR (d.kind = 'message' AND d.started_ms IS NULL
            AND (d.input_unknown = 2 OR
                (d.input_unknown = 0 AND d.offer_route IS NULL AND d.outcome_ms IS NULL))
            AND EXISTS (SELECT 1 FROM azami_messages m WHERE m.sequence = d.message_sequence
                AND m.command_id LIKE 'window-task-notice:%' AND m.expires_ms > $3))
    )";
    let ids = format!(
        "SELECT d.delivery_id FROM azami_direct_deliveries d
         JOIN azami_ledger_events e ON e.sequence = COALESCE(d.event_sequence, d.message_sequence)
         WHERE {MOVABLE}"
    );
    // Keep the old digest reserved for a late hook after moving a known-unsubmitted offer.
    let references = format!(
        "UPDATE azami_delivery_references SET direct_reference = NULL
         WHERE direct_reference IS NOT NULL AND delivery_id IN ({ids})"
    );
    execute!(tx, |conn| {
        sqlx::query(sqlx::AssertSqlSafe(references.as_str()))
            .bind(&run.id().0)
            .bind(cutoff)
            .bind(now)
            .execute(conn)
    })
    .map_err(|_| LedgerError::Write)?;
    let deliveries = format!(
        "UPDATE azami_direct_deliveries
         SET member_id = $4,
             offer_route = CASE WHEN delivery_id LIKE 'start-unconfirmed:%' THEN offer_route END,
             reason = CASE WHEN delivery_id LIKE 'start-unconfirmed:%' THEN reason END,
             outcome_ms = CASE WHEN delivery_id LIKE 'start-unconfirmed:%' THEN outcome_ms END,
             input_unknown = 0
         WHERE delivery_id IN ({ids})"
    );
    execute!(tx, |conn| {
        sqlx::query(sqlx::AssertSqlSafe(deliveries.as_str()))
            .bind(&run.id().0)
            .bind(cutoff)
            .bind(now)
            .bind(&coordinator.0)
            .execute(conn)
    })
    .map_err(|_| LedgerError::Write)?;
    Ok(())
}

pub(super) async fn window(
    tx: &mut LedgerWriteTx,
    recipient: &MessageEndpoint,
) -> Result<Option<String>, MessageError> {
    query!(tx, |conn| {
        sqlx::query_scalar(
            "SELECT window_id FROM azami_delivery_seats
             WHERE team_id = $1 AND member_id = $2 AND window_id IS NOT NULL",
        )
        .bind(&recipient.team.0)
        .bind(&recipient.member.0)
        .fetch_optional(conn)
    })
}

pub(in crate::ledger) async fn has_waiting_message(
    tx: &mut LedgerWriteTx,
    team: &RunId,
    member: &MemberId,
    now: i64,
) -> Result<bool, LedgerError> {
    query!(tx, |conn| sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM azami_direct_deliveries d
         JOIN azami_messages m ON m.sequence = d.message_sequence
         WHERE d.team_id = $1 AND d.member_id = $2 AND d.kind = 'message'
           AND d.state = 'waiting' AND d.offer_route IS DISTINCT FROM 'retired'
           AND m.expires_ms > $3 AND m.body_swept = 0)"
    )
    .bind(&team.0)
    .bind(&member.0)
    .bind(now)
    .fetch_one(conn))
    .map_err(|_| LedgerError::Read)
}

pub const DIRECT_WINDOW_MISSING: &str = "The recipient's seated window is no longer available.";
pub const CODEX_QUEUED: &str = "codex_queued";
pub(super) const CODEX_RECONCILING: &str = "codex_reconciling";
// input_unknown is 0 without evidence, 1 for uncertain input, and 2 when
// a Worker has finished trying and confirmed it never submitted.
// Earlier builds read any nonzero value as uncertain.

pub enum DirectMessageOutcome<'a> {
    BeforeInput(Option<&'a str>),
    CodexStillNotLoaded,
    HandedOff,
    /// A positive outcome with the exact reference of the authenticated live offer.
    HandedOffWithOfferReference,
    SocketHandoff(&'a str),
    OwnedMessageReceived,
    CodexQueued,
    CodexAwaitingPickup,
    NotHandedOff(&'a str),
    BeforeClaudeRebind,
    ReportNotSubmitted(&'a str),
    ReconcilingCodex,
    InputUnknown(&'a str),
}

/// The verification source for the window in a live direct delivery decision.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DirectWindowKind {
    Adapter,
    NativeTerminal,
}

pub(in crate::ledger) async fn state(
    tx: &mut LedgerTransaction,
    command: &str,
) -> Result<Option<MessageNotice>, MessageError> {
    let delivery = format!("delivery:{}", message_id(command));
    let clock = match tx.connection() {
        LedgerConnection::Sqlite(_) => SQLITE_DATABASE_TIME,
        LedgerConnection::Postgres(_) => POSTGRES_DATABASE_TIME,
    };
    let sql = format!(
        "SELECT CASE WHEN d.offer_route = 'retired' THEN 'not_delivered'
                     WHEN d.state = 'waiting' AND s.session_id = '' THEN 'awaiting_first_turn' ELSE d.state END,
                    (m.body_swept = 1 OR m.expires_ms <= ({clock})), d.started_ms IS NOT NULL,
                    d.input_unknown = 1 OR (d.input_unknown = 0 AND d.state = 'waiting'
                        AND COALESCE(d.offer_route = 'direct', FALSE) AND d.outcome_ms IS NOT NULL),
                    COALESCE(d.offer_route = 'direct', FALSE)
                        AND (d.outcome_ms IS NULL OR d.input_unknown = 1), s.node_id, s.window_id,
                    COALESCE(d.reason = 'codex_queued', FALSE),
                    COALESCE(d.reason = $2, FALSE), d.offer_route IS NULL AND d.input_unknown = 0
             FROM azami_direct_deliveries d JOIN azami_messages m ON m.sequence = d.message_sequence
             LEFT JOIN azami_delivery_seats s ON s.team_id = d.team_id AND s.member_id = d.member_id
             WHERE d.delivery_id = $1
               AND (d.state = 'handed_off' OR d.offer_route IN ('direct', 'retired') OR NOT EXISTS (
                   SELECT 1 FROM azami_message_notices n WHERE n.delivery_id = d.delivery_id
               ))"
    );
    let state = query!(tx, |conn| {
        sqlx::query_as::<
            _,
            (
                String,
                bool,
                bool,
                bool,
                bool,
                Option<String>,
                Option<String>,
                bool,
                bool,
                bool,
            ),
        >(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(&delivery)
        .bind(CODEX_RECONCILING)
        .fetch_optional(conn)
    })?;
    Ok(state.map(
        |(
            state,
            expired,
            started,
            unknown,
            unresolved,
            node,
            window,
            codex_queued,
            reconciling,
            unoffered,
        )| {
            let compatibility = match (state.as_str(), expired) {
                ("handed_off", _) => "received",
                ("not_delivered", _) => "suppressed",
                (_, true) => "expired",
                ("awaiting_first_turn", _) => "awaiting_first_turn",
                _ => "pending",
            };
            let stage = match (started, state.as_str(), unknown || unresolved, expired) {
                (true, _, _, _) => "started",
                (_, "handed_off" | "waiting", _, true) if codex_queued => "awaiting_confirmation",
                (_, "handed_off", _, _) => "handed_off",
                (_, "not_delivered", _, _) => "not_delivered",
                (_, _, _, false) if reconciling => "awaiting_confirmation",
                (_, "waiting", _, false) if codex_queued => "waiting",
                (_, _, true, _) | (_, _, _, true) => "unknown",
                _ => "waiting",
            };
            let unoffered = unoffered && stage == "waiting" && compatibility == "pending";
            MessageNotice::Direct {
                compatibility,
                stage,
                detail: (codex_queued
                    && matches!(stage, "handed_off" | "waiting" | "awaiting_confirmation"))
                .then_some(CODEX_QUEUED),
                unoffered_node: node.clone().filter(|_| unoffered),
                unoffered_window: window.filter(|_| unoffered),
                awaiting_outcome: node
                    .filter(|_| {
                        unresolved && !expired && !started && !codex_queued && state == "waiting"
                    })
                    .map(|node| (node, delivery)),
            }
        },
    ))
}

impl Storage {
    /// Read the window IDs of current seats on one Node.
    ///
    /// # Errors
    /// Returns a storage error if the seat projection cannot be read.
    pub async fn seated_window_ids(&self, node: &str) -> Result<HashSet<String>, MessageError> {
        let mut tx = self.begin_ledger_read().await?;
        let windows: Vec<String> = query!(&mut tx, |conn| {
            sqlx::query_scalar(
                "SELECT DISTINCT window_id FROM azami_delivery_seats
                 WHERE node_id = $1 AND window_id IS NOT NULL",
            )
            .bind(node)
            .fetch_all(conn)
        })?;
        tx.finish(Ok(())).await?;
        Ok(windows.into_iter().collect())
    }

    /// Find tracked placements that no longer hold a seat.
    ///
    /// # Errors
    /// Returns a storage error if placement history cannot be read.
    pub async fn retired_direct_placements(
        &self,
        placements: &HashSet<String>,
    ) -> Result<HashSet<String>, MessageError> {
        if placements.is_empty() {
            return Ok(HashSet::new());
        }
        let encoded = encode(placements)?;
        let mut read = self.begin_ledger_read().await?;
        macro_rules! retired_sql {
            ($ids:literal) => {
                concat!(
                    $ids,
                    " EXCEPT SELECT placement_event_id FROM azami_delivery_seats"
                )
            };
        }
        let result = match read.connection() {
            LedgerConnection::Sqlite(conn) => {
                sqlx::query_scalar(retired_sql!("SELECT value FROM json_each($1)"))
                    .bind(&encoded)
                    .fetch_all(conn)
                    .await
            }
            LedgerConnection::Postgres(conn) => {
                sqlx::query_scalar(retired_sql!(
                    "SELECT jsonb_array_elements_text($1::text::jsonb)"
                ))
                .bind(&encoded)
                .fetch_all(conn)
                .await
            }
        }
        .map(|rows: Vec<_>| rows.into_iter().collect())
        .map_err(|_| LedgerError::Read);
        read.finish(result).await.map_err(Into::into)
    }

    /// Read current placements for withdrawing stale direct offers after seating changes.
    ///
    /// # Errors
    /// Returns a storage error if the placement projection cannot be read.
    pub async fn direct_seats_for_team(
        &self,
        team: &RunId,
    ) -> Result<HashMap<String, (String, String, Option<String>, String)>, MessageError> {
        let mut read = self.begin_ledger_read().await?;
        let result = query!(&mut read, |conn| {
            sqlx::query_as::<_, (String, String, String, Option<String>, String)>(
                "SELECT member_id, node_id, pane_id, window_id, placement_event_id
                 FROM azami_delivery_seats WHERE team_id = $1",
            )
            .bind(&team.0)
            .fetch_all(conn)
        });
        read.finish(Ok(())).await?;
        Ok(result?
            .into_iter()
            .map(|(member, node, pane, window, placement)| {
                (member, (node, pane, window, placement))
            })
            .collect())
    }

    /// Read the recipient and offer state of each waiting coordinator delivery in the Team.
    ///
    /// # Errors
    /// Returns a storage error if the waiting rows cannot be read.
    pub async fn waiting_coordinator_deliveries(
        &self,
        team: &RunId,
    ) -> Result<HashMap<String, (String, bool)>, MessageError> {
        let mut read = self.begin_ledger_read().await?;
        let cutoff =
            crate::ledger::report_content::retention_cutoff().ok_or(MessageError::Storage)?;
        let result = async {
            let rows = query!(&mut read, |conn| {
                sqlx::query_as::<_, (String, String, bool, bool)>(
                    "SELECT d.delivery_id, d.member_id, d.offer_route IS NOT NULL, FALSE
                     FROM azami_direct_deliveries d
                     JOIN azami_ledger_events e ON e.sequence = d.event_sequence
                     WHERE d.team_id = $1 AND d.state = 'waiting' AND e.occurred_at > $2
                       AND ((d.kind = 'report' AND EXISTS (SELECT 1 FROM azami_report_content r
                             WHERE r.event_sequence = e.sequence))
                            OR (d.kind = 'non_delivery' AND e.event_type = 'assignment_issued'))
                     UNION ALL
                     SELECT d.delivery_id, d.member_id, d.offer_route IS NOT NULL, TRUE
                     FROM azami_direct_deliveries d
                     JOIN azami_messages m ON m.sequence = d.message_sequence
                     WHERE d.team_id = $1 AND d.state = 'waiting' AND d.kind = 'message'
                       AND m.command_id LIKE 'window-task-notice:%'",
                )
                .bind(&team.0)
                .bind(cutoff)
                .fetch_all(conn)
            })?;
            let current = if rows
                .iter()
                .any(|(_, _, _, is_window_notice)| *is_window_notice)
            {
                read.0.team_history(team).await?.and_then(|history| {
                    let run = history.run.as_deref()?;
                    if run.is_ended() {
                        None
                    } else {
                        run.occupant(&run.start_facts().definition.coordinator)
                            .cloned()
                    }
                })
            } else {
                None
            };
            Ok(rows
                .into_iter()
                .map(|(id, member, offered, is_window_notice)| {
                    let still_addressed = !is_window_notice
                        || current.as_ref().is_some_and(|current| current.0 == member);
                    (id, (member, offered && still_addressed))
                })
                .collect())
        }
        .await;
        read.finish(Ok(())).await?;
        result
    }

    /// Recognize a late start hook even after the Worker reconnects. The
    /// outcome can settle the delivery only while its window still holds the seat.
    /// If the write outcome is unknown, pass the resolved delivery ID to the
    /// caller so it can wake readers that check the durable state.
    ///
    /// # Errors
    /// Returns an error when a direct reference exists but its evidence does
    /// not identify the authenticated Worker and original conversation.
    pub async fn record_direct_start(
        &self,
        reference: &[u8; 32],
        node: &str,
        session: &str,
        credential: (&str, &[u8; 32]),
        observe_session: impl FnOnce(&str) -> Option<String> + Send,
    ) -> Result<Option<(String, bool)>, MessageError> {
        let mut read = self.begin_ledger_read().await?;
        let offered = query!(&mut read, |conn| {
            sqlx::query_as::<_, (String, String, String, String)>(
                "SELECT delivery_id, direct_node, direct_window, direct_session FROM azami_delivery_references
                 WHERE digest = $1 AND direct_reference IS NOT NULL",
            )
            .bind(reference.as_slice())
            .fetch_optional(conn)
        });
        read.finish(Ok(())).await?;
        let Some((delivery, offer_node, offer_window, offer_session)) = offered? else {
            return Ok(None);
        };
        let first_input = offer_session.is_empty();
        let matches = |observed: &str| {
            observed == session
                || serde_json::from_str::<[String; 3]>(observed)
                    .is_ok_and(|[_, _, value]| value == session)
        };
        let plain_claude = offer_session.starts_with(azami_formation::PlainClaudeSession::PREFIX);
        let original_session = if plain_claude {
            azami_formation::PlainClaudeSession::parse(&offer_session)
                .is_some_and(|binding| binding.conversation == session)
        } else {
            matches(&offer_session)
        };
        let rejection = if offer_node != node {
            Some("node_mismatch")
        } else if original_session {
            None
        } else if plain_claude || is_closing_notice(&delivery) {
            Some("session_mismatch")
        } else {
            match observe_session(&offer_window) {
                Some(observed) if matches(&observed) => None,
                Some(_) => Some("session_mismatch"),
                None if first_input => return Err(MessageError::OutcomeUnavailable),
                None => Some("current_session_unavailable"),
            }
        };
        if let Some(reason) = rejection {
            tracing::warn!(
                event = "delivery_receipt_rejected",
                stage = "direct_source",
                reason,
                delivery_id = %delivery,
            );
            return Err(MessageError::Source);
        }
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let result = async {
            crate::workers::require_worker_on_connection(
                tx.connection(),
                node,
                credential.0,
                credential.1,
            )
            .await?;
            let now = database_time_ms(&mut tx).await?;
            if first_input {
                let recorded = first_input::record_start(
                    &mut tx,
                    &delivery,
                    node,
                    &offer_window,
                    session,
                    reference,
                    now,
                )
                .await?;
                return Ok(recorded);
            }
            let notice = format!("{NON_DELIVERY_PREFIX}{delivery}");
            let found = query!(&mut tx, |conn| {
                sqlx::query_scalar::<_, Option<bool>>(
                    "UPDATE azami_direct_deliveries AS d
                     SET state = 'handed_off', started_ms = COALESCE(started_ms, $2),
                         outcome_ms = COALESCE(outcome_ms, $2), reason = NULL, input_unknown = 0
                     WHERE delivery_id = $1 AND offer_route = 'direct'
                       AND CASE WHEN $8 THEN $6
                                WHEN d.kind = 'message' AND d.state = 'waiting' AND d.input_unknown <> 2 THEN $6
                                WHEN d.kind IN ('message', 'report') AND EXISTS (SELECT 1 FROM azami_direct_deliveries n
                                    WHERE n.delivery_id = 'start-unconfirmed:' || d.delivery_id) THEN $6
                                ELSE EXISTS (SELECT 1 FROM azami_delivery_seats s
                           WHERE s.team_id = d.team_id AND s.member_id = d.member_id
                             AND s.node_id = $3 AND s.window_id = $4) END
                       AND EXISTS (SELECT 1 FROM azami_delivery_references r
                           WHERE r.delivery_id = d.delivery_id AND r.digest = $5
                             AND r.direct_reference IS NOT NULL)
                     RETURNING CASE WHEN kind IN ('message', 'report') THEN (
                         SELECT notice.offer_route IS NULL FROM azami_direct_deliveries notice
                         WHERE notice.delivery_id = $7 AND notice.state = 'waiting') END",
                )
                .bind(&delivery)
                .bind(now)
                .bind(node)
                .bind(&offer_window)
                .bind(reference.as_slice())
                .bind(original_session)
                .bind(&notice)
                .bind(is_closing_notice(&delivery))
                .fetch_optional(conn)
            })?;
            if found == Some(Some(true)) {
                suppress_unoffered_notice(&mut tx, &notice).await?;
            }
            if found.is_some() {
                socket_start::started(&mut tx, &delivery).await?;
            }
            Ok(found.is_some())
        }
        .await;
        let result = finish(tx, result, true).await;
        #[cfg(any(test, feature = "test-fixtures"))]
        let result = if matches!(result, Ok(true))
            && self
                .lose_prepared_commit_ack
                .swap(false, std::sync::atomic::Ordering::AcqRel)
        {
            Err(MessageError::CommitUnknown)
        } else {
            result
        };
        result.map(|recorded| Some((delivery, recorded)))
    }

    /// Claim a direct offer and return its reference and retransmission flag.
    ///
    /// # Errors
    /// Returns a storage error if the offer cannot be claimed.
    pub async fn claim_direct_offer(
        &self,
        delivery: &str,
        node: &str,
        window: &str,
        session: &str,
        member: &MemberId,
        preferred_reference: &str,
    ) -> Result<Option<(String, bool)>, MessageError> {
        self.claim_direct_offer_with_body(
            delivery,
            node,
            (None, window, session),
            (member, DirectWindowKind::Adapter),
            preferred_reference,
            false,
        )
        .await
        .map(|claim| claim.map(|(reference, retry, _, _)| (reference, retry)))
    }

    /// Pin a waiting row to direct delivery and register its hook reference
    /// before sending the offer. An already reserved legacy offer keeps its route.
    /// The observed session must match the current placement before offering a body.
    /// A reconciliation-only claim may reuse a Message's unresolved direct
    /// offer, but may not reserve a new input.
    ///
    /// # Errors
    /// Returns a storage error if the choice or the hook reference cannot commit.
    pub async fn claim_direct_offer_with_body(
        &self,
        delivery: &str,
        node: &str,
        (pane, window, session): (Option<&str>, &str, &str),
        (member, window_kind): (&MemberId, DirectWindowKind),
        preferred_reference: &str,
        reconciliation_only: bool,
    ) -> Result<Option<(String, bool, Option<String>, String)>, MessageError> {
        let socket_notice = delivery.strip_prefix(socket_start::PREFIX);
        let socket_task = socket_notice.filter(|original| {
            !original.starts_with("delivery:message:") && !original.starts_with("delivery:report:")
        });
        // Replay against one committed reader snapshot before taking the writer.
        let task_notice = if let Some(key) =
            delivery.strip_prefix(TASK_FAILURE_PREFIX).or(socket_task)
        {
            let mut read = self.begin_ledger_read().await?;
            let notice = query!(&mut read, |conn| {
                sqlx::query_as::<_, (String, String)>(
                    "SELECT team_id, COALESCE(notice_body, '') FROM azami_direct_deliveries
                     WHERE delivery_id = $1 AND state = 'waiting' AND member_id = $2",
                )
                .bind(delivery)
                .bind(&member.0)
                .fetch_optional(conn)
            })?;
            let Some((team, blocked_offer)) = notice else {
                read.finish(Ok(())).await?;
                return Ok(None);
            };
            let team = RunId(team);
            if self.must_replay(&team) {
                read.finish(Ok(())).await?;
                read = self.begin_team_history_read(Some(&team), None).await?;
            }
            let history = read
                .0
                .team_history(&team)
                .await?
                .ok_or(MessageError::Storage)?;
            read.finish(Ok(())).await?;
            let sequence = history.sequence();
            let run = history.projection()?;
            if run.occupant(&run.start_facts().definition.coordinator) != Some(member) {
                return Ok(None);
            }
            let stopped = DeliveryId(key.into());
            let (task, failure) = if let Some((task, _)) = run.delivery_binding(&stopped) {
                (task.clone(), run.task_delivery_failure(&stopped))
            } else {
                let task = azami_formation::TaskId(key.into());
                // A stopped delivery has its own notice.
                let failure = run.task_delivery_failure_reason(&task).filter(|failure| {
                    *failure != azami_formation::TaskDeliveryFailure::NoticesExpired
                });
                (task, failure)
            };
            let body = if let Some(original) = socket_task {
                run.delivery_has_open_assignment(&DeliveryId(original.into()))
                    .then(String::new)
            } else {
                run.task(&task).filter(|task| !task.is_closed()).and_then(|state| {
                if !blocked_offer.is_empty()
                    && let Some(unconfirmed) =
                        if let Some(original) = blocked_offer.strip_prefix(FIRST_INPUT_NOTICE) {
                            first_task_input_unconfirmed(run, &DeliveryId(original.into())).then_some(true)
                        } else {
                            run.window_rebind_input_unconfirmed(&DeliveryId(blocked_offer))
                        }
                {
                    return Some(if unconfirmed {
                        format!(
                            "Task {task}: delivery could not be confirmed. Check azami task list for the latest status.\nTask {task} の配送を確認できませんでした。最新の状態は azami task list で確認してください。",
                            task = task.0,
                        )
                    } else {
                        task_failure_body(&team, state.task(), azami_formation::TaskDeliveryFailure::BindingChanged)
                    });
                }
                failure.map(|failure| task_failure_body(&team, state.task(), failure))
                })
            };
            Some((team, sequence, body))
        } else {
            None
        };
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let mut inserted_task_notice = false;
        let result = async {
            if delivery.strip_prefix("delivery:message:")
                .is_some_and(|command| command.starts_with(window_notices::PREFIX))
            {
                let team = query!(&mut tx, |conn| {
                    sqlx::query_scalar::<_, String>(
                        "SELECT team_id FROM azami_direct_deliveries WHERE delivery_id = $1",
                    )
                    .bind(delivery)
                    .fetch_optional(conn)
                })?;
                let Some(team) = team else { return Ok(None) };
                let history = tx.0.current_writer_history(&RunId(team)).await?;
                let Some(run) = history.run.as_deref() else {
                    return Ok(None);
                };
                if run.is_ended() || run.occupant(&run.start_facts().definition.coordinator) != Some(member) {
                    return Ok(None);
                }
            }
            let now = database_time_ms(&mut tx).await?;

            let report_cutoff = crate::ledger::report_content::retention_cutoff()
                .ok_or(MessageError::Storage)?;
            let legacy_prefix = format!("message-notice-offer:{delivery}:");
            let next_prefix = format!("message-notice-offer:{delivery};");
            let task_body = if let Some((team, sequence, body)) = task_notice {
                let current = query!(&mut tx, |conn| {
                    sqlx::query_scalar::<_, i64>(
                        "SELECT sequence FROM azami_ledger_events WHERE run_id = $1
                         ORDER BY sequence DESC LIMIT 1",
                    )
                    .bind(&team.0).fetch_optional(conn)
                })?;
                if current != Some(sequence) {
                    // Let the existing dispatch retry obtain a new snapshot.
                    return Err(MessageError::OutcomeUnavailable);
                }
                let Some(body) = body else {
                    if let Some(original) = socket_notice {
                        socket_start::suppress(&mut tx, original).await?;
                        return Ok(None);
                    }
                    execute!(&mut tx, |conn| {
                        sqlx::query(
                            "DELETE FROM azami_direct_deliveries
                             WHERE delivery_id = $1 AND team_id = $2 AND member_id = $3
                               AND state = 'waiting'",
                        )
                        .bind(delivery).bind(&team.0).bind(&member.0).execute(conn)
                    })?;
                    return Ok(None);
                };
                socket_notice.is_none().then_some(body)
            } else {
                None
            };
            let closing_placement = if is_closing_notice(delivery) {
                let Some(target) = closing_notice_target(&mut tx.0, delivery).await? else {
                    return Ok(None);
                };
                if pane.is_none()
                    || target.node_id != node
                    || target.window_id.as_deref() != Some(window)
                    || target.session_id != session
                {
                    return Ok(None);
                }
                Some(target.placement_event_id)
            } else {
                None
            };
            let is_task_notice = task_body.is_some();
            let first_input_notice = if let Some(original) = delivery
                .strip_prefix(NON_DELIVERY_PREFIX)
                .filter(|original| original.starts_with("delivery:message:"))
            {
                query!(&mut tx, |conn| {
                    sqlx::query_scalar::<_, bool>(
                        "SELECT EXISTS (SELECT 1 FROM azami_direct_deliveries
                         WHERE delivery_id = $1 AND kind = 'message' AND offer_route = 'first_input')",
                    )
                    .bind(original).fetch_one(conn)
                })?
            } else {
                false
            };
            let placement = query!(&mut tx, |conn| {
                sqlx::query_scalar::<_, String>(
                    "UPDATE azami_direct_deliveries
                     SET offer_route = 'direct', outcome_ms = CASE WHEN delivery_id LIKE 'start-unconfirmed:%' THEN outcome_ms END,
                         reason = CASE WHEN (input_unknown = 2 AND reason IS DISTINCT FROM $11)
                                  OR (offer_route IS NULL AND reason = $19)
                                  THEN NULL ELSE reason END,
                         input_unknown = CASE
                             WHEN offer_route = 'direct' AND (outcome_ms IS NULL
                                  OR ((kind IN ('message', 'report') OR delivery_id LIKE 'start-unconfirmed:%' OR $17)
                                      AND input_unknown <> 2))
                             THEN 1
                             WHEN input_unknown = 2 THEN 0
                             ELSE input_unknown END
                     WHERE delivery_id = $1 AND state = 'waiting' AND member_id = $8
                       AND (NOT $18 OR (kind = 'message' AND offer_route = 'direct' AND input_unknown <> 2))
                       AND (delivery_id NOT LIKE 'start-unconfirmed:%' OR outcome_ms > $13)
                       AND (kind <> 'non_delivery' OR NOT EXISTS (
                           SELECT 1 FROM azami_direct_deliveries original
                           WHERE original.delivery_id = substr($1, $12) AND original.kind IN ('message', 'report')
                             AND (original.state = 'handed_off' OR original.started_ms IS NOT NULL)))
                       AND (offer_route = 'direct' OR (offer_route IS NULL
                         AND NOT EXISTS (SELECT 1 FROM azami_ledger_events
                             WHERE event_id >= $5 AND event_id < $6 AND causation_id = azami_direct_deliveries.delivery_id)
                         AND NOT EXISTS (SELECT 1 FROM azami_message_notices n
                             WHERE n.delivery_id = azami_direct_deliveries.delivery_id AND n.state = 'admitted')))
                       AND (CAST($15 AS TEXT) IS NOT NULL OR EXISTS (SELECT 1 FROM azami_delivery_seats s
                           WHERE s.team_id = azami_direct_deliveries.team_id AND s.member_id = azami_direct_deliveries.member_id
                             AND s.node_id = $2 AND s.window_id = $3
                             AND s.session_id <> ''
                             AND (NOT $14 OR s.session_id <> s.window_id)
                             AND s.session_id = $9))
                       AND ((kind NOT IN ('message', 'report') AND NOT $10
                             AND delivery_id NOT LIKE 'start-unconfirmed:%') OR offer_route IS DISTINCT FROM 'direct'
                         OR (input_unknown = 2 AND delivery_id NOT LIKE 'start-unconfirmed:%')
                         OR EXISTS (SELECT 1 FROM azami_delivery_references r
                             WHERE r.delivery_id = azami_direct_deliveries.delivery_id AND r.direct_node = $2
                               AND r.direct_window = $3 AND r.direct_session = $9
                               AND r.direct_reference IS NOT NULL))
                       AND (EXISTS (SELECT 1 FROM azami_messages m
                           WHERE m.sequence = azami_direct_deliveries.message_sequence AND m.expires_ms > $4)
                         OR (kind = 'non_delivery' AND delivery_id LIKE 'start-unconfirmed:%' AND outcome_ms > $13)
                         OR EXISTS (SELECT 1 FROM azami_report_content r
                           JOIN azami_ledger_events e ON e.sequence = r.event_sequence
                           WHERE r.event_sequence = azami_direct_deliveries.event_sequence AND e.occurred_at > $7)
                         OR (kind = 'non_delivery' AND EXISTS (SELECT 1 FROM azami_ledger_events e
                           WHERE e.sequence = azami_direct_deliveries.event_sequence AND e.event_type = 'assignment_issued'
                             AND e.occurred_at > $7))
                         OR (kind = 'non_delivery' AND EXISTS (
                           SELECT 1 FROM azami_messages m
                           JOIN azami_direct_deliveries original
                             ON original.delivery_id = substr(azami_direct_deliveries.delivery_id, $12)
                           WHERE m.sequence = azami_direct_deliveries.message_sequence AND m.expires_ms > $7
                             AND original.kind = 'message'
                             AND (original.reason = $11
                                  OR (original.reason = $16 AND azami_direct_deliveries.offer_route IS NULL)
                                  OR (original.offer_route IS DISTINCT FROM 'legacy'
                                      AND NOT EXISTS (SELECT 1 FROM azami_message_notices n
                                          WHERE n.delivery_id = original.delivery_id AND n.state = 'admitted'))))
                         ) OR (kind = 'non_delivery' AND EXISTS (
                           SELECT 1 FROM azami_ledger_events e
                           WHERE e.sequence = azami_direct_deliveries.event_sequence
                             AND e.event_type = 'assignment_reported' AND e.occurred_at > $13)))
                     RETURNING COALESCE(CAST($15 AS TEXT), (SELECT s.placement_event_id FROM azami_delivery_seats s
                         WHERE s.team_id = azami_direct_deliveries.team_id
                           AND s.member_id = azami_direct_deliveries.member_id))",
                )
                .bind(delivery).bind(node).bind(window).bind(now)
                .bind(&legacy_prefix).bind(&next_prefix).bind(report_cutoff).bind(&member.0)
                .bind(session).bind(is_task_notice || first_input_notice).bind(reason::CODEX_THREAD_MISSING)
                .bind(i32::try_from(NON_DELIVERY_PREFIX.len() + 1).expect("short notice prefix"))
                .bind(report_cutoff - crate::ledger::report_content::REPORT_RETENTION_MS)
                .bind(window_kind == DirectWindowKind::NativeTerminal)
                .bind(closing_placement.as_deref())
                .bind(reason::INPUT_UNCONFIRMED)
                .bind(first_input_notice)
                .bind(reconciliation_only)
                .bind(reason::WINDOW_MISSING)
                .fetch_optional(conn)
            })?;
            let Some(placement) = placement else {
                execute!(&mut tx, |conn| {
                    sqlx::query(
                        "UPDATE azami_direct_deliveries AS d SET offer_route = 'legacy'
                         WHERE d.delivery_id = $1 AND d.offer_route IS NULL
                           AND EXISTS (SELECT 1 FROM azami_ledger_events
                               WHERE event_id >= $2 AND event_id < $3
                                 AND causation_id = d.delivery_id)",
                    )
                    .bind(delivery).bind(legacy_prefix).bind(next_prefix).execute(conn)
                })?;
                return Ok(None);
            };
            execute!(&mut tx, |conn| {
                sqlx::query(
                    "UPDATE azami_message_notices SET state = 'suppressed'
                     WHERE delivery_id = $1 AND state = 'pending'",
                )
                .bind(delivery).execute(conn)
            })?;
            let existing = query!(&mut tx, |conn| {
                sqlx::query_as::<_, (String, bool)>(
                    "SELECT direct_reference, (d.kind NOT IN ('message', 'report') AND NOT $5) OR d.input_unknown <> 0
                     FROM azami_delivery_references r JOIN azami_direct_deliveries d USING (delivery_id)
                     WHERE r.delivery_id = $1 AND direct_node = $2 AND direct_window = $3
                       AND direct_session = $4
                       AND direct_reference IS NOT NULL",
                )
                .bind(delivery).bind(node).bind(window).bind(session)
                .bind(is_task_notice || socket_notice.is_some() || first_input_notice).fetch_optional(conn)
            })?;
            if let Some((reference, retry)) = existing {
                return Ok(Some((reference, retry, task_body, placement)));
            }
            let reference = register_direct_reference(
                &mut tx, (delivery, delivery), (node, window, session), Some(preferred_reference)
            ).await?;
            inserted_task_notice = is_task_notice || socket_notice.is_some() || first_input_notice;
            Ok(Some((reference, false, task_body, placement)))
        }
        .await;
        let claim = match result {
            Ok(claim) => claim,
            Err(error) => return finish(tx, Err(error), true).await,
        };
        let committed = finish(tx, Ok(()), true).await;
        #[cfg(any(test, feature = "test-fixtures"))]
        let committed = if committed.is_ok()
            && inserted_task_notice
            && self
                .lose_prepared_commit_ack
                .swap(false, std::sync::atomic::Ordering::AcqRel)
        {
            Err(MessageError::CommitUnknown)
        } else {
            committed
        };
        if matches!(committed, Err(MessageError::CommitUnknown))
            && inserted_task_notice
            && let Some((reference, _, _, placement)) = &claim
            && let Ok(mut read) = self.begin_ledger_read().await
        {
            // The caller still owns the dispatch gate and has not seen this
            // reference. Recover only the first claim created by this attempt.
            let found = query!(&mut read, |conn| {
                sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS (
                         SELECT 1 FROM azami_direct_deliveries d
                         JOIN azami_delivery_references r USING (delivery_id)
                         JOIN azami_delivery_seats s USING (team_id, member_id)
                         WHERE d.delivery_id = $1 AND d.state = 'waiting'
                           AND d.offer_route = 'direct'
                           AND (d.outcome_ms IS NULL OR d.delivery_id LIKE 'start-unconfirmed:%')
                           AND d.input_unknown = 0 AND r.direct_reference = $2
                           AND r.direct_node = $3 AND r.direct_window = $4 AND r.direct_session = $5
                           AND s.node_id = $3 AND s.window_id = $4 AND s.session_id = $5
                           AND s.placement_event_id = $6)",
                )
                .bind(delivery)
                .bind(reference)
                .bind(node)
                .bind(window)
                .bind(session)
                .bind(placement)
                .fetch_one(conn)
            });
            let read_finished = read.finish(Ok(())).await.is_ok();
            if matches!(found, Ok(true)) && read_finished {
                return Ok(claim);
            }
        }
        committed?;
        Ok(claim)
    }

    /// Record that the Server could not enqueue this fresh direct offer.
    /// A later claim, receipt, or seat change takes precedence.
    ///
    /// # Errors
    /// Returns a storage error if the outcome cannot be recorded.
    pub async fn record_unsent_direct_claim(
        &self,
        (delivery, reference): (&str, &str),
        (node, window, session, placement): (&str, &str, &str, &str),
    ) -> Result<(), MessageError> {
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let result = async {
            let now = database_time_ms(&mut tx).await?;
            execute!(&mut tx, |conn| {
                sqlx::query(
                    "UPDATE azami_direct_deliveries AS d SET input_unknown = 2,
                     outcome_ms = CASE WHEN d.delivery_id LIKE 'start-unconfirmed:%' THEN d.outcome_ms ELSE $7 END
                     WHERE d.delivery_id = $1 AND (d.kind IN ('message', 'report') OR d.delivery_id LIKE 'start-unconfirmed:%'
                       OR (d.kind = 'non_delivery' AND EXISTS (SELECT 1 FROM azami_direct_deliveries original
                           WHERE original.delivery_id = substr(d.delivery_id, $8)
                             AND original.kind = 'message' AND original.offer_route = 'first_input')))
                       AND d.state = 'waiting' AND d.offer_route = 'direct'
                       AND d.input_unknown = 0 AND d.started_ms IS NULL
                       AND (d.outcome_ms IS NULL OR d.delivery_id LIKE 'start-unconfirmed:%')
                       AND EXISTS (
                           SELECT 1 FROM azami_delivery_references r
                           JOIN azami_delivery_seats s ON s.team_id = d.team_id AND s.member_id = d.member_id
                           WHERE r.delivery_id = d.delivery_id AND r.direct_reference = $2
                             AND r.direct_node = $3 AND r.direct_window = $4 AND r.direct_session = $5
                             AND s.node_id = $3 AND s.window_id = $4 AND s.session_id = $5
                             AND s.placement_event_id = $6)",
                )
                .bind(delivery).bind(reference).bind(node).bind(window)
                .bind(session).bind(placement).bind(now)
                .bind(i32::try_from(NON_DELIVERY_PREFIX.len() + 1).expect("short notice prefix"))
                .execute(conn)
            })?;
            Ok(())
        }
        .await;
        finish(tx, result, true).await
    }

    /// Queue a sender notice after the authenticated legacy route records a deferral.
    ///
    /// # Errors
    /// Returns a Storage error if the sender notice cannot be queued.
    pub async fn record_legacy_delivery_failure(
        &self,
        delivery: &DeliveryId,
        reason: DeliveryDeferralReason,
    ) -> Result<Option<MessageEndpoint>, MessageError> {
        let Some(explanation) = legacy_deferral_explanation(reason) else {
            return Ok(None);
        };
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let result = suppress_failed_legacy_notice(&mut tx, delivery, explanation)
            .await
            .map(|(_, sender)| sender);
        finish(tx, result, true).await
    }

    /// Record verified windows only for the newly committed placements.
    ///
    /// # Errors
    /// Returns a storage error if the seat projection cannot be updated.
    pub async fn remember_seating_windows(
        &self,
        team: &RunId,
        windows: &[(MemberId, String, String)],
    ) -> Result<(), MessageError> {
        if windows.is_empty() {
            return Ok(());
        }
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let result = async {
            for (member, placement, window) in windows {
                record_seating_window(&mut tx, team, member, placement, window).await?;
            }
            Ok(())
        }
        .await;
        finish(tx, result, true).await
    }

    /// Bind unmarked seats only to a window reporting their recorded conversation.
    ///
    /// # Errors
    /// Returns a Storage error when the seat projection cannot be updated.
    pub async fn remember_direct_window(
        &self,
        node: &str,
        pane: &str,
        session: &str,
        window: &str,
    ) -> Result<(), MessageError> {
        self.remember_verified_direct_window(
            node,
            pane,
            session,
            window,
            false,
            None::<std::future::Ready<Option<()>>>,
        )
        .await
    }

    /// When provided, confirm the window in the writer and keep the guard through commit.
    ///
    /// # Errors
    /// Returns a storage error if the seat cannot be read or marked.
    pub async fn remember_verified_direct_window<G: Send + 'static>(
        &self,
        node: &str,
        pane: &str,
        session: &str,
        window: &str,
        checked_snapshot: bool,
        confirm: Option<impl Future<Output = Option<G>> + Send>,
    ) -> Result<(), MessageError> {
        const UNMARKED: &str =
            "node_id = $1 AND pane_id = $2 AND session_id = $3 AND window_id IS NULL";
        if !checked_snapshot {
            let mut read = self.begin_ledger_read().await?;
            let unmarked: bool = query!(&mut read, |conn| {
                sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                    "SELECT EXISTS(SELECT 1 FROM azami_delivery_seats WHERE {UNMARKED})"
                )))
                .bind(node)
                .bind(pane)
                .bind(session)
                .fetch_one(conn)
            })?;
            read.finish(Ok(())).await?;
            if !unmarked {
                return Ok(());
            }
        }
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let guard = if let Some(confirm) = confirm {
            let Some(guard) = confirm.await else {
                return finish(tx, Ok(()), true).await;
            };
            Some(guard)
        } else {
            None
        };
        let result = execute!(&mut tx, |conn| {
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "UPDATE azami_delivery_seats SET window_id = $4 WHERE {UNMARKED}"
            )))
            .bind(node)
            .bind(pane)
            .bind(session)
            .bind(window)
            .execute(conn)
        })
        .map(|_| ());
        let completion = finish(tx, result, true);
        match guard {
            Some(guard) => crate::ledger::rebind::finish_observed(guard, completion)
                .await
                .unwrap_or(Err(MessageError::CommitUnknown)),
            None => completion.await,
        }
    }

    /// Read the Node and pane currently seating a delivery recipient.
    ///
    /// # Errors
    /// Returns a Storage error when the seat cannot be read.
    pub async fn direct_message_seat(
        &self,
        recipient: &MessageEndpoint,
    ) -> Result<Option<(String, String)>, MessageError> {
        let mut tx = self.begin_ledger_read().await?;
        let result = query!(&mut tx, |conn| {
            sqlx::query_as(
                "SELECT node_id, pane_id FROM azami_delivery_seats
                 WHERE team_id = $1 AND member_id = $2",
            )
            .bind(&recipient.team.0)
            .bind(&recipient.member.0)
            .fetch_optional(conn)
        });
        tx.finish(Ok(())).await?;
        result
    }

    /// Read waiting items in storage order for one Node and, if given, pane.
    ///
    /// # Errors
    /// Returns a Storage error if the query fails. Only readable rows are returned.
    pub async fn waiting_direct_messages(
        &self,
        node: &str,
        pane: Option<&str>,
    ) -> Result<Vec<DirectMessage>, MessageError> {
        Ok(self
            .waiting_direct_messages_for_window(node, pane, None)
            .await?
            .ready)
    }

    /// Read waiting items for a pane or the same window at a new pane address.
    ///
    /// # Errors
    /// Returns a Storage error if the query fails. Row-local decode errors are returned
    /// alongside readable deliveries.
    pub async fn waiting_direct_messages_for_window(
        &self,
        node: &str,
        pane: Option<&str>,
        window: Option<&str>,
    ) -> Result<WaitingDirectMessages, MessageError> {
        let mut tx = self.begin_ledger_read().await?;
        let now = transaction_time_ms(&mut tx.0).await?;
        let report_cutoff =
            crate::ledger::report_content::retention_cutoff().ok_or(MessageError::Storage)?;
        let postgres = matches!(tx.0.connection(), LedgerConnection::Postgres(_));
        let sql = waiting_statement(postgres);
        let result: Vec<WaitingRow> = query!(&mut tx, |conn| {
            sqlx::query_as(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(node)
                .bind(pane)
                .bind(now)
                .bind(window)
                .bind(report_cutoff)
                .bind(i32::try_from(NON_DELIVERY_PREFIX.len() + 1).expect("short notice prefix"))
                .bind(reason::CODEX_THREAD_MISSING)
                .bind(reason::INPUT_UNCONFIRMED)
                .bind(reason::AGENT_UNAVAILABLE)
                .bind(reason::RECEIVER_BUSY)
                .fetch_all(conn)
        })?;
        tx.finish(Ok(())).await?;
        let mut waiting = WaitingDirectMessages {
            as_of_ms: now,
            ..WaitingDirectMessages::default()
        };
        for row in result {
            match row.into_message() {
                Ok(message) => waiting.ready.push(message),
                Err(error) => waiting.malformed.push(error),
            }
        }
        Ok(waiting)
    }

    /// Record unavailable delivery while leaving the Message waiting.
    /// Read the observed session after entering the write transaction. If it
    /// matches the current placement, leave the delivery available.
    ///
    /// # Errors
    /// Returns a Storage error if the outcome or sender notice cannot be recorded.
    pub async fn record_direct_unavailable(
        &self,
        delivery: &str,
        node: &str,
        pane: &str,
        window: &str,
        (unknown_only, observe_session): (
            bool,
            impl FnOnce() -> Option<(String, DirectWindowKind)> + Send,
        ),
        reason: &str,
    ) -> Result<Option<MessageEndpoint>, MessageError> {
        let reason = if reason == DIRECT_WINDOW_MISSING {
            reason::WINDOW_MISSING
        } else {
            reason
        };
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let result = async {
            let now = database_time_ms(&mut tx).await?;
            let observed_session = observe_session();
            let observed_session = observed_session.as_ref();
            let changed = execute!(&mut tx, |conn| {
                sqlx::query(
                    "UPDATE azami_direct_deliveries AS d
                     SET outcome_ms = $5,
                         reason = CASE WHEN d.input_unknown = 1
                                  OR (d.kind <> 'message' AND d.reason = $8) THEN d.reason ELSE $6 END,
                         input_unknown = CASE
                             WHEN d.offer_route = 'direct' AND (d.outcome_ms IS NULL
                                  OR d.kind = 'message')
                             THEN 1
                             ELSE d.input_unknown END
                     WHERE delivery_id = $1 AND d.state = 'waiting' AND d.kind IN ('message', 'report')
                       AND d.reason IS DISTINCT FROM $6 AND d.reason IS DISTINCT FROM $11
                       AND d.input_unknown <> 2
                       AND NOT (d.kind = 'message' AND d.input_unknown = 1
                           AND d.outcome_ms IS NOT NULL AND EXISTS (
                               SELECT 1 FROM azami_direct_deliveries notice WHERE notice.delivery_id = $12))
                       AND (NOT $7 OR (d.kind = 'message' AND d.offer_route = 'direct'))
                       AND EXISTS (SELECT 1 FROM azami_delivery_seats s
                           WHERE s.team_id = d.team_id AND s.member_id = d.member_id
                             AND s.node_id = $2 AND s.pane_id = $3 AND s.window_id = $4
                             AND (CAST($9 AS TEXT) IS NULL OR s.session_id <> $9
                                 OR ($10 AND s.session_id = s.window_id)))",
                )
                .bind(delivery).bind(node).bind(pane).bind(window).bind(now).bind(reason)
                .bind(unknown_only).bind(reason::CODEX_THREAD_MISSING)
                .bind(observed_session.map(|(session, _)| session.as_str()))
                .bind(observed_session.is_some_and(|(_, kind)| *kind == DirectWindowKind::NativeTerminal))
                .bind(CODEX_QUEUED)
                .bind(format!("{NON_DELIVERY_PREFIX}{delivery}"))
                .execute(conn)
            })?;
            if changed == 0 {
                return Ok(None);
            }
            register_non_delivery(&mut tx, delivery, reason).await
        }
        .await;
        finish(tx, result, true).await
    }

    /// Find the senders of committed notices that can be pushed after a seat change.
    ///
    /// # Errors
    /// Returns a Storage error if the pending notices cannot be read.
    pub async fn pending_moved_message_senders(
        &self,
        team: &RunId,
    ) -> Result<Vec<MessageEndpoint>, MessageError> {
        #[cfg(any(test, feature = "test-fixtures"))]
        if self
            .fail_next_moved_sender_read
            .swap(false, std::sync::atomic::Ordering::AcqRel)
        {
            return Err(MessageError::Storage);
        }
        let mut tx = self.begin_ledger_read().await?;
        let recipients = moved_message_senders(&mut tx.0, team).await?;
        tx.finish(Ok(())).await?;
        Ok(recipients)
    }

    /// Read identities only for unexpired Messages held after a definitive unloaded response.
    pub async fn codex_delivery_checks(
        &self,
        node: &str,
        closure_offers: &[&str],
    ) -> Result<Vec<(String, bool)>, MessageError> {
        let mut tx = self.begin_ledger_read().await?;
        let now = transaction_time_ms(&mut tx.0).await?;
        // A closing notice has a frozen destination instead of an active seat.
        // Only the live offer can authorize a check of that exact destination.
        let ids = if matches!(tx.0.connection(), LedgerConnection::Postgres(_)) {
            "SELECT jsonb_array_elements_text($7::text::jsonb) AS value"
        } else {
            "SELECT value FROM json_each($7)"
        };
        let closure_offers =
            serde_json::to_string(closure_offers).map_err(|_| MessageError::Storage)?;
        let sql = format!(
            "WITH held_closures AS MATERIALIZED (
                    SELECT d.* FROM ({ids}) wanted
                    CROSS JOIN azami_direct_deliveries d
                    WHERE d.delivery_id = wanted.value
                      AND d.state = 'waiting' AND d.input_unknown = 2 AND d.reason = $2
                 )
                 SELECT d.delivery_id,
                        NOT EXISTS (SELECT 1 FROM azami_direct_deliveries n
                                    WHERE n.delivery_id = $4 || d.delivery_id)
                 FROM (
                    SELECT d.* FROM azami_delivery_seats s
                    JOIN azami_direct_deliveries d USING (team_id, member_id)
                    WHERE s.node_id = $1 AND s.window_id <> '' AND s.session_id <> ''
                    UNION ALL
                    SELECT d.* FROM held_closures d
                    JOIN azami_messages closure ON closure.sequence = d.message_sequence
                    WHERE closure.source_team = '' AND closure.source_member = ''
                      AND closure.accepted_ms > $3 - $6
                      AND (SELECT n.node_id = $1 AND n.deadline_ms > $3
                                  AND n.state <> 'admitted' AND n.command_id LIKE $5
                                  AND n.command_id = closure.command_id
                           FROM azami_message_notices n WHERE n.delivery_id = d.delivery_id)
                 ) d
                 JOIN azami_messages m ON m.sequence = d.message_sequence
                 WHERE d.state = 'waiting' AND d.input_unknown = 2 AND d.reason = $2
                   AND m.expires_ms > $3 AND m.body_swept = 0
                 ORDER BY m.sequence",
        );
        let checks = query!(&mut tx, |conn| {
            sqlx::query_as(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(node)
                .bind(reason::CODEX_THREAD_MISSING)
                .bind(now)
                .bind(NON_DELIVERY_PREFIX)
                .bind(format!("{CLOSING_NOTICE_COMMAND_PREFIX}%"))
                .bind(message_notices::DEADLINE_MS)
                .bind(&closure_offers)
                .fetch_all(conn)
        })?;
        tx.finish(Ok(())).await?;
        Ok(checks)
    }

    /// Apply the outcome, returning whether it was recorded, any sender to
    /// notify, and whether a waiting failure notice now needs withdrawal.
    ///
    /// # Errors
    /// Returns the credential or storage failure when the outcome cannot be recorded.
    pub async fn record_direct_message_outcome(
        &self,
        delivery: &str,
        node: &str,
        (window, placement): (&str, Option<&str>),
        credential: (&str, &[u8; 32]),
        outcome: DirectMessageOutcome<'_>,
    ) -> Result<(bool, Option<MessageEndpoint>, bool), MessageError> {
        // A fresh offer can establish queue evidence after an earlier unknown outcome.
        let queued = matches!(outcome, DirectMessageOutcome::CodexAwaitingPickup);
        let (failure, detail, input_unknown) = match outcome {
            DirectMessageOutcome::BeforeInput(None) | DirectMessageOutcome::CodexStillNotLoaded => {
                (Some(reason::CODEX_THREAD_MISSING), None, false)
            }
            DirectMessageOutcome::HandedOff
            | DirectMessageOutcome::HandedOffWithOfferReference
            | DirectMessageOutcome::SocketHandoff(_)
            | DirectMessageOutcome::OwnedMessageReceived => (None, None, false),
            DirectMessageOutcome::CodexQueued | DirectMessageOutcome::CodexAwaitingPickup => {
                (None, Some(CODEX_QUEUED), false)
            }
            DirectMessageOutcome::BeforeClaudeRebind => {
                (Some(reason::CLAUDE_ADVANCED), None, false)
            }
            DirectMessageOutcome::BeforeInput(Some(reason))
            | DirectMessageOutcome::NotHandedOff(reason)
            | DirectMessageOutcome::ReportNotSubmitted(reason) => (Some(reason), None, false),
            DirectMessageOutcome::ReconcilingCodex => (None, Some(CODEX_RECONCILING), true),
            DirectMessageOutcome::InputUnknown(reason) => (Some(reason), None, true),
        };
        if let Some(reason) = failure {
            validate_message_body(reason.as_bytes())?;
        }
        let failure = failure.map(reason::from_worker);
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let result = async {
            crate::workers::require_worker_on_connection(
                tx.connection(),
                node,
                credential.0,
                credential.1,
            )
            .await?;
            let now = database_time_ms(&mut tx).await?;
            let closing = is_closing_notice(delivery);
            if closing
                && !closing_notice_target(&mut tx.0, delivery)
                    .await?
                    .is_some_and(|target| {
                        target.node_id == node
                            && target.window_id.as_deref() == Some(window)
                            && Some(target.placement_event_id.as_str()) == placement
                    })
            {
                return Ok((false, None, false));
            }
            let state = if queued || input_unknown || failure.is_some() {
                "waiting"
            } else {
                "handed_off"
            };
            let notice = format!("{NON_DELIVERY_PREFIX}{delivery}");
            // A later claim for another conversation leaves its own reference.
            // Keep the outcome unresolved when the refusal cannot exclude that claim.
            let row = query!(&mut tx, |conn| {
                sqlx::query_as::<_, (String, Option<bool>, bool, bool)>(
                    "WITH retired AS MATERIALIZED (
                         SELECT previous.delivery_id FROM azami_direct_deliveries previous
                         JOIN azami_delivery_references r USING (delivery_id)
                         WHERE previous.delivery_id = $1 AND $21 AND NOT $17
                           AND CAST($12 AS TEXT) IS NOT NULL
                           AND previous.kind = 'message' AND previous.offer_route = 'direct'
                           AND previous.started_ms IS NULL AND previous.input_unknown = 1
                           AND previous.reason IS DISTINCT FROM $20
                           AND r.direct_reference IS NOT NULL AND r.direct_node = $5 AND r.direct_window = $6
                           AND NOT EXISTS (SELECT 1 FROM azami_delivery_references other
                               WHERE other.delivery_id = r.delivery_id
                                 AND other.direct_reference IS NOT NULL AND other.digest <> r.digest)
                           AND NOT EXISTS (SELECT 1 FROM azami_delivery_seats s
                               WHERE s.team_id = previous.team_id AND s.member_id = previous.member_id
                                 AND (s.placement_event_id = $12 OR s.session_id = r.direct_session))
                     )
                     UPDATE azami_direct_deliveries AS d SET state = $2,
                          offer_route = CASE WHEN EXISTS (SELECT 1 FROM retired)
                                                 THEN 'retired' ELSE offer_route END,
                         outcome_ms = CASE WHEN $10 OR d.delivery_id LIKE 'start-unconfirmed:%'
                               THEN outcome_ms ELSE $3 END,
                         started_ms = CASE WHEN $15 THEN COALESCE(started_ms, $3)
                                  ELSE started_ms END,
                         reason = CASE WHEN EXISTS (SELECT 1 FROM retired) THEN $23
                                  WHEN d.delivery_id LIKE 'start-unconfirmed:%' OR (($7 OR $19) AND d.reason = $20) THEN d.reason
                                  WHEN $2 = 'waiting' AND d.reason = $9 AND NOT $10
                                  AND $4 IS DISTINCT FROM $18
                                  THEN d.reason ELSE $4 END,
                         input_unknown = CASE
                             WHEN EXISTS (SELECT 1 FROM retired) THEN 2
                             WHEN $10 OR (($7 OR $19) AND d.reason = $20) THEN 0
                             WHEN $2 <> 'waiting' THEN 0
                             WHEN $21 AND d.reason = $22 THEN 2
                             WHEN input_unknown = 1 OR $7 THEN 1
                             WHEN d.kind = 'message' OR $11 OR (d.kind = 'report' AND $14) THEN 2
                             ELSE 0 END
                     WHERE delivery_id = $1 AND state = 'waiting' AND d.offer_route IS DISTINCT FROM 'retired'
                       AND (EXISTS (SELECT 1 FROM retired) OR NOT $21 OR (d.started_ms IS NULL AND d.reason IS DISTINCT FROM $20 AND (d.input_unknown <> 1 OR d.reason = $22)))
                       AND (NOT $8 OR (d.input_unknown = 2 AND d.reason = $4))
                       AND (d.kind <> 'report' OR d.offer_route = 'direct')
                       AND (NOT $10 OR (d.kind = 'message' AND d.input_unknown <> 2
                           AND d.outcome_ms IS NULL
                           AND (d.input_unknown = 1 OR d.reason IS DISTINCT FROM $4)))
                       AND (EXISTS (SELECT 1 FROM retired) OR $17 OR EXISTS (SELECT 1 FROM azami_delivery_seats s
                           WHERE s.team_id = d.team_id AND s.member_id = d.member_id
                           AND s.node_id = $5
                           AND s.placement_event_id = COALESCE($12, s.placement_event_id)
                           AND (s.window_id = $6 OR ($16 AND d.kind = 'message'
                               AND d.offer_route = 'direct' AND d.input_unknown = 1
                               AND s.window_id IS NOT NULL AND $12 IS NOT NULL
                               AND EXISTS (SELECT 1 FROM azami_delivery_references r
                                   WHERE r.delivery_id = d.delivery_id AND r.direct_node = s.node_id
                                     AND r.direct_window = $6 AND r.direct_session = s.session_id
                                     AND r.direct_reference IS NOT NULL)))))
                     RETURNING kind, CASE WHEN state = 'handed_off' AND kind IN ('message', 'report') THEN (
                         SELECT notice.offer_route IS NULL FROM azami_direct_deliveries notice
                         WHERE notice.delivery_id = $13 AND notice.state = 'waiting'
                           AND (notice.offer_route IS NULL OR notice.offer_route = 'direct')) END,
                       COALESCE(reason = $20, FALSE), COALESCE(offer_route = 'retired', FALSE)",
                )
                .bind(delivery)
                .bind(state)
                .bind(now)
                .bind(failure.or(detail))
                .bind(node)
                .bind(window)
                .bind(input_unknown)
                .bind(matches!(outcome, DirectMessageOutcome::CodexStillNotLoaded))
                .bind(reason::CODEX_THREAD_MISSING)
                .bind(queued)
                .bind(delivery.starts_with(TASK_FAILURE_PREFIX))
                .bind(placement)
                .bind(&notice)
                .bind(matches!(
                    outcome,
                    DirectMessageOutcome::ReportNotSubmitted(_)
                ))
                .bind(matches!(
                    outcome,
                    DirectMessageOutcome::OwnedMessageReceived
                ))
                .bind(matches!(
                    outcome,
                    DirectMessageOutcome::HandedOffWithOfferReference | DirectMessageOutcome::SocketHandoff(_)
                ))
                .bind(closing)
                .bind(CODEX_RECONCILING)
                .bind(
                    matches!(outcome, DirectMessageOutcome::ReconcilingCodex)
                        || failure
                            == Some(reason::CODEX_ENDPOINT_EXPIRED),
                )
                .bind(CODEX_QUEUED)
                .bind(matches!(outcome, DirectMessageOutcome::BeforeInput(_)))
                .bind(reason::WINDOW_MISSING)
                .bind(reason::SEAT_MOVED)
                .fetch_optional(conn)
            })?;
            let Some((kind, unoffered_notice, accepted_queue, retired)) = row else {
                return Ok((false, None, false));
            };
            if (retired || !matches!(
                outcome,
                DirectMessageOutcome::BeforeInput(None) | DirectMessageOutcome::BeforeClaudeRebind
            )) && !accepted_queue
                && let Some(reason) = failure
                && (retired || !reason::holds(reason))
                && matches!(kind.as_str(), "message" | "report")
            {
                // The sender needs the new seat, not the old window's refusal.
                let reason = if retired { reason::SEAT_MOVED } else { reason };
                return Ok((
                    true,
                    register_non_delivery(&mut tx, delivery, reason).await?,
                    false,
                ));
            }
            if unoffered_notice == Some(true) {
                suppress_unoffered_notice(&mut tx, &notice).await?;
            }
            if let DirectMessageOutcome::SocketHandoff(process) = outcome {
                socket_start::remember(&mut tx, delivery, node, process, None).await?;
            }
            Ok((true, None, unoffered_notice == Some(false)))
        }
        .await;
        let outcome = finish(tx, result, true).await?;
        #[cfg(any(test, feature = "test-fixtures"))]
        if outcome.0
            && (self
                .lose_prepared_commit_ack
                .swap(false, std::sync::atomic::Ordering::AcqRel)
                || (failure.is_none()
                    && !queued
                    && lose_confirmed_outcome_acknowledgement(delivery)))
        {
            return Err(MessageError::CommitUnknown);
        }
        Ok(outcome)
    }

    /// Verify that an authenticated direct offer is already confirmed.
    /// The result includes whether its outstanding failure notice needs withdrawal.
    /// # Errors
    /// Returns a storage error if the committed outcome cannot be read.
    pub async fn confirmed_direct_message_offer(
        &self,
        delivery: &str,
        node: &str,
        window: &str,
        placement: &str,
        original_handoff: bool,
    ) -> Result<Option<bool>, MessageError> {
        let mut tx = self.begin_ledger_read().await?;
        let closing = is_closing_notice(delivery);
        if closing
            && !closing_notice_target(&mut tx.0, delivery)
                .await?
                .is_some_and(|target| {
                    target.node_id == node
                        && target.window_id.as_deref() == Some(window)
                        && target.placement_event_id == placement
                })
        {
            tx.finish(Ok(())).await?;
            return Ok(None);
        }
        let result = query!(&mut tx.0, |conn| {
            sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS (
                     SELECT 1 FROM azami_direct_deliveries notice
                     WHERE notice.delivery_id = $2 AND notice.state = 'waiting'
                       AND notice.offer_route = 'direct')
                 FROM azami_direct_deliveries original
                 LEFT JOIN azami_delivery_seats s USING (team_id, member_id)
                 WHERE original.delivery_id = $1 AND original.kind IN ('message', 'report')
                   AND original.offer_route = 'direct'
                   AND (original.state = 'handed_off' OR original.started_ms IS NOT NULL)
                   AND ($7 OR (s.node_id = $3 AND s.placement_event_id = $5
                   AND (s.window_id = $4 OR ($6 AND s.window_id IS NOT NULL
                       AND EXISTS (SELECT 1 FROM azami_delivery_references r
                           WHERE r.delivery_id = original.delivery_id AND r.direct_node = s.node_id
                             AND r.direct_window = $4 AND r.direct_session = s.session_id
                             AND r.direct_reference IS NOT NULL)))))",
            )
            .bind(delivery)
            .bind(format!("{NON_DELIVERY_PREFIX}{delivery}"))
            .bind(node)
            .bind(window)
            .bind(placement)
            .bind(original_handoff)
            .bind(closing)
            .fetch_optional(conn)
        });
        tx.finish(Ok(())).await?;
        result
    }
}

async fn register_direct_reference(
    tx: &mut LedgerWriteTx,
    (delivery, binding): (&str, &str),
    (node, window, session): (&str, &str, &str),
    mut preferred: Option<&str>,
) -> Result<String, MessageError> {
    for _ in 0..8 {
        let reference = if let Some(preferred) = preferred.take() {
            preferred.to_owned()
        } else {
            let mut bytes = [0; 4];
            getrandom::fill(&mut bytes).map_err(|_| MessageError::Storage)?;
            hex::encode(bytes)
        };
        let digest: [u8; 32] = Sha256::digest(reference.as_bytes()).into();
        let inserted = execute!(tx, |conn| {
            sqlx::query(
                "INSERT INTO azami_delivery_references
                 (digest, delivery_id, bind_command_id, direct_node, direct_window, direct_session, direct_reference)
                 VALUES ($1, $2, $3, $4, $5, $6, $7)
                 ON CONFLICT (digest) DO NOTHING",
            )
            .bind(digest.as_slice()).bind(delivery).bind(binding).bind(node).bind(window).bind(session)
            .bind(&reference).execute(conn)
        })?;
        if inserted != 0 {
            return Ok(reference);
        }
    }
    Err(MessageError::Storage)
}

#[cfg(any(test, feature = "test-fixtures"))]
fn lose_confirmed_outcome_acknowledgement(delivery: &str) -> bool {
    let Some(marker) = std::env::var_os("AZAMI_TEST_LOSE_DIRECT_OUTCOME_ACK") else {
        return false;
    };
    std::fs::read_to_string(&marker).is_ok_and(|wanted| wanted == delivery)
        && std::fs::remove_file(marker).is_ok()
}

async fn suppress_unoffered_notice(
    tx: &mut LedgerWriteTx,
    notice: &str,
) -> Result<(), MessageError> {
    execute!(tx, |conn| {
        sqlx::query(
            "UPDATE azami_direct_deliveries SET offer_route = 'suppressed',
               state = CASE WHEN delivery_id LIKE 'start-unconfirmed:%' THEN 'handed_off' ELSE state END
             WHERE delivery_id = $1 AND kind = 'non_delivery' AND state = 'waiting'
               AND (offer_route IS NULL OR (delivery_id LIKE 'start-unconfirmed:%'
                 AND offer_route IN ('socket_start_pending', 'direct')))",
        )
        .bind(notice)
        .execute(conn)
    })?;
    Ok(())
}

fn unsettled_deliveries(postgres: bool) -> String {
    let workers = if postgres {
        "SELECT jsonb_array_elements_text($1::text::jsonb)"
    } else {
        "SELECT value FROM json_each($1)"
    };
    format!(
        "SELECT d.delivery_id, d.message_sequence AS written_sequence FROM azami_delivery_seats s
         CROSS JOIN azami_direct_deliveries d
         JOIN azami_messages m ON m.sequence = d.message_sequence
         WHERE s.node_id NOT IN ({workers}) AND d.team_id = s.team_id AND d.member_id = s.member_id
           AND d.state = 'waiting' AND d.kind = 'message' AND d.offer_route = 'direct'
           AND d.started_ms IS NULL AND d.input_unknown <> 2
           AND (d.outcome_ms IS NULL OR d.reason = $2) AND d.reason IS DISTINCT FROM $3
           AND m.source_member IS NOT NULL AND m.expires_ms > $4
         UNION ALL
         SELECT d.delivery_id, d.message_sequence FROM azami_direct_deliveries d
         JOIN azami_messages m ON m.sequence = d.message_sequence
         WHERE d.state = 'waiting' AND d.kind = 'message' AND d.offer_route = 'direct'
           AND d.started_ms IS NULL AND d.input_unknown = 2
           AND d.reason = $5 AND d.outcome_ms <= $6
           AND m.source_member IS NOT NULL AND m.expires_ms > $4
         UNION ALL
         {first_input}",
        first_input = first_input::UNCONFIRMED_DELIVERIES,
    )
}

impl Storage {
    /// Settle unconfirmed direct deliveries after their confirmation deadline.
    ///
    /// # Errors
    /// Returns a storage error if the bounded batch cannot be committed.
    pub async fn notice_disconnected_messages<G: Send>(
        &self,
        protected: &[String],
        rebind_budget_ms: i64,
        protect_workers: impl Future<Output = Option<(G, Vec<String>)>> + Send,
    ) -> Result<Vec<MessageEndpoint>, MessageError> {
        let mut read = self.begin_ledger_read().await?;
        let candidates =
            unsettled_deliveries(matches!(read.connection(), LedgerConnection::Postgres(_)));
        let rebind_reason = reason::CLAUDE_ADVANCED;
        let sql = format!("SELECT EXISTS ({candidates})");
        let protected = encode(&protected)?;
        let now = read.database_time_ms().await?;
        let due = query!(&mut read, |conn| {
            sqlx::query_scalar::<_, bool>(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(protected)
                .bind(CODEX_RECONCILING)
                .bind(CODEX_QUEUED)
                .bind(now)
                .bind(rebind_reason)
                .bind(now.saturating_sub(rebind_budget_ms))
                .fetch_one(conn)
        });
        read.finish(Ok(())).await?;
        if !due? {
            return Ok(Vec::new());
        }

        let mut tx = crate::ledger::ledger_write!(self).await?;
        let Some((guard, protected)) = protect_workers.await else {
            return finish(tx, Ok(Vec::new()), false).await;
        };
        let result = async {
            let protected = encode(&protected)?;
            let now = database_time_ms(&mut tx).await?;
            let sql = format!(
                "WITH due AS ({candidates} ORDER BY written_sequence LIMIT $7)
                 UPDATE azami_direct_deliveries
                 SET reason = CASE WHEN reason = $5 OR offer_route = 'first_input' THEN $9 ELSE $8 END,
                     outcome_ms = $4, input_unknown = 1
                 WHERE delivery_id IN (SELECT delivery_id FROM due) RETURNING delivery_id, reason, kind, team_id"
            );
            let deliveries: Vec<(String, String, String, String)> = query!(&mut tx, |conn| {
                sqlx::query_as(sqlx::AssertSqlSafe(sql.as_str()))
                    .bind(protected)
                    .bind(CODEX_RECONCILING)
                    .bind(CODEX_QUEUED)
                    .bind(now)
                    .bind(rebind_reason)
                    .bind(now.saturating_sub(rebind_budget_ms))
                    .bind(CLEANUP_BATCH)
                    .bind(reason::WORKER_DISCONNECTED)
                    .bind(reason::INPUT_UNCONFIRMED)
                    .fetch_all(conn)
            })?;
            let mut senders = Vec::new();
            for (delivery, reason, kind, team) in deliveries {
                let sender = if kind == "task" {
                    let run = crate::ledger::load_reoffer_run(&mut tx, &RunId(team)).await?;
                    let original = DeliveryId(delivery);
                    if !first_task_input_unconfirmed(&run, &original) {
                        continue;
                    }
                    register_task_failure_notice(
                        &mut tx, &run, &original, None, &format!("{FIRST_INPUT_NOTICE}{}", original.0),
                    ).await?
                } else {
                    register_non_delivery(&mut tx, &delivery, &reason).await?
                };
                if let Some(sender) = sender {
                    senders.push(sender);
                }
            }
            Ok(senders)
        }
        .await;
        let committed = finish(tx, result, false).await;
        drop(guard);
        committed
    }
}

/// Queue one fallback notice from the same bounded batch that expires the bodies.
pub(super) async fn notice_expired_messages(
    tx: &mut LedgerWriteTx,
    now: i64,
    limit: i64,
    wake: &mut Vec<MessageEndpoint>,
) -> Result<(), MessageError> {
    let sql = format!(
        "WITH batch AS ({}) SELECT d.delivery_id, d.team_id, d.member_id,
              COALESCE(d.reason = $3, FALSE), COALESCE(d.offer_route IN ('direct', 'first_input'), FALSE),
              COALESCE(d.offer_route = 'first_input', FALSE)
         FROM batch JOIN azami_messages m ON m.sequence = batch.sequence
         JOIN azami_direct_deliveries d ON d.delivery_id = 'delivery:message:' || m.command_id
         WHERE d.state = 'waiting' AND d.started_ms IS NULL AND m.source_member IS NOT NULL
           AND (d.offer_route IN ('direct', 'first_input') OR (d.offer_route IS NULL AND d.input_unknown = 0))
           AND NOT EXISTS (SELECT 1 FROM azami_message_notices n
                           WHERE n.delivery_id = d.delivery_id AND n.state = 'admitted')",
        super::MESSAGE_SWEEP_BATCH,
    );
    let expired = query!(tx, |conn| {
        sqlx::query_as::<_, (String, String, String, bool, bool, bool)>(sqlx::AssertSqlSafe(
            sql.as_str(),
        ))
        .bind(now)
        .bind(limit)
        .bind(reason::CODEX_THREAD_MISSING)
        .fetch_all(conn)
    })?;
    for (delivery, team, member, held_codex, offered, first_input) in expired {
        if !delivery
            .strip_prefix("delivery:message:")
            .is_some_and(|command| command.starts_with(window_notices::PREFIX))
        {
            // Keep history reads out of the expiry transaction. The message
            // envelope already has the sender and its stable delivery ID.
            let sender = query!(tx, |conn| {
                sqlx::query_as::<_, (String, String)>(
                    "INSERT INTO azami_direct_deliveries
                        (delivery_id, kind, team_id, member_id, message_sequence, notice_body)
                     SELECT $1, 'non_delivery', m.source_team, m.source_member, d.message_sequence,
                            'Message ' || d.delivery_id || CASE
                                WHEN $3 THEN $4 || $5
                                WHEN d.reason = $9 THEN $6 || $10
                                ELSE $6 || $7 ||
                                    CASE WHEN d.offer_route IN ('direct', 'first_input') AND d.input_unknown <> 2
                                         THEN ' Input could not be confirmed.' ELSE '' END
                                END
                     FROM azami_direct_deliveries d
                     JOIN azami_messages m ON m.sequence = d.message_sequence
                     WHERE d.delivery_id = $2 AND m.source_operator IS NULL
                     ON CONFLICT (delivery_id) DO UPDATE SET notice_body = excluded.notice_body
                     WHERE $8 AND NOT $3
                       AND azami_direct_deliveries.state = 'waiting'
                       AND azami_direct_deliveries.offer_route IS NULL
                     RETURNING team_id, member_id",
                )
                .bind(format!("{NON_DELIVERY_PREFIX}{delivery}"))
                .bind(&delivery)
                .bind(held_codex)
                .bind(NON_DELIVERY_REASON)
                .bind(CODEX_HOLD_EXPIRED)
                .bind(NON_DELIVERY_EXPIRED)
                .bind(DELIVERY_BODY_EXPIRED)
                .bind(offered)
                .bind(CODEX_QUEUED)
                .bind(CODEX_PICKUP_UNCONFIRMED)
                .fetch_optional(conn)
            })?;
            if let Some((team, member)) = sender {
                wake.push(MessageEndpoint {
                    team: RunId(team),
                    member: MemberId(member),
                });
            }
        }
        if held_codex || first_input {
            // An expired head no longer blocks the following Messages.
            wake.push(MessageEndpoint {
                team: RunId(team),
                member: MemberId(member),
            });
        }
    }
    execute!(tx, |conn| {
        sqlx::query(
        "UPDATE azami_direct_deliveries SET state = 'handed_off', offer_route = 'suppressed'
         WHERE delivery_id IN (
             SELECT delivery_id FROM azami_direct_deliveries WHERE state = 'waiting' AND delivery_id LIKE 'start-unconfirmed:%'
               AND ((offer_route = 'suppressed' AND outcome_ms IS NULL)
                 OR (offer_route IS DISTINCT FROM 'socket_start_pending' AND outcome_ms <= $1))
             ORDER BY team_id, member_id, delivery_id LIMIT $2)"
    )
    .bind(now.saturating_sub(crate::ledger::report_content::REPORT_RETENTION_MS))
    .bind(limit)
    .execute(conn)
    })?;
    Ok(())
}

/// A held Message expired before the recipient's conversation could be verified.
pub const CODEX_HOLD_EXPIRED: &str =
    "The Message expired before the recipient's Codex conversation could be verified.";
/// The retained body expired while delivery was pending.
pub const DELIVERY_BODY_EXPIRED: &str = "The body expired while delivery was pending.";

pub(in crate::ledger) fn legacy_deferral_explanation(
    reason: DeliveryDeferralReason,
) -> Option<&'static str> {
    Some(match reason {
        DeliveryDeferralReason::BindingChanged => {
            "The previous delivery route found a different conversation."
        }
        DeliveryDeferralReason::ObservationUnavailable => {
            "The previous delivery route could not verify the recipient's conversation."
        }
        DeliveryDeferralReason::PayloadTooLarge => {
            "The previous delivery route could not accept the Message size."
        }
        DeliveryDeferralReason::NativeExecutableMissing => {
            "The recipient's native delivery executable is unavailable."
        }
        DeliveryDeferralReason::NativeAgentUnsupported => {
            "The recipient's agent has no supported native delivery route."
        }
        DeliveryDeferralReason::NativeSocketMissing => {
            "The recipient's native delivery socket is unavailable."
        }
        DeliveryDeferralReason::CodexThreadMissing => reason::CODEX_THREAD_MISSING,
        DeliveryDeferralReason::NoEligibleNativeRoute => {
            "The previous delivery route could not submit input."
        }
        _ => return None,
    })
}

pub(in crate::ledger) async fn record_moved_message_notices(
    tx: &mut LedgerWriteTx,
    team: &RunId,
    member: Option<&MemberId>,
    window: Option<&str>,
) -> Result<(), LedgerError> {
    record_moved_message_outcomes(tx, team, member, window, false, false).await?;
    Ok(())
}

pub(in crate::ledger) async fn record_restored_window_notices(
    tx: &mut LedgerWriteTx,
    team: &RunId,
    member: &MemberId,
    window: &str,
) -> Result<Vec<MessageEndpoint>, LedgerError> {
    let mut senders =
        record_moved_message_outcomes(tx, team, Some(member), Some(window), true, false).await?;
    senders.extend(notify_reports_in_progress(tx, team, member, false).await?);
    Ok(senders)
}

pub(in crate::ledger) async fn record_moved_message_outcomes(
    tx: &mut LedgerWriteTx,
    team: &RunId,
    member: Option<&MemberId>,
    window: Option<&str>,
    only_uncertain: bool,
    reopened: bool,
) -> Result<Vec<MessageEndpoint>, LedgerError> {
    let now = database_time_ms(tx).await?;
    // Clear the old destination's waiting reason after an explicit verified move.
    // Keep the committed before-input evidence for the next claim.
    let moved = query!(tx, |conn| {
        sqlx::query_scalar::<_, Option<String>>(
            "UPDATE azami_direct_deliveries AS d
             SET outcome_ms = COALESCE(d.outcome_ms, $2),
                 offer_route = CASE WHEN (d.input_unknown = 2 OR d.offer_route IS NULL) AND NOT EXISTS (
                     SELECT 1 FROM azami_delivery_seats s
                     WHERE s.team_id = d.team_id AND s.member_id = d.member_id
                 ) THEN 'retired' ELSE d.offer_route END,
                 reason = CASE
                     WHEN NOT $8 AND CAST($5 AS TEXT) IS NOT NULL
                          AND d.offer_route = 'direct' AND d.input_unknown = 2
                          AND d.outcome_ms IS NOT NULL AND d.started_ms IS NULL
                          AND EXISTS (SELECT 1 FROM azami_delivery_seats s
                              JOIN azami_ledger_events e ON e.event_id = s.placement_event_id
                              WHERE s.team_id = d.team_id AND s.member_id = d.member_id
                                AND e.event_type = 'member_rebound' AND e.actor_kind IN ('member', 'operator')
                                AND s.window_id = $6 AND s.session_id <> '')
                     THEN NULL WHEN d.reason = $7 THEN d.reason ELSE $3 END,
                 input_unknown = CASE WHEN d.input_unknown = 2 OR d.offer_route IS NULL THEN 2 ELSE 1 END
             WHERE d.team_id = $1 AND d.kind = 'message' AND d.state = 'waiting'
               AND d.reason IS DISTINCT FROM 'codex_queued'
               AND (CAST($5 AS TEXT) IS NULL OR d.member_id = $5)
               AND (d.offer_route = 'direct' OR (NOT $8 AND d.offer_route IS NULL
                   AND d.input_unknown = 0 AND d.started_ms IS NULL
                   AND NOT EXISTS (SELECT 1 FROM azami_delivery_seats s
                       WHERE s.team_id = d.team_id AND s.member_id = d.member_id)
                   AND NOT EXISTS (SELECT 1 FROM azami_delivery_references r
                       WHERE r.delivery_id = d.delivery_id AND r.direct_reference IS NOT NULL)
                   AND NOT EXISTS (SELECT 1 FROM azami_message_notices n
                       WHERE n.delivery_id = d.delivery_id AND n.state = 'admitted')
                   AND NOT EXISTS (SELECT 1 FROM azami_ledger_events e
                       WHERE e.event_id >= 'message-notice-offer:' || d.delivery_id || ':'
                         AND e.event_id < 'message-notice-offer:' || d.delivery_id || ';'
                         AND e.causation_id = d.delivery_id)))
               AND (NOT $8 OR (d.input_unknown <> 2 AND d.started_ms IS NULL))
               AND EXISTS (SELECT 1 FROM azami_messages m WHERE m.sequence = d.message_sequence
                   AND m.expires_ms > $2 AND m.command_id NOT LIKE $9 AND (d.offer_route IS NULL OR (
                       m.source_member IS NOT NULL AND m.source_operator IS NULL
                       AND (CAST($5 AS TEXT) IS NOT NULL OR m.source_team <> $1 OR d.input_unknown = 2))))
               AND ($8 OR d.offer_route IS NULL OR NOT EXISTS (SELECT 1 FROM azami_direct_deliveries n
                   WHERE n.delivery_id = $4 || d.delivery_id)
                   OR (d.input_unknown = 2 AND NOT EXISTS (
                       SELECT 1 FROM azami_delivery_seats s
                       WHERE s.team_id = d.team_id AND s.member_id = d.member_id)))
               AND NOT EXISTS (
                   SELECT 1 FROM azami_delivery_seats s
                   JOIN azami_delivery_references r ON r.direct_node = s.node_id
                        AND r.direct_window = COALESCE(s.window_id, $6) AND r.delivery_id = d.delivery_id
                        AND (NOT $10 OR d.started_ms IS NOT NULL OR d.input_unknown = 2 OR r.direct_session = s.session_id)
                   WHERE s.team_id = d.team_id AND s.member_id = d.member_id
               )
             RETURNING CASE WHEN reason IS NULL OR (CAST($5 AS TEXT) IS NULL AND EXISTS (
                 SELECT 1 FROM azami_messages m WHERE m.sequence = message_sequence AND m.source_team = $1
             )) THEN NULL ELSE delivery_id END",
        )
        .bind(&team.0)
        .bind(now)
        .bind(reason::SEAT_MOVED)
        .bind(NON_DELIVERY_PREFIX)
        .bind(member.map(|member| member.0.as_str()))
        .bind(window)
        .bind(reason::CODEX_THREAD_MISSING)
        .bind(only_uncertain)
        .bind(format!("{CLOSING_NOTICE_COMMAND_PREFIX}%"))
        .bind(reopened)
        .fetch_all(conn)
    }).map_err(|_| LedgerError::Write)?;
    let mut senders = Vec::new();
    for delivery in moved.into_iter().flatten() {
        if let Some(sender) = register_non_delivery(tx, &delivery, reason::SEAT_MOVED)
            .await
            .map_err(|_| LedgerError::Write)?
        {
            senders.push(sender);
        }
    }
    Ok(senders)
}

pub(in crate::ledger) async fn suppress_failed_legacy_notice(
    tx: &mut LedgerWriteTx,
    delivery: &DeliveryId,
    reason: &str,
) -> Result<(bool, Option<MessageEndpoint>), MessageError> {
    let changed = execute!(tx, |conn| {
        sqlx::query(
            "UPDATE azami_message_notices AS n SET state = 'suppressed'
             WHERE n.delivery_id = $1 AND n.state = 'pending'
             AND EXISTS (SELECT 1 FROM azami_direct_deliveries d
                         WHERE d.delivery_id = n.delivery_id AND d.state = 'waiting')",
        )
        .bind(&delivery.0)
        .execute(conn)
    })? != 0;
    Ok((
        changed,
        register_legacy_failure(tx, delivery, reason).await?,
    ))
}

pub(in crate::ledger) async fn register_legacy_failure(
    tx: &mut LedgerWriteTx,
    delivery: &DeliveryId,
    reason: &str,
) -> Result<Option<MessageEndpoint>, MessageError> {
    // Expiry and suppression only need the Message envelope for the sender.
    // The read side determines whether an expired legacy offer can still use direct delivery.
    let endpoint = query!(tx, |conn| {
        sqlx::query_as::<_, (String, String)>(
            "INSERT INTO azami_direct_deliveries
                (delivery_id, kind, team_id, member_id, message_sequence, notice_body)
             SELECT $1, 'non_delivery', m.source_team, m.source_member, d.message_sequence,
                    'Message ' || d.delivery_id || CASE WHEN d.input_unknown = 1
                        THEN $5 || $3 || $6 ELSE $4 || $3 END
             FROM azami_direct_deliveries d
             JOIN azami_message_notices n ON n.delivery_id = d.delivery_id
             JOIN azami_messages m ON m.sequence = d.message_sequence
             WHERE d.delivery_id = $2 AND d.kind = 'message' AND d.state = 'waiting'
               AND m.body_swept = 0 AND m.source_member IS NOT NULL AND m.source_operator IS NULL
             ON CONFLICT (delivery_id) DO NOTHING RETURNING team_id, member_id",
        )
        .bind(format!("{NON_DELIVERY_PREFIX}{}", delivery.0))
        .bind(&delivery.0)
        .bind(reason)
        .bind(NON_DELIVERY_REASON)
        .bind(NON_DELIVERY_UNCONFIRMED)
        .bind(NON_DELIVERY_STATUS_HINT)
        .fetch_optional(conn)
    })?;
    Ok(endpoint.map(|(team, member)| MessageEndpoint {
        team: RunId(team),
        member: MemberId(member),
    }))
}

pub(in crate::ledger) async fn register_non_delivery(
    tx: &mut LedgerWriteTx,
    delivery: &str,
    reason: &str,
) -> Result<Option<MessageEndpoint>, MessageError> {
    if delivery
        .strip_prefix("delivery:message:")
        .is_some_and(|command| command.starts_with(window_notices::PREFIX))
    {
        return Ok(None);
    }

    let endpoint = query!(tx, |conn| {
        sqlx::query_as::<_, (String, String)>(
            "INSERT INTO azami_direct_deliveries
                (delivery_id, kind, team_id, member_id, message_sequence, event_sequence, notice_body)
             SELECT $1, 'non_delivery', COALESCE(m.source_team, e.run_id),
                    COALESCE(m.source_member, e.actor_member_id), d.message_sequence, d.event_sequence,
                    CASE
                      WHEN $3 = $7 THEN
                        CASE WHEN d.kind = 'report' THEN 'Report ' ELSE 'Message ' END ||
                        d.delivery_id || $8 || $3 ||
                        CASE WHEN d.input_unknown = 1 OR (d.offer_route = 'direct' AND d.input_unknown = 0
                              AND (d.kind = 'message' OR d.outcome_ms IS NULL)) THEN ' Input could not be confirmed.' ELSE '' END
                      WHEN d.kind = 'message' AND d.input_unknown = 1
                        THEN 'Message ' || d.delivery_id || $5 || $3 || $6
                      ELSE CASE WHEN d.kind = 'report' THEN 'Report ' ELSE 'Message ' END ||
                        d.delivery_id || $4 || $3
                    END
             FROM azami_direct_deliveries d
             LEFT JOIN azami_messages m ON m.sequence = d.message_sequence
             LEFT JOIN azami_ledger_events e ON e.sequence = d.event_sequence
             WHERE d.delivery_id = $2 AND d.kind IN ('message', 'report')
                   AND m.source_operator IS NULL
                   AND COALESCE(m.source_member, e.actor_member_id) IS NOT NULL
                   AND ($3 <> $7 OR (d.state = 'waiting' AND d.started_ms IS NULL))
             ON CONFLICT (delivery_id) DO UPDATE SET notice_body = excluded.notice_body
             WHERE $3 = $7 AND azami_direct_deliveries.state = 'waiting'
               AND azami_direct_deliveries.offer_route IS NULL
             RETURNING team_id, member_id",
        )
        .bind(format!("{NON_DELIVERY_PREFIX}{delivery}"))
        .bind(delivery)
        .bind(reason)
        .bind(NON_DELIVERY_REASON)
        .bind(NON_DELIVERY_UNCONFIRMED)
        .bind(NON_DELIVERY_STATUS_HINT)
        .bind(DELIVERY_BODY_EXPIRED)
        .bind(NON_DELIVERY_EXPIRED)
        .fetch_optional(conn)
    })?;
    Ok(endpoint.map(|(team, member)| MessageEndpoint {
        team: RunId(team),
        member: MemberId(member),
    }))
}

fn waiting_statement(postgres: bool) -> String {
    // Look up only the original of a selected notice. Keep PostgreSQL
    // from turning the optional lookup into a scan of all delivery rows.
    let original = if postgres {
        "LATERAL (SELECT delivery_id, team_id, member_id, kind, input_unknown, state, started_ms, offer_route, reason, outcome_ms
                FROM azami_direct_deliveries WHERE delivery_id =
                    CASE WHEN d.kind = 'non_delivery' AND d.delivery_id NOT LIKE 'start-unconfirmed:%' THEN substr(d.delivery_id, $6) END
                OFFSET 0) original ON TRUE"
    } else {
        "azami_direct_deliveries original ON original.delivery_id =
                CASE WHEN d.kind = 'non_delivery' AND d.delivery_id NOT LIKE 'start-unconfirmed:%' THEN substr(d.delivery_id, $6) END"
    };
    let direct_waiting = direct_waiting_after_legacy_expiry(postgres, "original");
    let retention_ms = crate::ledger::report_content::REPORT_RETENTION_MS;
    // A legacy notice can be suppressed before the direct offer reaches its stream.
    // Closure notices are operator Messages with the same clock sample as the
    // notice deadline. Bound the lookup with the existing Message source index.
    let notice_deadline_ms = message_notices::DEADLINE_MS;
    let target = if postgres {
        "(m.intent::jsonb)"
    } else {
        "m.intent"
    };
    format!(
                "SELECT d.delivery_id, d.team_id, d.member_id, s.pane_id, s.window_id, s.placement_event_id, d.kind,
                        COALESCE(m.command_id, CASE WHEN d.delivery_id LIKE 'start-unconfirmed:%'
                             THEN e.assignment_id END, '') AS command_id,
                        COALESCE(m.source_team, e.run_id, '') AS source_team,
                        COALESCE(m.source_member, e.actor_member_id, '') AS source_member,
                        COALESCE(m.announcement, 0) AS announcement, b.body, d.notice_body,
                        r.body AS report_body, e.transition AS report_event,
                        CASE WHEN d.kind = 'report' AND s.pinned_delivery IS NULL
                            AND NOT EXISTS (SELECT 1 FROM azami_delivery_seats other
                                WHERE other.node_id = s.node_id AND other.pane_id = s.pane_id
                                  AND other.session_id = s.session_id
                                  AND (other.team_id <> s.team_id OR other.member_id <> s.member_id))
                            THEN s.session_id END AS unscoped_report_session,
                        CASE WHEN d.kind = 'non_delivery' OR e.run_id IS NOT NULL THEN
                         (SELECT first.transition FROM azami_ledger_events first
                         WHERE first.run_id = CASE WHEN d.kind = 'non_delivery'
                             THEN d.team_id ELSE e.run_id END
                         ORDER BY first.sequence LIMIT 1) END AS team_start,
                        original.team_id AS original_team, original.member_id AS original_member,
                        (SELECT name FROM azami_active_team_names WHERE run_id = original.team_id)
                            AS original_team_name,
                        (SELECT name FROM azami_active_team_names WHERE run_id =
                            CASE WHEN d.kind = 'non_delivery' THEN d.team_id END)
                            AS sender_team_name,
                        COALESCE(m.accepted_ms, e.occurred_at) AS written_ms,
                        (original.input_unknown = 1 OR (original.input_unknown = 0
                            AND original.state = 'waiting' AND COALESCE(original.offer_route = 'direct', FALSE)
                            AND (original.kind = 'message' OR original.outcome_ms IS NULL)))
                            AS original_unknown,
                        COALESCE(original.offer_route = 'direct' OR ({direct_waiting}), FALSE)
                            AS legacy_expiry_waiting,
                        COALESCE(m.expires_ms <= $3 OR
                            (original.kind = 'report' AND e.occurred_at <= $5), FALSE)
                            AS original_body_expired,
                        (original.state = 'handed_off' OR original.started_ms IS NOT NULL)
                            AS original_delivered,
                        COALESCE(original.kind = 'message' AND original.offer_route = 'first_input', FALSE)
                            AS first_input_notice,
                        (d.kind = 'message' AND COALESCE(d.reason = $7, FALSE)) AS require_loaded_codex,
                        (d.kind = 'message' AND d.input_unknown = 2 AND COALESCE(d.reason = $7, FALSE)) AS waiting_for_codex_load,
                        COALESCE(d.kind = 'message' AND d.offer_route = 'direct' AND d.input_unknown <> 2, FALSE)
                             AS message_needs_reconciliation,
                        COALESCE(d.offer_route = 'direct' AND d.input_unknown <> 2, FALSE) AS offered,
                        CASE WHEN d.kind IN ('message', 'report') AND d.input_unknown = 2 AND d.reason IN ($9, $10)
                             THEN d.outcome_ms END AS agent_unavailable_ms,
                        CASE WHEN s.notice_deadline_ms IS NOT NULL THEN s.notice_deadline_ms
                             WHEN d.kind = 'non_delivery' AND d.delivery_id LIKE 'start-unconfirmed:%'
                                 THEN d.outcome_ms + {retention_ms}
                             WHEN d.kind = 'non_delivery' AND original.kind = 'report'
                                 THEN e.occurred_at + (2 * {retention_ms})
                             WHEN d.kind = 'non_delivery' AND original.kind = 'message'
                                 THEN m.expires_ms + {retention_ms}
                             WHEN d.event_sequence IS NOT NULL THEN e.occurred_at + {retention_ms}
                             ELSE m.expires_ms END AS expires_ms
                 FROM (
                     SELECT team_id, member_id, node_id, pane_id, window_id, session_id,
                            placement_event_id, NULL AS pinned_delivery, NULL AS notice_deadline_ms
                     FROM azami_delivery_seats WHERE node_id = $1
                     UNION ALL
                     SELECT n.team_id, n.member_id, n.node_id,
                            {target} ->> 'pane_id', {target} ->> 'window_id',
                            {target} ->> 'session_id', {target} ->> 'placement_event_id',
                            n.delivery_id, n.deadline_ms
                     FROM azami_messages m JOIN azami_message_notices n USING (command_id)
                     WHERE m.source_team = '' AND m.source_member = ''
                       AND m.accepted_ms > $3 - {notice_deadline_ms}
                       AND n.node_id = $1 AND n.deadline_ms > $3
                       AND n.command_id LIKE '{CLOSING_NOTICE_COMMAND_PREFIX}%'
                       AND ({target} ->> 'window_id') IS NOT NULL
                 ) s
                 JOIN azami_direct_deliveries d USING (team_id, member_id)
                 LEFT JOIN {original}
                 LEFT JOIN azami_messages m ON m.sequence = d.message_sequence
                 LEFT JOIN azami_message_bodies b ON b.sequence = m.sequence
                 LEFT JOIN azami_report_content r ON r.event_sequence = d.event_sequence
                 LEFT JOIN azami_ledger_events e ON e.sequence = d.event_sequence
                 WHERE (s.pinned_delivery IS NULL OR s.pinned_delivery = d.delivery_id)
                   AND (CAST($2 AS TEXT) IS NULL OR s.pane_id = $2 OR s.window_id = $4)
                   AND d.state = 'waiting' AND s.session_id <> ''
                   AND NOT COALESCE(original.kind IN ('message', 'report')
                       AND (original.state = 'handed_off' OR original.started_ms IS NOT NULL), FALSE)
                   AND ((m.expires_ms > $3 AND b.sequence IS NOT NULL)
                     OR (r.event_sequence IS NOT NULL AND e.occurred_at > $5)
                     OR (d.kind = 'non_delivery' AND original.kind = 'message' AND m.expires_ms > $5
                         AND (original.reason = $7
                              OR (original.reason = $8 AND d.offer_route IS NULL)
                              OR (original.offer_route IS DISTINCT FROM 'legacy'
                                  AND NOT EXISTS (SELECT 1 FROM azami_message_notices n
                                      WHERE n.delivery_id = original.delivery_id AND n.state = 'admitted'))))
                     OR (d.kind = 'non_delivery' AND original.kind = 'report'
                         AND e.occurred_at > $5 - {retention_ms})
                     OR (d.kind = 'non_delivery' AND d.delivery_id LIKE 'start-unconfirmed:%' AND d.outcome_ms > $5)
                     OR (d.kind = 'non_delivery' AND e.event_type = 'assignment_issued'
                         AND e.occurred_at > $5))
                   AND (d.offer_route IS NULL OR d.offer_route = 'direct')
                   -- A claimed notice can be reconciled only at its original binding.
                   AND ((d.delivery_id NOT LIKE 'start-unconfirmed:%'
                           AND NOT COALESCE(original.kind = 'message' AND original.offer_route = 'first_input', FALSE))
                       OR d.offer_route IS DISTINCT FROM 'direct'
                       OR (d.input_unknown = 2 AND d.delivery_id NOT LIKE 'start-unconfirmed:%')
                       OR EXISTS (SELECT 1 FROM azami_delivery_references r
                           WHERE r.delivery_id = d.delivery_id AND r.direct_node = s.node_id
                             AND r.direct_window = s.window_id AND r.direct_session = s.session_id
                             AND r.direct_reference IS NOT NULL))
                   AND (d.kind <> 'message' OR NOT EXISTS (
                       SELECT 1 FROM azami_message_notices n
                       WHERE n.command_id = m.command_id AND n.state = 'admitted'
                   ))
                 ORDER BY COALESCE(d.message_sequence, d.event_sequence), d.delivery_id",
        )
}
