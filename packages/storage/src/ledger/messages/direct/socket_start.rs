//! Durable notice candidates for socket handoffs that have not started.
use super::*;

pub const PREFIX: &str = "start-unconfirmed:";

pub fn valid_socket_process(process: &str) -> bool {
    !process.is_empty() && process.len() <= 96 && !process.contains('/')
}

pub(in crate::ledger) async fn remember(
    tx: &mut LedgerWriteTx,
    delivery: &str,
    node: &str,
    process: &str,
    task: Option<(&str, &str, &str)>,
) -> Result<(), MessageError> {
    let (team, assignment, coordinator) = task.unwrap_or_default();
    execute!(tx, |conn| {
        sqlx::query(
        "INSERT INTO azami_direct_deliveries
           (delivery_id, kind, team_id, member_id, message_sequence, event_sequence, offer_route, reason)
         SELECT $1, 'non_delivery', m.source_team, m.source_member, m.sequence, NULL, 'socket_start_pending', $3
         FROM azami_direct_deliveries d JOIN azami_messages m ON m.sequence = d.message_sequence
         WHERE d.delivery_id = $2 AND d.kind = 'message' AND d.started_ms IS NULL AND m.source_member IS NOT NULL
         UNION ALL
         SELECT $1, 'non_delivery', e.run_id, e.actor_member_id, NULL, e.sequence, 'socket_start_pending', $3
         FROM azami_direct_deliveries d JOIN azami_ledger_events e ON e.sequence = d.event_sequence
         WHERE d.delivery_id = $2 AND d.kind = 'report' AND d.started_ms IS NULL AND e.actor_member_id IS NOT NULL
         UNION ALL
         SELECT $1, 'non_delivery', e.run_id, $6, NULL, e.sequence, 'socket_start_pending', $3
         FROM azami_ledger_events e WHERE e.run_id = $4 AND e.assignment_id = $5 AND e.event_type = 'assignment_issued'
         ON CONFLICT (delivery_id) DO NOTHING")
        .bind(format!("{PREFIX}{delivery}")).bind(delivery).bind(format!("{node}/{process}"))
        .bind(team).bind(assignment).bind(coordinator).execute(conn)
    })?;
    Ok(())
}

impl Storage {
    /// Pages handoffs whose original process still needs to be checked.
    ///
    /// # Errors
    /// Returns a read failure.
    pub async fn socket_start_page(
        &self,
        after: &(String, String, String),
    ) -> Result<Vec<(String, String, String, String)>, MessageError> {
        let mut read = self.begin_ledger_read().await?;
        const PAGE: &str = "SELECT team_id, member_id, delivery_id, reason
             FROM azami_direct_deliveries
             WHERE state = 'waiting' AND (team_id, member_id, delivery_id) > ($1, $2, $3)
               AND delivery_id LIKE 'start-unconfirmed:%' AND offer_route = 'socket_start_pending'
             ORDER BY team_id, member_id, delivery_id LIMIT 64";
        let rows = query!(&mut read, |conn| sqlx::query_as(PAGE)
            .bind(&after.0)
            .bind(&after.1)
            .bind(&after.2)
            .fetch_all(conn));
        read.finish(Ok(())).await?;
        rows
    }

    /// Records a verified process exit and wakes the notice recipient.
    ///
    /// # Errors
    /// Returns an authentication or write failure.
    pub async fn confirm_socket_exit(
        &self,
        delivery: &str,
        node: &str,
        process: &str,
        (origin, digest): (&str, &[u8; 32]),
        dispatch: impl FnOnce(MessageEndpoint) + Send,
    ) -> Result<(), MessageError> {
        let mut recipient = None;
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let result = async {
            crate::workers::require_worker_on_connection(tx.connection(), node, origin, digest)
                .await?;
            let now = database_time_ms(&mut tx).await?;
            recipient = query!(&mut tx, |conn| sqlx::query_as::<_, (String, String)>(
                "UPDATE azami_direct_deliveries SET outcome_ms = $3, offer_route = NULL
                 WHERE delivery_id = $1 AND reason = $2 AND offer_route = 'socket_start_pending' AND state = 'waiting'
                 RETURNING team_id, member_id"
            )
            .bind(format!("{PREFIX}{delivery}"))
            .bind(format!("{node}/{process}"))
            .bind(now)
            .fetch_optional(conn))?;
            Ok(())
        }
        .await;
        let committed = finish(tx, result, true).await;
        if let Some((team, member)) = recipient {
            // The dispatcher checks committed state, including after an unknown commit.
            dispatch(MessageEndpoint {
                team: RunId(team),
                member: MemberId(member),
            });
            #[cfg(any(test, feature = "test-fixtures"))]
            if committed.is_ok()
                && self
                    .lose_prepared_commit_ack
                    .swap(false, std::sync::atomic::Ordering::AcqRel)
            {
                return Err(MessageError::CommitUnknown);
            }
        }
        committed
    }
}

pub(in crate::ledger) async fn suppress(
    tx: &mut LedgerWriteTx,
    delivery: &str,
) -> Result<(), MessageError> {
    suppress_unoffered_notice(tx, &format!("{PREFIX}{delivery}")).await
}
