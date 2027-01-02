//! Socket handoffs that have not started, and what their receiver still holds.
//!
//! Each handoff keeps its time in `outcome_ms` until its process exits. A started
//! handoff stays readable for a few minutes, and the newest one stays longer as
//! evidence that the receiver reports its starts.
use super::*;

pub const PREFIX: &str = "start-unconfirmed:";

pub fn valid_socket_process(process: &str) -> bool {
    !process.is_empty() && process.len() <= 96 && !process.contains('/')
}

/// How long a handoff counts toward its receiver's rate limit. The applied
/// limit refills more slowly than the receiver's own, so the receiver has
/// regained its whole burst before an older handoff is forgotten.
pub const RATE_WINDOW_MS: i64 = 6 * 60_000;

/// What one receiving process holds, from committed handoffs.
#[derive(Debug, Default, Clone)]
pub struct ReceiverBacklog {
    pub as_of_ms: i64,
    pub unread: usize,
    /// Handoff times within the rate window, oldest first.
    pub recent_ms: Vec<i64>,
    pub latest_unread_ms: Option<i64>,
    /// The process has reported at least one start.
    pub reports_starts: bool,
}

impl ReceiverBacklog {
    /// Count input offered after this backlog was read.
    pub fn hand_off(&mut self) {
        self.unread += 1;
        self.recent_ms.push(self.as_of_ms);
        self.latest_unread_ms = Some(self.as_of_ms);
    }
}

pub(in crate::ledger) async fn remember(
    tx: &mut LedgerWriteTx,
    delivery: &str,
    node: &str,
    process: &str,
    task: Option<(&str, &str, &str)>,
) -> Result<(), MessageError> {
    let (team, assignment, coordinator) = task.unwrap_or_default();
    let now = database_time_ms(tx).await?;
    let reason = format!("{node}/{process}");
    let started = query!(tx, |conn| {
        sqlx::query_scalar::<_, bool>(
        "INSERT INTO azami_direct_deliveries
           (delivery_id, kind, team_id, member_id, message_sequence, event_sequence, offer_route, reason, outcome_ms)
         SELECT $1, 'non_delivery', CASE WHEN m.source_member IS NULL THEN '' ELSE m.source_team END,
                COALESCE(m.source_member, ''), m.sequence, NULL,
                CASE WHEN d.started_ms IS NULL THEN 'socket_start_pending' ELSE 'suppressed' END, $3, $7
         FROM azami_direct_deliveries d JOIN azami_messages m ON m.sequence = d.message_sequence
         WHERE d.delivery_id = $2 AND d.kind = 'message'
         UNION ALL
         SELECT $1, 'non_delivery', CASE WHEN e.actor_member_id IS NULL THEN '' ELSE e.run_id END,
                COALESCE(e.actor_member_id, ''), NULL, e.sequence,
                CASE WHEN d.started_ms IS NULL THEN 'socket_start_pending' ELSE 'suppressed' END, $3, $7
         FROM azami_direct_deliveries d JOIN azami_ledger_events e ON e.sequence = d.event_sequence
         WHERE d.delivery_id = $2 AND d.kind = 'report'
         UNION ALL
         SELECT $1, 'non_delivery', '', '', d.message_sequence, d.event_sequence,
                CASE WHEN d.started_ms IS NULL THEN 'socket_start_pending' ELSE 'suppressed' END, $3, $7
         FROM azami_direct_deliveries d WHERE d.delivery_id = $2 AND d.kind = 'non_delivery'
         UNION ALL
         SELECT $1, 'non_delivery', e.run_id, $6, NULL, e.sequence, 'socket_start_pending', $3, $7
         FROM azami_ledger_events e WHERE e.run_id = $4 AND e.assignment_id = $5 AND e.event_type = 'assignment_issued'
         ON CONFLICT (delivery_id) DO NOTHING
         RETURNING offer_route = 'suppressed'")
        .bind(format!("{PREFIX}{delivery}")).bind(delivery).bind(&reason)
        .bind(team).bind(assignment).bind(coordinator).bind(now).fetch_optional(conn)
    })?;
    if started == Some(true) {
        forget_earlier_starts(tx, delivery, &reason, now, now).await?;
    }
    Ok(())
}

/// Record that the receiver started this handoff.
pub(in crate::ledger) async fn started(
    tx: &mut LedgerWriteTx,
    delivery: &str,
) -> Result<(), MessageError> {
    let handoff = query!(tx, |conn| {
        sqlx::query_as::<_, (String, Option<i64>)>(
            "UPDATE azami_direct_deliveries SET offer_route = 'suppressed'
             WHERE delivery_id = $1 AND state = 'waiting' AND offer_route = 'socket_start_pending'
             RETURNING reason, outcome_ms",
        )
        .bind(format!("{PREFIX}{delivery}"))
        .fetch_optional(conn)
    })?;
    let Some((process, handed_ms)) = handoff else {
        return suppress(tx, delivery).await;
    };
    let now = database_time_ms(tx).await?;
    forget_earlier_starts(tx, delivery, &process, handed_ms.unwrap_or(now), now).await
}

/// Keep this start as evidence and drop older ones that no limit needs.
async fn forget_earlier_starts(
    tx: &mut LedgerWriteTx,
    delivery: &str,
    process: &str,
    handed_ms: i64,
    now: i64,
) -> Result<(), MessageError> {
    execute!(tx, |conn| {
        sqlx::query(
            "UPDATE azami_direct_deliveries SET state = 'handed_off'
             WHERE state = 'waiting' AND delivery_id LIKE 'start-unconfirmed:%' AND delivery_id <> $1
               AND reason = $2 AND offer_route = 'suppressed'
               AND (outcome_ms IS NULL OR (outcome_ms <= $3 AND outcome_ms <= $4))",
        )
        .bind(format!("{PREFIX}{delivery}"))
        .bind(process)
        .bind(handed_ms)
        .bind(now - RATE_WINDOW_MS)
        .execute(conn)
    })?;
    Ok(())
}

impl Storage {
    /// Read what the process in this window still holds.
    ///
    /// A receiver reads its queue in order. Input handed off before the newest
    /// started one has left the queue, even when its own start was lost. Input
    /// offered without an outcome counts as handed off now. Without an observed launch, use the process that last accepted input here.
    ///
    /// # Errors
    /// Returns a read failure.
    pub async fn receiver_backlog(
        &self,
        node: &str,
        window: &str,
        launch: Option<&str>,
    ) -> Result<ReceiverBacklog, MessageError> {
        let mut read = self.begin_ledger_read().await?;
        let now = transaction_time_ms(&mut read.0).await?;
        let launch = match launch {
            Some(launch) => Some(launch.to_owned()),
            None => query!(&mut read, |conn| {
                sqlx::query_scalar::<_, String>(
                    "SELECT d.reason FROM azami_direct_deliveries d
                     JOIN azami_delivery_references r ON r.delivery_id = substr(d.delivery_id, $3)
                     WHERE d.state = 'waiting' AND d.delivery_id LIKE 'start-unconfirmed:%'
                       AND d.offer_route IN ('socket_start_pending', 'suppressed') AND d.outcome_ms IS NOT NULL
                       AND r.direct_node = $1 AND r.direct_window = $2 AND r.direct_reference IS NOT NULL
                     ORDER BY d.outcome_ms DESC LIMIT 1",
                )
                .bind(node)
                .bind(window)
                .bind(i32::try_from(PREFIX.len() + 1).expect("short notice prefix"))
                .fetch_optional(conn)
            })?
            .and_then(|process| Some(process.rsplit_once(':')?.1.to_owned())),
        };
        let handoffs: Vec<(Option<i64>, bool)> = match &launch {
            Some(launch) => query!(&mut read, |conn| {
                sqlx::query_as(
                    "SELECT outcome_ms, offer_route = 'suppressed'
                     FROM azami_direct_deliveries
                     WHERE state = 'waiting' AND delivery_id LIKE 'start-unconfirmed:%'
                       AND offer_route IN ('socket_start_pending', 'suppressed')
                       AND substr(reason, 1, $1) = $2 AND reason LIKE '%:' || $3",
                )
                .bind(i32::try_from(node.chars().count() + 1).map_err(|_| MessageError::Storage)?)
                .bind(format!("{node}/"))
                .bind(launch)
                .fetch_all(conn)
            })?,
            None => Vec::new(),
        };
        let offered = query!(&mut read, |conn| {
            sqlx::query_scalar::<_, Option<i64>>(
                "SELECT CASE WHEN d.input_unknown = 1 THEN d.outcome_ms END FROM azami_direct_deliveries d
                 WHERE d.state = 'waiting' AND d.offer_route = 'direct' AND d.input_unknown <> 2
                   AND EXISTS (SELECT 1 FROM azami_delivery_references r
                       WHERE r.delivery_id = d.delivery_id AND r.direct_node = $1
                         AND r.direct_window = $2 AND r.direct_reference IS NOT NULL)",
            )
            .bind(node)
            .bind(window)
            .fetch_all(conn)
        })?;
        read.finish(Ok(())).await?;

        let mut backlog = ReceiverBacklog {
            as_of_ms: now,
            ..ReceiverBacklog::default()
        };
        let last_read_ms = handoffs
            .iter()
            .filter_map(|(handed_ms, started)| handed_ms.filter(|_| *started))
            .max();
        backlog.reports_starts = handoffs.iter().any(|(_, started)| *started);
        let offered = offered
            .into_iter()
            .map(|handed_ms| (Some(handed_ms.unwrap_or(now)), false));
        for (handed_ms, started) in handoffs.into_iter().chain(offered) {
            // Rows from before handoff times were recorded cannot be placed in the queue.
            let Some(handed_ms) = handed_ms else { continue };
            if handed_ms > now - RATE_WINDOW_MS {
                backlog.recent_ms.push(handed_ms);
            }
            if !started && last_read_ms.is_none_or(|read| handed_ms > read) {
                backlog.unread += 1;
                backlog.latest_unread_ms = backlog.latest_unread_ms.max(Some(handed_ms));
            }
        }
        backlog.recent_ms.sort_unstable();
        Ok(backlog)
    }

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
                "UPDATE azami_direct_deliveries SET outcome_ms = $3,
                     offer_route = CASE WHEN member_id = '' THEN 'suppressed' END,
                     state = CASE WHEN member_id = '' THEN 'handed_off' ELSE state END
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
        // Input without a sending Member has nobody to notify.
        if let Some((team, member)) = recipient.filter(|(_, member)| !member.is_empty()) {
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
