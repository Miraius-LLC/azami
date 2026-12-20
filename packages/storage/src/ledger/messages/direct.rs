//! Waiting Messages joined to their recipient's current pane.
use super::*;

#[derive(sqlx::FromRow)]
struct WaitingRow {
    delivery_id: String,
    team_id: String,
    member_id: String,
    pane_id: String,
    kind: String,
    command_id: String,
    source_team: String,
    source_member: String,
    announcement: i32,
    body: Vec<u8>,
    notice_body: Option<String>,
}

/// A waiting Message or failure notice for a currently seated recipient.
pub struct DirectMessage {
    pub delivery_id: String,
    pub recipient: MessageEndpoint,
    pub pane_id: String,
    pub message_id: String,
    pub source_team: String,
    pub source_member: String,
    pub announcement: bool,
    pub body: String,
}

const LEGACY_WAITING: &str = "SELECT m.command_id, d.team_id, d.member_id
     FROM azami_delivery_seats s JOIN azami_direct_deliveries d USING (team_id, member_id)
     JOIN azami_messages m ON m.sequence = d.message_sequence
     WHERE s.node_id = $1 AND d.kind = 'message' AND d.state = 'waiting' AND m.expires_ms > $2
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
    Ok(MessageNotice::State("pending"))
}

pub(in crate::ledger) async fn state(
    tx: &mut LedgerTransaction,
    command: &str,
) -> Result<Option<MessageNotice>, MessageError> {
    let state = query!(tx, |conn| {
        sqlx::query_as::<_, (String, bool)>(
            "SELECT d.state, m.body_swept = 1
             FROM azami_direct_deliveries d JOIN azami_messages m ON m.sequence = d.message_sequence
             WHERE d.delivery_id = $1",
        )
        .bind(format!("delivery:{}", message_id(command)))
        .fetch_optional(conn)
    })?;
    Ok(state.map(|(state, expired)| {
        MessageNotice::State(match (state.as_str(), expired) {
            ("handed_off", _) => "received",
            (_, true) => "expired",
            _ => "pending",
        })
    }))
}

impl Storage {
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
    /// Returns a Storage error if the waiting rows or bodies cannot be read.
    pub async fn waiting_direct_messages(
        &self,
        node: &str,
        pane: Option<&str>,
    ) -> Result<Vec<DirectMessage>, MessageError> {
        let mut tx = self.begin_ledger_read().await?;
        let now = transaction_time_ms(&mut tx.0).await?;
        let result: Vec<WaitingRow> = query!(&mut tx, |conn| {
            sqlx::query_as(
                "SELECT d.delivery_id, d.team_id, d.member_id, s.pane_id, d.kind, m.command_id,
                        m.source_team, m.source_member, m.announcement, b.body, d.notice_body
                 FROM azami_delivery_seats s
                 JOIN azami_direct_deliveries d USING (team_id, member_id)
                 JOIN azami_messages m ON m.sequence = d.message_sequence
                 JOIN azami_message_bodies b ON b.sequence = m.sequence
                 WHERE s.node_id = $1 AND (CAST($2 AS TEXT) IS NULL OR s.pane_id = $2)
                   AND d.state = 'waiting' AND m.expires_ms > $3
                   AND (d.kind <> 'message' OR NOT EXISTS (
                       SELECT 1 FROM azami_message_notices n
                       WHERE n.command_id = m.command_id AND n.state = 'admitted'
                   ))
                 ORDER BY d.message_sequence, d.delivery_id",
            )
            .bind(node)
            .bind(pane)
            .bind(now)
            .fetch_all(conn)
        })?;
        tx.finish(Ok(())).await?;
        result
            .into_iter()
            .map(|row| {
                let notice = row.kind == "non_delivery";
                let body = match row.notice_body {
                    Some(body) => body,
                    None => String::from_utf8(row.body).map_err(|_| MessageError::Storage)?,
                };
                Ok(DirectMessage {
                    message_id: if notice {
                        row.delivery_id.clone()
                    } else {
                        message_id(&row.command_id)
                    },
                    delivery_id: row.delivery_id,
                    recipient: MessageEndpoint {
                        team: RunId(row.team_id),
                        member: MemberId(row.member_id),
                    },
                    pane_id: row.pane_id,
                    source_team: if notice {
                        String::new()
                    } else {
                        row.source_team
                    },
                    source_member: if notice {
                        String::new()
                    } else {
                        row.source_member
                    },
                    announcement: !notice && row.announcement != 0,
                    body,
                })
            })
            .collect()
    }

    /// Apply the reported outcome and create at most one waiting sender notice.
    ///
    /// # Errors
    /// Returns the credential or storage failure when the outcome cannot be recorded.
    pub async fn record_direct_message_outcome(
        &self,
        delivery: &str,
        node: &str,
        credential: (&str, &[u8; 32]),
        failure: Option<&str>,
    ) -> Result<Option<MessageEndpoint>, MessageError> {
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
                    sqlx::query_as::<_, (i64, String)>(
                    "UPDATE azami_direct_deliveries SET state = $2, outcome_ms = $3, reason = $4
                     WHERE delivery_id = $1 AND state = 'waiting' RETURNING message_sequence, kind",
                )
                .bind(delivery).bind(state).bind(now).bind(failure).fetch_optional(conn)
                })?;
            let (Some((sequence, kind)), Some(reason)) = (row, failure) else {
                return Ok(None);
            };
            if kind != "message" {
                return Ok(None);
            }
            let body = format!(
                "Message {delivery} is waiting. It could not reach the recipient's window: {reason}"
            );
            let endpoint = query!(&mut tx, |conn| {
                sqlx::query_as::<_, (String, String)>(
                    "INSERT INTO azami_direct_deliveries
                        (delivery_id, kind, team_id, member_id, message_sequence, notice_body)
                     SELECT $1, 'non_delivery', source_team, source_member, sequence, $2
                     FROM azami_messages WHERE sequence = $3 AND source_operator IS NULL
                     ON CONFLICT (delivery_id) DO NOTHING RETURNING team_id, member_id",
                )
                .bind(format!("non-delivery:{delivery}"))
                .bind(body)
                .bind(sequence)
                .fetch_optional(conn)
            })?;
            Ok(endpoint.map(|(team, member)| MessageEndpoint {
                team: RunId(team),
                member: MemberId(member),
            }))
        }
        .await;
        finish(tx, result, true).await
    }
}
