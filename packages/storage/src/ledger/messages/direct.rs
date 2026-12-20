//! Waiting deliveries joined to their recipient's current pane.
use super::*;
use azami_formation::{DeliveryDeferralReason, DeliveryId, SeatingActor};
use std::collections::{HashMap, HashSet};

#[derive(sqlx::FromRow)]
struct WaitingRow {
    delivery_id: String,
    team_id: String,
    member_id: String,
    pane_id: String,
    window_id: Option<String>,
    kind: String,
    command_id: String,
    source_team: String,
    source_member: String,
    announcement: i32,
    body: Option<Vec<u8>>,
    notice_body: Option<String>,
    report_body: Option<String>,
    report_event: Option<String>,
    team_start: Option<String>,
}

/// A waiting direct delivery for a currently seated recipient.
pub struct DirectMessage {
    pub delivery_id: String,
    pub recipient: MessageEndpoint,
    pub pane_id: String,
    pub window_id: Option<String>,
    pub message_id: String,
    pub source_team: String,
    pub source_member: String,
    pub announcement: bool,
    pub body: String,
    pub report: Option<DirectReport>,
}

/// Metadata for rendering the Report header at dispatch.
pub struct DirectReport {
    pub task: String,
    pub kind: azami_formation::ReportKind,
    pub language: Option<String>,
}

/// The readable deliveries and row-local failures from a successful query.
#[derive(Default)]
pub struct WaitingDirectMessages {
    pub ready: Vec<DirectMessage>,
    pub malformed: Vec<MalformedDirectDelivery>,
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
        let (body, report) = match self.read_content() {
            Ok(content) => content,
            Err(error) => {
                return Err(MalformedDirectDelivery {
                    delivery_id: self.delivery_id,
                    error,
                });
            }
        };
        let notice = self.kind == "non_delivery";
        Ok(DirectMessage {
            message_id: if notice || report.is_some() {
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
            source_team: if notice {
                String::new()
            } else {
                self.source_team
            },
            source_member: if notice {
                String::new()
            } else {
                self.source_member
            },
            announcement: !notice && self.announcement != 0,
            body,
            report,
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
                let language = self
                    .team_start
                    .as_deref()
                    .and_then(|start| crate::ledger::v1::decode(start).ok())
                    .and_then(|start| match start {
                        RunTransition::StartWithSeating {
                            communication_tag, ..
                        } => communication_tag,
                        _ => None,
                    });
                let body = self.report_body.take().ok_or(MissingBody)?;
                Ok((
                    body,
                    Some(DirectReport {
                        task: task.0,
                        kind: report.kind,
                        language,
                    }),
                ))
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

const LEGACY_WAITING: &str = "SELECT m.command_id, d.team_id, d.member_id
     FROM azami_delivery_seats s JOIN azami_direct_deliveries d USING (team_id, member_id)
     JOIN azami_messages m ON m.sequence = d.message_sequence
     WHERE s.node_id = $1 AND s.session_id <> '' AND d.kind = 'message'
       AND d.state = 'waiting' AND m.expires_ms > $2
       AND (d.offer_route IS NULL OR d.offer_route = 'legacy')
       AND NOT EXISTS (SELECT 1 FROM azami_message_notices n WHERE n.command_id = m.command_id)
     ORDER BY d.message_sequence";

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

/// Move undelivered Reports under the same write fence as the coordinator's placement.
pub(in crate::ledger) async fn retarget_waiting_reports(
    tx: &mut LedgerWriteTx,
    run: &Run,
) -> Result<(), LedgerError> {
    let Some(coordinator) = run.occupant(&run.start_facts().definition.coordinator) else {
        return Err(LedgerError::InvalidEvent);
    };
    let cutoff = crate::ledger::report_content::retention_cutoff().ok_or(LedgerError::Write)?;
    // Keep the digest reserved so a late hook cannot match a fresh offer,
    // even if the Team returns to an earlier window.
    execute!(tx, |conn| {
        sqlx::query(
            "UPDATE azami_delivery_references SET direct_reference = NULL
             WHERE direct_reference IS NOT NULL AND delivery_id IN (
                 SELECT d.delivery_id FROM azami_direct_deliveries d
                 JOIN azami_report_content r ON r.event_sequence = d.event_sequence
                 JOIN azami_ledger_events e ON e.sequence = r.event_sequence
                 WHERE d.team_id = $1 AND d.kind = 'report' AND d.state = 'waiting'
                   AND e.occurred_at > $2
             )",
        )
        .bind(&run.id().0)
        .bind(cutoff)
        .execute(conn)
    })
    .map_err(|_| LedgerError::Write)?;
    execute!(tx, |conn| {
        sqlx::query(
            "UPDATE azami_direct_deliveries AS d
             SET member_id = $3, offer_route = NULL, reason = NULL, outcome_ms = NULL,
                 input_unknown = 0
             WHERE d.team_id = $1 AND d.kind = 'report' AND d.state = 'waiting'
               AND EXISTS (
                   SELECT 1 FROM azami_report_content r
                   JOIN azami_ledger_events e ON e.sequence = r.event_sequence
                   WHERE r.event_sequence = d.event_sequence AND e.occurred_at > $2
               )",
        )
        .bind(&run.id().0)
        .bind(cutoff)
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

pub(in crate::ledger) async fn state(
    tx: &mut LedgerTransaction,
    command: &str,
) -> Result<Option<MessageNotice>, MessageError> {
    let delivery = format!("delivery:{}", message_id(command));
    let state = query!(tx, |conn| {
        sqlx::query_as::<_, (String, bool, bool, bool, bool, Option<String>)>(
            "SELECT CASE WHEN d.state = 'waiting' AND s.session_id = '' THEN 'awaiting_first_turn' ELSE d.state END,
                    m.body_swept = 1, d.started_ms IS NOT NULL, d.input_unknown <> 0,
                    COALESCE(d.offer_route = 'direct', FALSE) AND d.outcome_ms IS NULL, s.node_id
             FROM azami_direct_deliveries d JOIN azami_messages m ON m.sequence = d.message_sequence
             LEFT JOIN azami_delivery_seats s ON s.team_id = d.team_id AND s.member_id = d.member_id
             WHERE d.delivery_id = $1
               AND (d.state = 'handed_off' OR d.offer_route = 'direct' OR NOT EXISTS (
                   SELECT 1 FROM azami_message_notices n WHERE n.delivery_id = d.delivery_id
               ))",
        )
        .bind(&delivery)
        .fetch_optional(conn)
    })?;
    Ok(
        state.map(|(state, expired, started, unknown, unresolved, node)| {
            let compatibility = match (state.as_str(), expired) {
                ("handed_off", _) => "received",
                (_, true) => "expired",
                ("awaiting_first_turn", _) => "awaiting_first_turn",
                _ => "pending",
            };
            let stage = match (started, state.as_str(), unknown || unresolved, expired) {
                (true, _, _, _) => "started",
                (_, "handed_off", _, _) => "handed_off",
                (_, _, true, _) | (_, _, _, true) => "unknown",
                _ => "waiting",
            };
            MessageNotice::Direct {
                compatibility,
                stage,
                awaiting_outcome: node
                    .filter(|_| {
                        unresolved && !unknown && !expired && !started && state == "waiting"
                    })
                    .map(|node| (node, delivery)),
            }
        }),
    )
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

    /// Record notices for open work at a seated window confirmed absent by its Worker.
    ///
    /// # Errors
    /// Returns a storage or Message validation error if recording fails.
    pub async fn record_window_task_notices<G: Send>(
        &self,
        node: &str,
        window: &str,
        confirm_absent: impl Future<Output = Option<G>> + Send,
        render: impl Fn(Option<&str>, &RunId, &MemberId, &[&azami_formation::TaskId]) -> Option<String>
        + Send,
    ) -> Result<Vec<MessageEndpoint>, MessageError> {
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let mut observation = None;
        let result = async {
            let seats = query!(&mut tx, |conn| {
                sqlx::query_as::<_, (String, String, String)>(
                    "SELECT team_id, member_id, placement_event_id FROM azami_delivery_seats
                     WHERE node_id = $1 AND window_id = $2",
                )
                .bind(node)
                .bind(window)
                .fetch_all(conn)
            })?;
            if seats.is_empty() {
                return Ok(Vec::new());
            }
            observation = confirm_absent.await;
            if observation.is_none() {
                return Ok(Vec::new());
            }
            let mut recipients = Vec::new();
            for (team, member, placement) in seats {
                let team = RunId(team);
                let member = MemberId(member);
                let Some((run, _)) = load_team(&mut tx.0, &team).await? else {
                    continue;
                };
                let tasks = run.open_tasks_for(&member);
                let (Some(owner), Some(coordinator)) = (
                    run.operator_id(),
                    run.occupant(&run.start_facts().definition.coordinator),
                ) else {
                    continue;
                };
                if run.is_ended() || tasks.is_empty() || run.seat_binding(coordinator).is_none() {
                    continue;
                }

                let mut digest = Sha256::new();
                for part in [&team.0, &member.0, &placement, window] {
                    digest.update((part.len() as u64).to_be_bytes());
                    digest.update(part.as_bytes());
                }
                let command = format!("window-task-notice:{}", hex::encode(digest.finalize()));
                if recorded_range(tx.connection(), &command).await?.is_some() {
                    continue;
                }
                let Some(body) = render(run.communication_tag(), &team, &member, &tasks) else {
                    continue;
                };
                if let Err(error) = validate_message_body(body.as_bytes()) {
                    tracing::warn!(%error, "Could not render a window loss notice");
                    continue;
                }
                let now = database_time_ms(&mut tx).await?;
                let recipient = MessageEndpoint {
                    team,
                    member: coordinator.clone(),
                };
                let event = NewLedgerEvent {
                    event_id: message_id(&command),
                    occurred_at: now,
                    source_at: None,
                    actor: LedgerActor::default(),
                    node_id: None,
                    command_id: Some(command.clone()),
                    causation_id: None,
                    event: RunEvent {
                        run: recipient.team.clone(),
                        transition: RunTransition::RecordOperatorMessage {
                            operator_id: owner.into(),
                        },
                    },
                };
                let actor = SeatingActor::Operator {
                    operator_id: owner.into(),
                };
                let sequence = record_message(
                    &mut tx,
                    &event,
                    Some(&actor),
                    MessageRecord {
                        command: &command,
                        now,
                        sender: SenderColumns {
                            team: "",
                            member: "",
                            operator: Some(owner),
                        },
                        recipient: &recipient,
                        encoded: "{}",
                        body: body.as_bytes(),
                        announcement: 0,
                    },
                )
                .await?;
                register(&mut tx, sequence, &command, &recipient).await?;
                recipients.push(recipient);
            }
            Ok(recipients)
        }
        .await;
        finish(tx, result, true).await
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

    /// Read the recipient and offer state of each waiting Report in the Team.
    ///
    /// # Errors
    /// Returns a storage error if the waiting rows cannot be read.
    pub async fn waiting_report_recipients(
        &self,
        team: &RunId,
    ) -> Result<HashMap<String, (String, bool)>, MessageError> {
        let mut read = self.begin_ledger_read().await?;
        let cutoff =
            crate::ledger::report_content::retention_cutoff().ok_or(MessageError::Storage)?;
        let result = query!(&mut read, |conn| {
            sqlx::query_as::<_, (String, String, bool)>(
                "SELECT d.delivery_id, d.member_id, d.offer_route IS NOT NULL
                 FROM azami_direct_deliveries d
                 JOIN azami_report_content r ON r.event_sequence = d.event_sequence
                 JOIN azami_ledger_events e ON e.sequence = r.event_sequence
                 WHERE d.team_id = $1 AND d.kind = 'report' AND d.state = 'waiting'
                   AND e.occurred_at > $2",
            )
            .bind(&team.0)
            .bind(cutoff)
            .fetch_all(conn)
        });
        read.finish(Ok(())).await?;
        Ok(result?
            .into_iter()
            .map(|(id, member, offered)| (id, (member, offered)))
            .collect())
    }

    /// Recognize a late start hook even after the Worker reconnects. The
    /// outcome can settle the delivery only while its window still holds the seat.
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
    ) -> Result<Option<(String, bool, Option<MessageEndpoint>)>, MessageError> {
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
        let matches = |observed: &str| {
            observed == session
                || serde_json::from_str::<[String; 3]>(observed)
                    .is_ok_and(|[_, _, value]| value == session)
        };
        let original_session = matches(&offer_session);
        if offer_node != node
            || !(original_session
                || observe_session(&offer_window)
                    .as_deref()
                    .is_some_and(matches))
        {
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
            let found = query!(&mut tx, |conn| {
                sqlx::query_as::<_, (String, bool)>(
                    "UPDATE azami_direct_deliveries AS d
                     SET state = 'handed_off', started_ms = COALESCE(started_ms, $2),
                         outcome_ms = COALESCE(outcome_ms, $2), reason = NULL, input_unknown = 0
                     WHERE delivery_id = $1 AND offer_route = 'direct'
                       AND CASE WHEN d.kind = 'message' AND d.state = 'waiting'
                                      AND (d.input_unknown <> 0 OR d.outcome_ms IS NULL)
                                THEN $6
                                ELSE EXISTS (SELECT 1 FROM azami_delivery_seats s
                           WHERE s.team_id = d.team_id AND s.member_id = d.member_id
                             AND s.node_id = $3 AND s.window_id = $4) END
                       AND EXISTS (SELECT 1 FROM azami_delivery_references r
                           WHERE r.delivery_id = d.delivery_id AND r.digest = $5
                             AND r.direct_reference IS NOT NULL)
                     RETURNING delivery_id, EXISTS (SELECT 1 FROM azami_direct_deliveries u
                         WHERE u.delivery_id = 'unknown:' || $1)",
                )
                .bind(&delivery)
                .bind(now)
                .bind(node)
                .bind(&offer_window)
                .bind(reference.as_slice())
                .bind(original_session)
                .fetch_optional(conn)
            })?;
            let notice = if matches!(found, Some((_, true))) {
                register_delivery_notice(&mut tx, &delivery, "confirmed", "").await?
            } else {
                None
            };
            Ok(Some((delivery, found.is_some(), notice)))
        }
        .await;
        finish(tx, result, true).await
    }

    /// Pin a waiting row to direct delivery and register its hook reference
    /// before sending the offer. An already reserved legacy offer keeps its route.
    ///
    /// # Errors
    /// Returns a storage error if the choice or the hook reference cannot commit.
    pub async fn claim_direct_offer(
        &self,
        delivery: &str,
        node: &str,
        window: &str,
        session: &str,
        member: &MemberId,
        preferred_reference: &str,
    ) -> Result<Option<(String, bool)>, MessageError> {
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let result = async {
            let now = database_time_ms(&mut tx).await?;
            let report_cutoff = crate::ledger::report_content::retention_cutoff()
                .ok_or(MessageError::Storage)?;
            let legacy_prefix = format!("message-notice-offer:{delivery}:");
            let next_prefix = format!("message-notice-offer:{delivery};");
            let chosen = execute!(&mut tx, |conn| {
                sqlx::query(
                    "UPDATE azami_direct_deliveries AS d
                     SET offer_route = 'direct', outcome_ms = NULL,
                         input_unknown = CASE
                             WHEN d.offer_route = 'direct' AND d.outcome_ms IS NULL THEN 1
                             ELSE d.input_unknown END
                     WHERE d.delivery_id = $1 AND d.state = 'waiting' AND d.member_id = $8
                       AND (d.offer_route = 'direct' OR (d.offer_route IS NULL
                         AND NOT EXISTS (SELECT 1 FROM azami_ledger_events
                             WHERE event_id >= $5 AND event_id < $6 AND causation_id = d.delivery_id)
                         AND NOT EXISTS (SELECT 1 FROM azami_message_notices n
                             WHERE n.delivery_id = d.delivery_id AND n.state = 'admitted')))
                       AND EXISTS (SELECT 1 FROM azami_delivery_seats s
                           WHERE s.team_id = d.team_id AND s.member_id = d.member_id
                             AND s.node_id = $2 AND s.window_id = $3 AND s.session_id <> '')
                       AND (d.kind <> 'message' OR d.offer_route IS DISTINCT FROM 'direct'
                         OR (d.input_unknown = 0 AND d.outcome_ms IS NOT NULL)
                         OR EXISTS (SELECT 1 FROM azami_delivery_references r
                             WHERE r.delivery_id = d.delivery_id AND r.direct_node = $2
                               AND r.direct_window = $3 AND r.direct_session = $9
                               AND r.direct_reference IS NOT NULL))
                       AND (EXISTS (SELECT 1 FROM azami_messages m
                           WHERE m.sequence = d.message_sequence AND m.expires_ms > $4)
                         OR EXISTS (SELECT 1 FROM azami_report_content r
                           JOIN azami_ledger_events e ON e.sequence = r.event_sequence
                           WHERE r.event_sequence = d.event_sequence AND e.occurred_at > $7))",
                )
                .bind(delivery).bind(node).bind(window).bind(now)
                .bind(&legacy_prefix).bind(&next_prefix).bind(report_cutoff).bind(&member.0)
                .bind(session).execute(conn)
            })?;
            if chosen == 0 {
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
            }
            execute!(&mut tx, |conn| {
                sqlx::query(
                    "UPDATE azami_message_notices SET state = 'suppressed'
                     WHERE delivery_id = $1 AND state = 'pending'",
                )
                .bind(delivery).execute(conn)
            })?;
            let existing = query!(&mut tx, |conn| {
                sqlx::query_as::<_, (String, bool)>(
                    "SELECT direct_reference, d.kind <> 'message' OR d.input_unknown <> 0
                     FROM azami_delivery_references r JOIN azami_direct_deliveries d USING (delivery_id)
                     WHERE r.delivery_id = $1 AND direct_node = $2 AND direct_window = $3
                       AND direct_session = $4
                       AND direct_reference IS NOT NULL",
                )
                .bind(delivery).bind(node).bind(window).bind(session).fetch_optional(conn)
            })?;
            if let Some(claim) = existing {
                return Ok(Some(claim));
            }
            for attempt in 0..8 {
                let reference = if attempt == 0 {
                    preferred_reference.to_owned()
                } else {
                    let mut bytes = [0; 4];
                    getrandom::fill(&mut bytes).map_err(|_| MessageError::Storage)?;
                    hex::encode(bytes)
                };
                let digest: [u8; 32] = Sha256::digest(reference.as_bytes()).into();
                let inserted = execute!(&mut tx, |conn| {
                    sqlx::query(
                        "INSERT INTO azami_delivery_references
                         (digest, delivery_id, bind_command_id, direct_node, direct_window, direct_session, direct_reference)
                         VALUES ($1, $2, $2, $3, $4, $5, $6)
                         ON CONFLICT (digest) DO NOTHING",
                    )
                    .bind(digest.as_slice()).bind(delivery).bind(node).bind(window).bind(session)
                    .bind(&reference).execute(conn)
                })?;
                if inserted != 0 {
                    return Ok(Some((reference, false)));
                }
            }
            Err(MessageError::Storage)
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
        const UNMARKED: &str =
            "node_id = $1 AND pane_id = $2 AND session_id = $3 AND window_id IS NULL";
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
        let mut tx = crate::ledger::ledger_write!(self).await?;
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
        finish(tx, result, true).await
    }

    /// Restore the legacy path for Messages recorded while this older Worker
    /// was disconnected. The original Message stays in its existing row.
    ///
    /// # Errors
    /// Returns a Storage error if an optional notice cannot be registered.
    pub async fn resume_legacy_message_notices(
        &self,
        node: &str,
        credential: (&str, &[u8; 32]),
    ) -> Result<(), MessageError> {
        let mut read = self.begin_ledger_read().await?;
        let now = transaction_time_ms(&mut read.0).await?;
        let pending = query!(&mut read, |conn| {
            sqlx::query_as::<_, (String, String, String)>(LEGACY_WAITING)
                .bind(node)
                .bind(now)
                .fetch_optional(conn)
        })?
        .is_some();
        read.finish(Ok(())).await?;
        if !pending {
            return Ok(());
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
            let rows = query!(&mut tx, |conn| {
                sqlx::query_as::<_, (String, String, String)>(LEGACY_WAITING)
                    .bind(node)
                    .bind(now)
                    .fetch_all(conn)
            })?;
            for (command, team, member) in rows {
                let endpoint = MessageEndpoint {
                    team: RunId(team),
                    member: MemberId(member),
                };
                let Some((team, _)) = load_team(&mut tx.0, &endpoint.team).await? else {
                    continue;
                };
                let Some(binding) = team
                    .seat_binding(&endpoint.member)
                    .filter(|binding| binding.node_id == node)
                else {
                    continue;
                };
                message_notices::register(
                    &mut tx,
                    &command,
                    message_notices::NoticeKind::Message(&message_id(&command)),
                    &endpoint,
                    binding.clone(),
                    now,
                )
                .await?;
            }
            Ok(())
        }
        .await;
        finish(tx, result, true).await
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
        let result: Vec<WaitingRow> = query!(&mut tx, |conn| {
            sqlx::query_as(
                "SELECT d.delivery_id, d.team_id, d.member_id, s.pane_id, s.window_id, d.kind,
                        COALESCE(m.command_id, '') AS command_id,
                        COALESCE(m.source_team, e.run_id, '') AS source_team,
                        COALESCE(m.source_member, e.actor_member_id, '') AS source_member,
                        COALESCE(m.announcement, 0) AS announcement, b.body, d.notice_body,
                        r.body AS report_body, e.transition AS report_event,
                        (SELECT first.transition FROM azami_ledger_events first
                         WHERE first.run_id = e.run_id ORDER BY first.sequence LIMIT 1) AS team_start
                 FROM azami_delivery_seats s
                 JOIN azami_direct_deliveries d USING (team_id, member_id)
                 LEFT JOIN azami_messages m ON m.sequence = d.message_sequence
                 LEFT JOIN azami_message_bodies b ON b.sequence = m.sequence
                 LEFT JOIN azami_report_content r ON r.event_sequence = d.event_sequence
                 LEFT JOIN azami_ledger_events e ON e.sequence = d.event_sequence
                 WHERE s.node_id = $1 AND (CAST($2 AS TEXT) IS NULL OR s.pane_id = $2 OR s.window_id = $4)
                   AND d.state = 'waiting' AND s.session_id <> ''
                   AND ((m.expires_ms > $3 AND b.sequence IS NOT NULL)
                     OR (d.kind = 'non_delivery' AND (d.delivery_id LIKE 'unknown:%'
                         OR d.delivery_id LIKE 'confirmed:%'))
                     OR (r.event_sequence IS NOT NULL AND e.occurred_at > $5))
                   AND (d.offer_route IS NULL OR d.offer_route = 'direct')
                   AND (d.kind <> 'message' OR NOT EXISTS (
                       SELECT 1 FROM azami_message_notices n
                       WHERE n.command_id = m.command_id AND n.state = 'admitted'
                   ))
                 ORDER BY COALESCE(d.message_sequence, d.event_sequence), d.delivery_id",
            )
            .bind(node)
            .bind(pane)
            .bind(now)
            .bind(window)
            .bind(report_cutoff)
            .fetch_all(conn)
        })?;
        tx.finish(Ok(())).await?;
        let mut waiting = WaitingDirectMessages::default();
        for row in result {
            match row.into_message() {
                Ok(message) => waiting.ready.push(message),
                Err(error) => waiting.malformed.push(error),
            }
        }
        Ok(waiting)
    }

    /// Record a missing window while leaving its Message waiting for reseating.
    ///
    /// # Errors
    /// Returns a Storage error if the outcome or sender notice cannot be recorded.
    pub async fn record_direct_window_unavailable(
        &self,
        delivery: &str,
        node: &str,
        pane: &str,
        window: &str,
        unknown_only: bool,
    ) -> Result<Option<MessageEndpoint>, MessageError> {
        const REASON: &str = "The recipient's seated window is no longer available.";
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let result = async {
            let now = database_time_ms(&mut tx).await?;
            let changed = query!(&mut tx, |conn| {
                sqlx::query_scalar::<_, bool>(
                    "UPDATE azami_direct_deliveries AS d
                     SET outcome_ms = $5, reason = $6,
                         input_unknown = CASE
                             WHEN d.offer_route = 'direct' AND d.outcome_ms IS NULL THEN 1
                             ELSE d.input_unknown END
                     WHERE delivery_id = $1 AND d.state = 'waiting' AND d.kind IN ('message', 'report')
                       AND d.reason IS DISTINCT FROM $6
                       AND (NOT $7 OR (d.kind = 'message' AND d.offer_route = 'direct'
                         AND (d.input_unknown <> 0 OR d.outcome_ms IS NULL)))
                       AND EXISTS (SELECT 1 FROM azami_delivery_seats s
                           WHERE s.team_id = d.team_id AND s.member_id = d.member_id
                             AND s.node_id = $2 AND s.pane_id = $3 AND s.window_id = $4)
                     RETURNING kind = 'message' AND input_unknown <> 0",
                )
                .bind(delivery).bind(node).bind(pane).bind(window).bind(now).bind(REASON)
                .bind(unknown_only).fetch_optional(conn)
            })?;
            let Some(unknown) = changed else {
                return Ok(None);
            };
            let notice = if unknown { "unknown" } else { "non-delivery" };
            register_delivery_notice(&mut tx, delivery, notice, REASON).await
        }
        .await;
        finish(tx, result, true).await
    }

    /// Apply the reported outcome and create at most one waiting sender notice.
    ///
    /// # Errors
    /// Returns the credential or storage failure when the outcome cannot be recorded.
    pub async fn record_direct_message_outcome(
        &self,
        delivery: &str,
        node: &str,
        window: &str,
        credential: (&str, &[u8; 32]),
        failure: Option<&str>,
        input_unknown: bool,
    ) -> Result<(bool, Option<MessageEndpoint>), MessageError> {
        if let Some(reason) = failure {
            validate_message_body(reason.as_bytes())?;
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
            let state = if failure.is_some() {
                "waiting"
            } else {
                "handed_off"
            };
            let row =
                query!(&mut tx, |conn| {
                    sqlx::query_as::<_, (String, bool, bool)>(
                    "UPDATE azami_direct_deliveries AS d SET state = $2, outcome_ms = $3, reason = $4,
                         input_unknown = CASE
                             WHEN $2 = 'waiting' AND (input_unknown <> 0 OR $7) THEN 1 ELSE 0 END
                     WHERE delivery_id = $1 AND state = 'waiting'
                       AND (d.kind <> 'report' OR d.offer_route = 'direct')
                       AND EXISTS (SELECT 1 FROM azami_delivery_seats s
                           WHERE s.team_id = d.team_id AND s.member_id = d.member_id
                           AND s.node_id = $5 AND s.window_id = $6)
                     RETURNING kind, input_unknown <> 0,
                         EXISTS (SELECT 1 FROM azami_direct_deliveries u
                             WHERE u.delivery_id = 'unknown:' || $1)",
                )
                .bind(delivery).bind(state).bind(now).bind(failure)
                .bind(node).bind(window).bind(input_unknown).fetch_optional(conn)
                })?;
            let Some((kind, unknown, was_notified)) = row else {
                return Ok((false, None));
            };
            if kind == "message" && (unknown || (was_notified && failure.is_none())) {
                let notice = if unknown { "unknown" } else { "confirmed" };
                return Ok((true, register_delivery_notice(&mut tx, delivery, notice, failure.unwrap_or_default()).await?));
            }
            if let Some(reason) = failure && matches!(kind.as_str(), "message" | "report") {
                return Ok((true, register_delivery_notice(&mut tx, delivery, "non-delivery", reason).await?));
            }
            Ok((true, None))
        }
        .await;
        finish(tx, result, true).await
    }
}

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
        DeliveryDeferralReason::CodexThreadMissing => {
            "The recipient's Codex conversation could not be verified."
        }
        DeliveryDeferralReason::NoEligibleNativeRoute => {
            "The previous delivery route could not submit input."
        }
        _ => return None,
    })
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
    let exists: bool = query!(tx, |conn| {
        sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM azami_direct_deliveries d
             JOIN azami_message_notices n ON n.delivery_id = d.delivery_id
             JOIN azami_messages m ON m.sequence = d.message_sequence
             WHERE d.delivery_id = $1 AND d.kind = 'message' AND d.state = 'waiting'
               AND m.body_swept = 0)",
        )
        .bind(&delivery.0)
        .fetch_one(conn)
    })?;
    if !exists {
        return Ok(None);
    }
    register_delivery_notice(tx, &delivery.0, "non-delivery", reason).await
}

async fn register_delivery_notice(
    tx: &mut LedgerWriteTx,
    delivery: &str,
    notice: &str,
    reason: &str,
) -> Result<Option<MessageEndpoint>, MessageError> {
    let endpoint = query!(tx, |conn| {
        sqlx::query_as::<_, (String, String)>(
            "INSERT INTO azami_direct_deliveries
                (delivery_id, kind, team_id, member_id, message_sequence, event_sequence, notice_body)
             SELECT $1, 'non_delivery', COALESCE(m.source_team, e.run_id),
                    COALESCE(m.source_member, e.actor_member_id), d.message_sequence, d.event_sequence,
                    CASE $4
                      WHEN 'unknown' THEN 'Message ' || d.delivery_id ||
                            ': delivery could not be confirmed. Check before sending again. ' || $3
                      WHEN 'confirmed' THEN 'Message ' || d.delivery_id ||
                            ': delivery has now been confirmed.'
                      ELSE CASE WHEN d.kind = 'report' THEN 'Report ' ELSE 'Message ' END ||
                           d.delivery_id || ' is waiting. It could not reach the recipient''s window: ' || $3
                    END
             FROM azami_direct_deliveries d
             LEFT JOIN azami_messages m ON m.sequence = d.message_sequence
             LEFT JOIN azami_ledger_events e ON e.sequence = d.event_sequence
             WHERE d.delivery_id = $2 AND d.kind IN ('message', 'report')
                   AND m.source_operator IS NULL
                   AND COALESCE(m.source_member, e.actor_member_id) IS NOT NULL
                   AND ($4 <> 'confirmed' OR EXISTS (SELECT 1 FROM azami_direct_deliveries u
                       WHERE u.delivery_id = 'unknown:' || d.delivery_id))
             ON CONFLICT (delivery_id) DO NOTHING RETURNING team_id, member_id",
        )
        .bind(format!("{notice}:{delivery}"))
        .bind(delivery)
        .bind(reason)
        .bind(notice)
        .fetch_optional(conn)
    })?;
    Ok(endpoint.map(|(team, member)| MessageEndpoint {
        team: RunId(team),
        member: MemberId(member),
    }))
}
