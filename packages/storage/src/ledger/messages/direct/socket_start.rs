//! Durable notice candidates for socket handoffs that have not started.
use super::*;

pub const PREFIX: &str = "start-unconfirmed:";
type SocketStartRow = (String, String, Option<String>, String, String);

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
         SELECT $1, 'non_delivery', e.run_id, $6, NULL, e.sequence, 'socket_start_pending', $3
         FROM azami_ledger_events e WHERE e.run_id = $4 AND e.assignment_id = $5 AND e.event_type = 'assignment_issued'
         ON CONFLICT (delivery_id) DO NOTHING")
        .bind(format!("{PREFIX}{delivery}")).bind(delivery).bind(format!("{node}/{process}"))
        .bind(team).bind(assignment).bind(coordinator).execute(conn)
    })?;
    Ok(())
}

impl Storage {
    /// Pages original processes and committed notices awaiting their first offer.
    ///
    /// # Errors
    /// Returns a read failure.
    pub async fn socket_start_page(
        &self,
        after: &str,
    ) -> Result<Vec<SocketStartRow>, MessageError> {
        let mut read = self.begin_ledger_read().await?;
        let cutoff = read
            .database_time_ms()
            .await?
            .saturating_sub(crate::ledger::report_content::REPORT_RETENTION_MS);
        // Alphabetical bounds work under both SQLite and PostgreSQL collations.
        const PAGE: &str =
            "SELECT delivery_id, reason, offer_route, team_id, member_id
             FROM azami_direct_deliveries
             WHERE delivery_id > $1 AND delivery_id < 'start-unconfirmee'
               AND delivery_id >= 'start-unconfirmed' AND delivery_id LIKE 'start-unconfirmed:%'
               AND state = 'waiting'
               AND (offer_route = 'socket_start_pending' OR (offer_route IS NULL AND outcome_ms > $2))
             ORDER BY delivery_id LIMIT 64";
        let rows = query!(&mut read, |conn| sqlx::query_as(PAGE)
            .bind(after)
            .bind(cutoff)
            .fetch_all(conn));
        read.finish(Ok(())).await?;
        rows
    }

    /// Records an exit after the Worker has verified it and allowed Hook forwarding.
    ///
    /// # Errors
    /// Returns an authentication or write failure.
    pub async fn confirm_socket_exit(
        &self,
        delivery: &str,
        node: &str,
        process: &str,
        (origin, digest): (&str, &[u8; 32]),
    ) -> Result<(), MessageError> {
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let result = async {
            crate::workers::require_worker_on_connection(tx.connection(), node, origin, digest)
                .await?;
            let now = database_time_ms(&mut tx).await?;
            let changed = execute!(&mut tx, |conn| sqlx::query(
                "UPDATE azami_direct_deliveries SET outcome_ms = $3, offer_route = NULL
                 WHERE delivery_id = $1 AND reason = $2 AND offer_route = 'socket_start_pending'"
            )
            .bind(format!("{PREFIX}{delivery}"))
            .bind(format!("{node}/{process}"))
            .bind(now)
            .execute(conn))?;
            Ok(changed != 0)
        }
        .await;
        let changed = finish(tx, result, true).await?;
        #[cfg(feature = "test-fixtures")]
        if changed
            && self
                .lose_prepared_commit_ack
                .swap(false, std::sync::atomic::Ordering::AcqRel)
        {
            return Err(MessageError::CommitUnknown);
        }
        let _ = changed;
        Ok(())
    }
}

pub(in crate::ledger) async fn suppress(
    tx: &mut LedgerWriteTx,
    delivery: &str,
) -> Result<(), MessageError> {
    suppress_unoffered_notice(tx, &format!("{PREFIX}{delivery}")).await
}
