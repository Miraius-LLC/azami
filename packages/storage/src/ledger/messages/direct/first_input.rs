//! Reserve the first input before writing to a window without a conversation.

use super::*;
use crate::ledger::{GatedEventKind, append_worker_event_in_write};
use azami_formation::{
    DeliveryBindEvidence, DeliveryHookEvidence, DeliveryReceiptRecord, DeliveryReceiptSource,
    DeliveryReceiptStage, TaskId,
};
use std::collections::hash_map::Entry;

pub(super) const UNCONFIRMED_DELIVERIES: &str = "SELECT d.delivery_id,
            COALESCE(d.message_sequence, d.event_sequence) AS written_sequence
     FROM azami_delivery_seats s
     JOIN azami_direct_deliveries d USING (team_id, member_id)
     JOIN azami_delivery_references r USING (delivery_id)
     JOIN azami_ledger_events e ON e.event_id = 'seat-session:' || s.placement_event_id
     LEFT JOIN azami_messages m ON m.sequence = d.message_sequence
     WHERE s.session_id <> '' AND d.offer_route = 'first_input'
       AND d.state = 'waiting' AND d.input_unknown = 1
       AND d.started_ms IS NULL AND d.outcome_ms IS NULL
       AND r.direct_node = s.node_id AND r.direct_window = s.window_id
       AND r.direct_session = '' AND r.bind_command_id = s.placement_event_id
       AND e.occurred_at <= $4 - 60000
       AND (d.kind = 'task' OR (d.kind = 'message'
           AND m.source_member IS NOT NULL AND m.expires_ms > $4))";

pub struct FirstInputOffer {
    pub delivery: String,
    pub recipient: MessageEndpoint,
    pub placement: String,
    pub reference: String,
    pub body: String,
    pub task: Option<TaskId>,
    pub source_team: String,
    pub source_member: String,
    pub expires_ms: Option<i64>,
}

pub(crate) async fn register(
    tx: &mut LedgerWriteTx,
    run: &RunId,
    task: &azami_formation::Task,
    delivery: &DeliveryId,
    sequence: i64,
) -> Result<(), MessageError> {
    execute!(tx, |conn| {
        sqlx::query(
            "INSERT INTO azami_direct_deliveries
             (delivery_id, kind, team_id, member_id, event_sequence)
             VALUES ($1, 'task', $2, $3, $4)",
        )
        .bind(&delivery.0)
        .bind(&run.0)
        .bind(&task.member.0)
        .bind(sequence)
        .execute(conn)
    })?;
    Ok(())
}

pub(in crate::ledger) async fn reserved(
    tx: &mut LedgerWriteTx,
    delivery: &DeliveryId,
) -> Result<bool, MessageError> {
    query!(tx, |conn| {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM azami_direct_deliveries
             WHERE delivery_id = $1 AND offer_route = 'first_input')",
        )
        .bind(&delivery.0)
        .fetch_one(conn)
    })
}

pub(super) async fn record_start(
    tx: &mut LedgerWriteTx,
    delivery: &str,
    node: &str,
    window: &str,
    session: &str,
    reference: &[u8; 32],
    now: i64,
) -> Result<bool, MessageError> {
    let row = query!(tx, |conn| {
        sqlx::query_as::<_, (String, String, String, Option<String>)>(
            "SELECT d.team_id, d.kind, d.state, s.session_id
             FROM azami_direct_deliveries d
             JOIN azami_delivery_references r USING (delivery_id)
             LEFT JOIN azami_delivery_seats s ON s.team_id = d.team_id AND s.member_id = d.member_id
                AND s.node_id = $2 AND s.window_id = $3
                AND s.placement_event_id = r.bind_command_id
             WHERE d.delivery_id = $1 AND d.offer_route = 'first_input'
               AND r.digest = $4 AND r.direct_session = ''",
        )
        .bind(delivery)
        .bind(node)
        .bind(window)
        .bind(reference.as_slice())
        .fetch_optional(conn)
    })?;
    let Some((run, kind, state, attached)) = row else {
        return Ok(false);
    };
    if state == "handed_off" {
        return Ok(true);
    }
    let Some(attached) = attached else {
        return Ok(false);
    };
    let native_session = |binding: &str| {
        binding == session
            || serde_json::from_str::<[String; 3]>(binding)
                .is_ok_and(|[_, _, native]| native == session)
    };
    if attached.is_empty() {
        return Err(MessageError::OutcomeUnavailable);
    }
    if !native_session(&attached) {
        return Ok(false);
    }
    if kind == "task" {
        let run = RunId(run);
        let id = DeliveryId(delivery.to_owned());
        let mut projection = crate::ledger::load_reoffer_run(tx, &run).await?;
        let event_id = format!("first-input-receipt:{delivery}");
        let hook = DeliveryHookEvidence {
            session_id: session.to_owned(),
            token_digest: *reference,
        };
        let events = [
            (
                GatedEventKind::DeliveryOfferReserved,
                format!("first-turn-offer:{delivery}"),
                RunTransition::ReserveDeliveryOffer {
                    delivery: id.clone(),
                    generation: event_id.clone(),
                },
            ),
            (
                GatedEventKind::DeliverySessionBound,
                format!("first-input-bind:{delivery}"),
                RunTransition::BindDeliverySession {
                    delivery: id.clone(),
                    evidence: DeliveryBindEvidence::NativeHook {
                        session_id: attached,
                        native_session_id: Some(session.to_owned()),
                        token_digest: *reference,
                    },
                },
            ),
            (
                GatedEventKind::DeliveryReceiptRecorded,
                event_id.clone(),
                RunTransition::RecordDeliveryReceipt {
                    delivery: id,
                    receipt: DeliveryReceiptRecord {
                        event_id,
                        occurred_at: now,
                        source_at: None,
                        stage: DeliveryReceiptStage::TurnStarted,
                        source: DeliveryReceiptSource::AgentHook,
                        after_run_end: false,
                    },
                    hook_evidence: Some(hook),
                    owned_evidence: None,
                },
            ),
        ];
        for (kind, event_id, transition) in events {
            require_active(tx, kind.name(), SCHEMA_VERSION).await?;
            let event = RunEvent {
                run: run.clone(),
                transition,
            };
            projection
                .apply(&event)
                .map_err(LedgerError::DeliveryTransition)?;
            append_worker_event_in_write(
                tx,
                &NewLedgerEvent {
                    event_id,
                    occurred_at: now,
                    source_at: None,
                    actor: LedgerActor::default(),
                    node_id: Some(node.to_owned()),
                    command_id: None,
                    causation_id: None,
                    event,
                },
            )
            .await?;
        }
    }
    execute!(tx, |conn| {
        sqlx::query(
            "UPDATE azami_direct_deliveries SET state = 'handed_off', started_ms = $2,
                 outcome_ms = $2, reason = NULL, input_unknown = 0 WHERE delivery_id = $1",
        )
        .bind(delivery)
        .bind(now)
        .execute(conn)
    })?;
    if kind == "message" {
        suppress_unoffered_notice(tx, &format!("{NON_DELIVERY_PREFIX}{delivery}")).await?;
    }
    Ok(true)
}

#[derive(sqlx::FromRow)]
struct Candidate {
    delivery_id: String,
    team_id: String,
    member_id: String,
    placement_event_id: String,
    body: Option<Vec<u8>>,
    assignment_id: Option<String>,
    source_team: String,
    source_member: String,
    expires_ms: Option<i64>,
}

impl Storage {
    /// Release a reservation after the active Worker proves no input occurred.
    ///
    /// # Errors
    /// Returns a storage error if the reservation cannot be released.
    pub async fn release_first_input(
        &self,
        delivery: &str,
        node: &str,
        window: &str,
    ) -> Result<(), MessageError> {
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let result =
            async {
                let released =
                    execute!(&mut tx, |conn| {
                        sqlx::query(
                    "UPDATE azami_direct_deliveries SET offer_route = NULL, input_unknown = 0
                     WHERE delivery_id = $1 AND offer_route = 'first_input' AND state = 'waiting'
                       AND EXISTS (SELECT 1 FROM azami_delivery_references
                           WHERE delivery_id = $1 AND direct_node = $2
                             AND direct_window = $3 AND direct_session = '')",
                )
                .bind(delivery).bind(node).bind(window).execute(conn)
                    })?;
                if released != 0 {
                    execute!(&mut tx, |conn| {
                        sqlx::query(
                            "DELETE FROM azami_delivery_references
                         WHERE delivery_id = $1 AND direct_node = $2
                           AND direct_window = $3 AND direct_session = ''",
                        )
                        .bind(delivery)
                        .bind(node)
                        .bind(window)
                        .execute(conn)
                    })?;
                }
                Ok(())
            }
            .await;
        finish(tx, result, true).await
    }

    /// Reserve one Task or Message for this still-unattached window.
    ///
    /// # Errors
    /// Returns a storage error if the reservation cannot be committed.
    pub async fn claim_first_input(
        &self,
        node: &str,
        pane: &str,
        window: &str,
    ) -> Result<Option<FirstInputOffer>, MessageError> {
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let result = async {
            let now = database_time_ms(&mut tx).await?;
            let candidates = query!(&mut tx, |conn| {
                sqlx::query_as::<_, Candidate>(
                    "SELECT d.delivery_id, d.team_id, d.member_id, s.placement_event_id,
                            b.body, e.assignment_id, COALESCE(m.source_team, '') AS source_team,
                            COALESCE(m.source_member, '') AS source_member, m.expires_ms
                     FROM azami_delivery_seats s
                     JOIN azami_direct_deliveries d USING (team_id, member_id)
                     LEFT JOIN azami_messages m ON m.sequence = d.message_sequence
                     LEFT JOIN azami_message_bodies b ON b.sequence = m.sequence
                     LEFT JOIN azami_ledger_events e ON e.sequence = d.event_sequence
                     WHERE s.node_id = $1 AND s.pane_id = $2 AND s.window_id = $3
                       AND s.session_id = '' AND d.state = 'waiting' AND d.offer_route IS NULL
                       AND ((d.kind = 'message' AND m.expires_ms > $4 AND b.body IS NOT NULL)
                            OR (d.kind = 'task' AND e.assignment_id IS NOT NULL))
                       AND NOT EXISTS (
                           SELECT 1 FROM azami_message_notices n
                           WHERE n.delivery_id = d.delivery_id AND n.state = 'admitted')
                       AND NOT EXISTS (
                           SELECT 1 FROM azami_direct_deliveries pending
                           JOIN azami_delivery_references r USING (delivery_id)
                           WHERE pending.offer_route = 'first_input'
                             AND pending.state = 'waiting' AND pending.input_unknown = 1
                             AND pending.team_id = s.team_id AND pending.member_id = s.member_id
                             AND (pending.kind <> 'message' OR EXISTS (
                                 SELECT 1 FROM azami_messages reserved
                                 WHERE reserved.sequence = pending.message_sequence AND reserved.expires_ms > $4))
                             AND r.direct_node = $1 AND r.direct_window = $3
                             AND r.direct_session = '' AND r.bind_command_id = s.placement_event_id)
                     ORDER BY COALESCE(m.accepted_ms, e.occurred_at), d.delivery_id",
                )
                .bind(node)
                .bind(pane)
                .bind(window)
                .bind(now)
                .fetch_all(conn)
            })?;
            // Read each Team once and borrow its Tasks for every candidate.
            let mut histories = HashMap::new();
            for candidate in candidates {
                let recipient = MessageEndpoint {
                    team: RunId(candidate.team_id),
                    member: MemberId(candidate.member_id),
                };
                let task = candidate.assignment_id.map(TaskId);
                let delivery = candidate.delivery_id;
                let body = if let Some(task) = &task {
                    let history = match histories.entry(recipient.team.clone()) {
                        Entry::Occupied(entry) => entry.into_mut(),
                        Entry::Vacant(entry) => {
                            entry.insert(tx.0.current_writer_history(&recipient.team).await?)
                        }
                    };
                    let Some(body) = history.projection()?.first_input_task(&DeliveryId(delivery.clone()), task) else {
                        continue;
                    };
                    body.to_owned()
                } else {
                    String::from_utf8(candidate.body.ok_or(MessageError::Storage)?)
                        .map_err(|_| MessageError::Encoding)?
                };
                let reference = register_direct_reference(
                    &mut tx, (&delivery, &candidate.placement_event_id), (node, window, ""), None,
                ).await?;
                execute!(&mut tx, |conn| {
                    sqlx::query(
                        "UPDATE azami_direct_deliveries SET offer_route = 'first_input', input_unknown = 1
                         WHERE delivery_id = $1",
                    )
                    .bind(&delivery)
                    .execute(conn)
                })?;
                return Ok(Some(FirstInputOffer {
                    delivery,
                    recipient,
                    placement: candidate.placement_event_id,
                    reference,
                    body,
                    task,
                    source_team: candidate.source_team,
                    source_member: candidate.source_member,
                    expires_ms: candidate.expires_ms,
                }));
            }
            Ok(None)
        }
        .await;
        finish(tx, result, true).await
    }
}
