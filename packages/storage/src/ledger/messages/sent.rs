//! Sent Messages, with indexed delivery status and bounded previews.

use super::*;

pub struct SentMessage {
    pub message_id: String,
    pub recipient: MessageEndpoint,
    pub preview: Option<String>,
    pub accepted_ms: i64,
    pub delivery_ms: i64,
    pub stage: String,
    pub reason: Option<String>,
    pub awaiting_outcome_at: Option<String>,
    pub unoffered_node: Option<String>,
    pub unoffered_window: Option<String>,
}

pub struct SentMessagePage {
    pub messages: Vec<SentMessage>,
    pub remaining: u64,
}

#[derive(sqlx::FromRow)]
struct SentRow {
    command_id: String,
    recipient_team: String,
    recipient_member: String,
    accepted_ms: i64,
    preview: Option<Vec<u8>>,
    delivery_ms: i64,
    stage: String,
    reason: Option<String>,
    awaiting_outcome_at: Option<String>,
    unoffered_node: Option<String>,
    unoffered_window: Option<String>,
    total: i64,
}

const LIMIT: usize = 20;

const RECENT: &str = "SELECT sequence AS message_sequence
    FROM azami_messages
    WHERE source_team = $1 AND source_member = $2 AND source_operator IS NULL
    ORDER BY accepted_ms DESC, sequence DESC LIMIT 20";

const WAITING: &str = "SELECT message_sequence FROM azami_direct_deliveries
    WHERE state = 'waiting' AND kind = 'message'";
const SQLITE_WAITING: &str = "SELECT message_sequence FROM azami_direct_deliveries
    INDEXED BY azami_direct_deliveries_waiting WHERE state = 'waiting' AND kind = 'message'";
const POSTGRES_LOOKUP: &str = "LATERAL (SELECT sequence, command_id, source_team,
    source_member, source_operator, recipient_team, recipient_member, accepted_ms, expires_ms
    FROM azami_messages WHERE sequence = candidate.message_sequence OFFSET 0) m";

// The old notice's admission is a permit, not a Receipt. Only a hook
// using the full Delivery ID has a Receipt we can look up by Event ID.
// The compact reference is absent from the notice row. Search a bounded
// sequence range in its recipient Team when the exact lookup misses.
const LEGACY_NOTICE_LOOKUP: &str = "LATERAL (SELECT sequence, command_id, source_team,
    source_member, source_operator FROM azami_messages WHERE command_id = n.command_id OFFSET 0) m";
const SQLITE_LEGACY_RECEIPT: &str = "azami_ledger_events e";
const POSTGRES_LEGACY_RECEIPT: &str = "LATERAL (
    SELECT event_id, causation_id, run_id, event_type, occurred_at FROM azami_ledger_events
    WHERE event_id = 'delivery-command:hook-turn-started:' || n.delivery_id OFFSET 0
) e";
const LEGACY_MESSAGE_ROUTE: &str = "d.offer_route IS NULL OR d.offer_route = 'legacy'";
const EXACT_RECEIPT_FILTER: &str =
    "e.event_id = 'delivery-command:hook-turn-started:' || n.delivery_id
    AND e.causation_id = n.delivery_id AND e.run_id = m.recipient_team
    AND e.event_type IN ('delivery_receipt_recorded', 'delivery_receipt_after_end')";
const COMPACT_RECEIPT_WINDOW: i64 = 1024;
const COMPACT_EVENT_FILTER: &str =
    "receipt.event_type IN ('delivery_receipt_recorded', 'delivery_receipt_after_end')
    AND substr(receipt.event_id, 1, 35) = 'delivery-command:hook-turn-started:'
    AND length(receipt.event_id) = 43";

// PostgreSQL can otherwise flatten the correlated query and choose a scan
// of the full Event table. SQLite preserves its loop order with CROSS JOIN.
const POSTGRES_COMPACT_EVENTS: &str = "LATERAL (
    SELECT receipt.sequence, receipt.run_id, receipt.causation_id, receipt.occurred_at
    FROM azami_ledger_events receipt
    WHERE receipt.run_id = ranges.recipient_team
      AND receipt.sequence > ranges.after AND receipt.sequence <= ranges.through
      AND {COMPACT_EVENT_FILTER}
    OFFSET 0
) receipt";

pub(super) const LEGACY_INPUT_ADMITTED: &str = "n.state = 'admitted'";

pub(super) fn legacy_message_evidence_joins(postgres: bool) -> String {
    let legacy_receipt = if postgres {
        POSTGRES_LEGACY_RECEIPT
    } else {
        SQLITE_LEGACY_RECEIPT
    };
    format!(
        "LEFT JOIN azami_message_notices n ON n.command_id = m.command_id
            AND ({LEGACY_MESSAGE_ROUTE})
         LEFT JOIN {legacy_receipt} ON {EXACT_RECEIPT_FILTER}"
    )
}

pub(crate) fn waiting_message_count_sql(clock: &str) -> String {
    format!(
        "SELECT COUNT(*) FROM azami_direct_deliveries d
         JOIN azami_messages m ON m.sequence = d.message_sequence
         WHERE d.team_id = seat.team_id AND d.member_id = seat.member_id AND ({})",
        waiting_message_predicate(clock),
    )
}

pub(super) fn waiting_message_predicate(clock: &str) -> String {
    format!(
        "d.kind = 'message' AND d.state = 'waiting' AND d.started_ms IS NULL
           AND d.offer_route IS DISTINCT FROM 'retired'
           AND m.body_swept = 0 AND m.expires_ms > ({clock})
           AND CASE WHEN {LEGACY_MESSAGE_ROUTE} THEN NOT EXISTS (
               SELECT 1 FROM azami_message_notices n WHERE n.command_id = m.command_id
                 AND (EXISTS (SELECT 1 FROM azami_ledger_events e WHERE {EXACT_RECEIPT_FILTER})
                   OR ({LEGACY_INPUT_ADMITTED} AND EXISTS (
                       SELECT 1 FROM azami_ledger_events receipt
                       WHERE receipt.run_id = m.recipient_team
                         AND receipt.causation_id = n.delivery_id
                         AND receipt.sequence > m.sequence
                         AND receipt.sequence <= m.sequence + {COMPACT_RECEIPT_WINDOW}
                         AND {COMPACT_EVENT_FILTER}
                   )))
           ) ELSE TRUE END"
    )
}

fn statement(undelivered: bool, postgres: bool) -> String {
    let direct_waiting = message_notices::direct_waiting_after_legacy_expiry(postgres, "d");

    let candidates = if undelivered {
        let waiting = if postgres { WAITING } else { SQLITE_WAITING };
        let notice_lookup = if postgres {
            LEGACY_NOTICE_LOOKUP
        } else {
            "azami_messages m"
        };
        format!(
            "{waiting} UNION ALL SELECT m.sequence
             FROM azami_message_notices n CROSS JOIN {notice_lookup}
             WHERE m.command_id = n.command_id
               AND m.source_team = $1 AND m.source_member = $2 AND m.source_operator IS NULL
               AND NOT EXISTS (SELECT 1 FROM azami_direct_deliveries d
                   WHERE d.delivery_id = 'delivery:message:' || m.command_id)"
        )
    } else {
        RECENT.to_owned()
    };
    let lookup = if undelivered && postgres {
        POSTGRES_LOOKUP
    } else {
        "azami_messages m"
    };
    let legacy_evidence = legacy_message_evidence_joins(postgres);
    // Search overlapping windows once per recipient Team. Each match is
    // still checked against its own Message's sequence and Delivery ID.
    let compact_events = if postgres {
        POSTGRES_COMPACT_EVENTS.replace("{COMPACT_EVENT_FILTER}", COMPACT_EVENT_FILTER)
    } else {
        format!(
            "azami_ledger_events receipt
            WHERE receipt.run_id = ranges.recipient_team
              AND receipt.sequence > ranges.after AND receipt.sequence <= ranges.through
              AND {COMPACT_EVENT_FILTER}"
        )
    };
    let selection = if undelivered {
        "SELECT classified.*, COUNT(*) OVER () AS total FROM classified
         WHERE stage IN ('waiting', 'awaiting_confirmation', 'unknown')
         ORDER BY accepted_ms DESC, sequence DESC LIMIT 20"
    } else {
        "SELECT classified.*, CAST(0 AS BIGINT) AS total FROM classified"
    };
    format!(
        "WITH candidate AS MATERIALIZED ({candidates}), facts AS MATERIALIZED (
            SELECT m.sequence, m.command_id, m.recipient_team, m.recipient_member,
                   m.accepted_ms, m.expires_ms, d.state, d.started_ms, d.outcome_ms, d.offer_route,
                   d.reason AS direct_reason,
                   CASE WHEN d.state = 'waiting' AND d.offer_route = 'direct'
                             AND (d.input_unknown = 1
                                  OR (d.input_unknown = 0 AND d.outcome_ms IS NULL))
                             AND s.session_id <> ''
                        THEN s.node_id END AS unresolved_node,
                   CASE WHEN d.offer_route IS NULL AND COALESCE(d.input_unknown, 0) = 0
                             AND s.session_id <> '' THEN s.node_id END AS unoffered_node,
                   s.window_id AS seat_window,
                   COALESCE(d.input_unknown = 1 OR (d.input_unknown = 0 AND d.state = 'waiting'
                       AND d.offer_route = 'direct'), FALSE) AS input_unknown,
                   COALESCE(s.session_id = '', FALSE) AS awaiting_first_turn,
                   CASE WHEN {LEGACY_INPUT_ADMITTED} THEN 'unconfirmed'
                        ELSE CASE n.state
                            WHEN 'pending' THEN 'legacy_pending'
                            WHEN 'expired' THEN CASE WHEN ({direct_waiting})
                                THEN 'legacy_expired_waiting' ELSE 'expired' END
                            WHEN 'skipped_capacity' THEN 'skipped_capacity'
                            WHEN 'suppressed' THEN 'suppressed'
                        END
                   END AS legacy_reason,
                   n.delivery_id AS legacy_delivery_id,
                   e.occurred_at AS exact_handoff_ms
            FROM candidate CROSS JOIN {lookup}
            LEFT JOIN azami_direct_deliveries d
                ON d.delivery_id = 'delivery:message:' || m.command_id
            {legacy_evidence}
            LEFT JOIN azami_delivery_seats s
                ON s.team_id = m.recipient_team AND s.member_id = m.recipient_member
            WHERE m.sequence = candidate.message_sequence
              AND m.source_team = $1 AND m.source_member = $2 AND m.source_operator IS NULL
         ), compact_candidates AS MATERIALIZED (
            SELECT sequence, recipient_team, legacy_delivery_id
            FROM facts WHERE legacy_reason = 'unconfirmed' AND exact_handoff_ms IS NULL
         ), compact_ranges AS (
            SELECT recipient_team, MIN(sequence) AS after, MAX(sequence) + {COMPACT_RECEIPT_WINDOW} AS through
            FROM (
                SELECT recipient_team, sequence, SUM(new_range) OVER (
                    PARTITION BY recipient_team ORDER BY sequence ROWS UNBOUNDED PRECEDING
                ) AS range_number
                FROM (
                    SELECT recipient_team, sequence,
                           CASE WHEN sequence > LAG(sequence) OVER (
                               PARTITION BY recipient_team ORDER BY sequence
                           ) + {COMPACT_RECEIPT_WINDOW} THEN 1 ELSE 0 END AS new_range
                    FROM compact_candidates
                ) gaps
            ) grouped
            GROUP BY recipient_team, range_number
         ), compact_events AS MATERIALIZED (
            SELECT receipt.sequence, receipt.run_id, receipt.causation_id, receipt.occurred_at
            FROM compact_ranges ranges CROSS JOIN {compact_events}
         ), compact_handoffs AS (
            SELECT c.sequence, MIN(e.occurred_at) AS handoff_ms
            FROM compact_candidates c JOIN compact_events e
              ON e.run_id = c.recipient_team AND e.causation_id = c.legacy_delivery_id
             AND e.sequence > c.sequence AND e.sequence <= c.sequence + {COMPACT_RECEIPT_WINDOW}
            GROUP BY c.sequence
         ), classified AS (
            SELECT facts.*, COALESCE(exact_handoff_ms, compact_handoffs.handoff_ms) AS legacy_handoff_ms,
                   CASE
                       WHEN started_ms IS NOT NULL THEN 'started'
                       WHEN (state = 'handed_off' AND (direct_reason IS DISTINCT FROM 'codex_queued'
                            OR expires_ms > $3)) OR exact_handoff_ms IS NOT NULL
                            OR compact_handoffs.handoff_ms IS NOT NULL THEN 'handed_off'
                       WHEN state IS NULL AND legacy_delivery_id IS NULL THEN 'untracked'
                       WHEN offer_route = 'retired' THEN 'not_delivered'
                       WHEN direct_reason = 'codex_queued' THEN
                           CASE WHEN expires_ms <= $3 THEN 'awaiting_confirmation' ELSE 'waiting' END
                       WHEN expires_ms <= $3 THEN 'unknown'
                       WHEN direct_reason = '{reconciling}' THEN 'awaiting_confirmation'
                       WHEN input_unknown THEN 'unknown'
                       WHEN legacy_reason IN ('legacy_pending', 'legacy_expired_waiting') THEN 'waiting'
                       WHEN legacy_reason IS NOT NULL THEN 'unknown'
                       ELSE 'waiting'
                   END AS stage
            FROM facts
            LEFT JOIN compact_handoffs ON compact_handoffs.sequence = facts.sequence
         ), selected AS MATERIALIZED ({selection})
         SELECT command_id, recipient_team, recipient_member, accepted_ms,
                substr(b.body, 1, 240) AS preview, total,
                CASE WHEN stage = 'untracked' THEN 'unknown' ELSE stage END AS stage,
                CASE
                    WHEN stage = 'started' THEN started_ms
                    WHEN stage = 'handed_off' THEN COALESCE(outcome_ms, legacy_handoff_ms, accepted_ms)
                    WHEN stage = 'unknown' AND expires_ms <= $3 THEN expires_ms
                    ELSE COALESCE(outcome_ms, accepted_ms)
                END AS delivery_ms,
                CASE
                    WHEN stage IN ('waiting', 'handed_off', 'awaiting_confirmation')
                         AND direct_reason = 'codex_queued' THEN direct_reason
                    WHEN stage IN ('started', 'handed_off') THEN NULL
                    WHEN stage = 'untracked' THEN 'unconfirmed'
                    WHEN expires_ms <= $3 AND stage <> 'not_delivered' THEN 'expired'
                    WHEN legacy_reason = 'legacy_expired_waiting' THEN '{LEGACY_EXPIRED_WAITING}'
                    ELSE COALESCE(direct_reason, legacy_reason,
                        CASE WHEN awaiting_first_turn THEN 'awaiting_first_turn' END)
                END AS reason,
                CASE WHEN stage = 'unknown' AND expires_ms > $3
                     THEN unresolved_node END AS awaiting_outcome_at,
                CASE WHEN stage = 'waiting' AND expires_ms > $3 THEN unoffered_node END AS unoffered_node,
                CASE WHEN stage = 'waiting' AND expires_ms > $3 AND unoffered_node IS NOT NULL
                     THEN seat_window END AS unoffered_window
         FROM selected
         LEFT JOIN azami_message_bodies b ON b.sequence = selected.sequence AND expires_ms > $3
         ORDER BY accepted_ms DESC, selected.sequence DESC",
        reconciling = direct::CODEX_RECONCILING
    )
}

impl SentRow {
    fn into_message(self) -> SentMessage {
        SentMessage {
            message_id: message_id(&self.command_id),
            recipient: MessageEndpoint {
                team: RunId(self.recipient_team),
                member: MemberId(self.recipient_member),
            },
            preview: self.preview.map(|bytes| {
                let end =
                    std::str::from_utf8(&bytes).map_or_else(|error| error.valid_up_to(), str::len);
                String::from_utf8_lossy(&bytes[..end]).into_owned()
            }),
            accepted_ms: self.accepted_ms,
            delivery_ms: self.delivery_ms,
            reason: self
                .reason
                .and_then(|marker| direct::reason::sender_reason(&self.stage, marker)),
            stage: self.stage,
            awaiting_outcome_at: self.awaiting_outcome_at,
            unoffered_node: self.unoffered_node,
            unoffered_window: self.unoffered_window,
        }
    }
}

impl Storage {
    /// Resolve current Message senders without loading Team histories.
    ///
    /// # Errors
    /// Returns a Worker registration or placement read error.
    pub async fn sent_message_seats(
        &self,
        binding: &SeatBinding,
        credential: (&str, &[u8; 32]),
        team: Option<&RunId>,
    ) -> Result<Vec<crate::MemberPlacement>, MessageError> {
        let mut tx = self.begin_ledger_read().await?;
        let result = async {
            crate::workers::require_worker_on_connection(
                tx.0.connection(),
                &binding.node_id,
                credential.0,
                credential.1,
            )
            .await?;
            let mut placements = Vec::new();
            for seat in current_message_seats_at(&mut tx.0, binding).await? {
                if team.is_some_and(|team| team.0 != seat.team_id) {
                    continue;
                }
                placements.push(seat.into_member_placement(&mut tx.0).await?);
            }
            Ok::<_, MessageError>(placements)
        }
        .await;
        tx.0.complete(result.is_ok()).await?;
        result
    }

    /// List recent sent recipients, or the latest unresolved ones.
    ///
    /// # Errors
    /// Returns an authority or Storage error without exposing the outbox.
    pub async fn sent_messages(
        &self,
        scope: MessageScope<'_>,
        undelivered: bool,
    ) -> Result<SentMessagePage, MessageError> {
        let mut tx = self.begin_ledger_read().await?.0;
        let result = async {
            let actor = current_message_source(&mut tx, scope).await?;
            (scope.confirm_live)(&actor)?;
            let now = transaction_time_ms(&mut tx).await?;
            let sql = statement(
                undelivered,
                matches!(tx.connection(), LedgerConnection::Postgres(_)),
            );
            let rows = read_rows(&mut tx, &sql, &actor.endpoint, now).await?;
            Ok::<_, MessageError>((rows, actor))
        }
        .await;
        tx.complete(result.is_ok()).await?;
        let (rows, actor) = result?;
        (scope.confirm_live)(&actor)?;
        let total = rows.first().map_or(0, |row| row.total);
        Ok(SentMessagePage {
            remaining: u64::try_from(total)
                .unwrap_or_default()
                .saturating_sub(LIMIT as u64),
            messages: rows.into_iter().map(SentRow::into_message).collect(),
        })
    }
}

async fn read_rows(
    tx: &mut LedgerTransaction,
    sql: &str,
    endpoint: &MessageEndpoint,
    now: i64,
) -> Result<Vec<SentRow>, MessageError> {
    query!(tx, |conn| {
        sqlx::query_as::<_, SentRow>(sqlx::AssertSqlSafe(sql))
            .bind(&endpoint.team.0)
            .bind(&endpoint.member.0)
            .bind(now)
            .fetch_all(conn)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::{Connection as _, SqliteConnection};
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    const CLASSIFICATION_FIXTURE: &str = "
        CREATE TEMP TABLE azami_messages (
            sequence INTEGER PRIMARY KEY, command_id TEXT UNIQUE, source_team TEXT,
            source_member TEXT, source_operator TEXT, recipient_team TEXT,
            recipient_member TEXT, accepted_ms BIGINT, expires_ms BIGINT
        );
        CREATE TEMP TABLE azami_message_bodies (sequence INTEGER PRIMARY KEY, body BYTEA);
        CREATE TEMP TABLE azami_direct_deliveries (
            delivery_id TEXT PRIMARY KEY, team_id TEXT, member_id TEXT, message_sequence INTEGER,
            kind TEXT, state TEXT, outcome_ms BIGINT, started_ms BIGINT,
            input_unknown INTEGER, reason TEXT, offer_route TEXT
        );
        CREATE INDEX azami_direct_deliveries_waiting
            ON azami_direct_deliveries (team_id, member_id, message_sequence) WHERE state = 'waiting';
        CREATE TEMP TABLE azami_message_notices (command_id TEXT PRIMARY KEY, state TEXT, delivery_id TEXT);
        CREATE TEMP TABLE azami_ledger_events (
            sequence BIGINT PRIMARY KEY, event_id TEXT UNIQUE, causation_id TEXT, run_id TEXT,
            event_type TEXT, occurred_at BIGINT
        );
        CREATE INDEX azami_ledger_events_run_sequence ON azami_ledger_events (run_id, sequence);
        CREATE TEMP TABLE azami_delivery_seats (
            team_id TEXT, member_id TEXT, session_id TEXT, node_id TEXT, window_id TEXT,
            PRIMARY KEY (team_id, member_id)
        );
        INSERT INTO azami_delivery_seats VALUES ('destination', 'member', 'session', 'recipient-node', 'window');
        INSERT INTO azami_messages VALUES
            (31, 'delivered', 'team', 'me', NULL, 'destination', 'member', 31, 1000),
            (30, 'old-pending', 'team', 'me', NULL, 'destination', 'member', 30, 1000),
            (29, 'direct-pending', 'team', 'me', NULL, 'destination', 'member', 29, 1000),
            (26, 'only-admitted', 'team', 'me', NULL, 'destination', 'member', 28, 1000),
            (27, 'no-delivery', 'team', 'me', NULL, 'destination', 'member', 27, 1000),
            (28, 'compact-receipt', 'team', 'me', NULL, 'destination', 'member', 26, 1000),
            (25, 'confirmed-refusal', 'team', 'me', NULL, 'destination', 'member', 25, 1000),
            (24, 'expired-unoffered', 'team', 'me', NULL, 'destination', 'member', 24, 1000),
            (23, 'expired-reserved', 'team', 'me', NULL, 'destination', 'member', 23, 1000);
        INSERT INTO azami_message_notices VALUES
            ('delivered', 'admitted', 'delivery:message:delivered'),
            ('old-pending', 'pending', 'delivery:message:old-pending'),
            ('only-admitted', 'admitted', 'delivery:message:only-admitted'),
            ('compact-receipt', 'admitted', 'delivery:message:compact-receipt'),
            ('expired-unoffered', 'expired', 'delivery:message:expired-unoffered'),
            ('expired-reserved', 'expired', 'delivery:message:expired-reserved');
        INSERT INTO azami_ledger_events VALUES
            (52, 'delivery-command:hook-turn-started:delivery:message:delivered',
              'delivery:message:delivered', 'destination', 'delivery_receipt_recorded', 52),
            (53, 'delivery-command:hook-turn-started:delivery:message:only-admitted',
              'delivery:message:only-admitted', 'other-team', 'delivery_receipt_recorded', 53),
            (1052, 'delivery-command:hook-turn-started:ab12cd34',
              'delivery:message:compact-receipt', 'destination', 'delivery_receipt_recorded', 54),
            (56, 'delivery-command:hook-turn-started:ab12cd35',
              'delivery:message:only-admitted', 'other-team', 'delivery_receipt_after_end', 56),
            (57, 'delivery-command:hook-turn-started:ab12cd36',
              'delivery:message:only-admitted', 'destination', 'delivery_input_admitted', 57),
            (1051, 'delivery-command:hook-turn-started:ab12cd37',
              'delivery:message:only-admitted', 'destination', 'delivery_receipt_recorded', 58),
            (59, 'delivery-command:hook-turn-started:ab12cd38',
              'delivery:message:delivered', 'destination', 'delivery_receipt_recorded', 51),
            (60, 'delivery-command:hook-turn-started:ab12cd39',
              'delivery:message:different-delivery', 'destination', 'delivery_receipt_recorded', 60),
            (55, 'message-notice-offer:delivery:message:expired-reserved:old:1',
                'delivery:message:expired-reserved', 'destination', 'delivery_fenced_offer_reserved', 55);
        INSERT INTO azami_direct_deliveries VALUES
            ('delivery:message:delivered', 'destination', 'member', 31,
                'message', 'waiting', NULL, NULL, 0, NULL, 'legacy'),
            ('delivery:message:direct-pending', 'destination', 'member', 29,
                'message', 'waiting', 50, NULL, 0, 'Window busy', 'direct'),
            ('delivery:message:confirmed-refusal', 'destination', 'member', 25,
                'message', 'waiting', 55, NULL, 2, 'Input refused', 'direct'),
            ('delivery:message:expired-unoffered', 'destination', 'member', 24,
                'message', 'waiting', NULL, NULL, 0, NULL, NULL),
            ('delivery:message:expired-reserved', 'destination', 'member', 23,
                'message', 'waiting', NULL, NULL, 0, NULL, NULL);
        WITH RECURSIVE keys(n) AS (VALUES (1) UNION ALL SELECT n+1 FROM keys WHERE n<19)
        INSERT INTO azami_messages
            SELECT n, 'older-'||n, 'team', 'me', NULL, 'destination', 'member',
                   CASE WHEN n = 8 THEN 9 ELSE n END, 1000 FROM keys;
        INSERT INTO azami_direct_deliveries
            SELECT 'delivery:message:'||command_id, 'destination', 'member', sequence,
                   'message', 'waiting', NULL, NULL, 0, NULL, 'direct'
            FROM azami_messages WHERE command_id LIKE 'older-%';";

    #[tokio::test]
    async fn sqlite_classifies_legacy_and_direct_sent_messages() {
        let mut connection = SqliteConnection::connect("sqlite::memory:").await.unwrap();
        check_classification(LedgerConnection::Sqlite(&mut connection)).await;
    }

    #[tokio::test]
    #[ignore = "requires the disposable PostgreSQL service supplied by CI"]
    async fn postgres_classifies_legacy_and_direct_sent_messages() {
        let database = crate::PostgresDatabase::create().await.unwrap();
        let url = database.url();
        let mut connection = sqlx::PgConnection::connect(url).await.unwrap();
        check_classification(LedgerConnection::Postgres(&mut connection)).await;
    }

    async fn check_classification(mut connection: LedgerConnection<'_>) {
        match &mut connection {
            LedgerConnection::Sqlite(db) => sqlx::raw_sql(CLASSIFICATION_FIXTURE)
                .execute(&mut **db)
                .await
                .map(|_| ()),
            LedgerConnection::Postgres(db) => sqlx::raw_sql(CLASSIFICATION_FIXTURE)
                .execute(&mut **db)
                .await
                .map(|_| ()),
        }
        .unwrap();
        for undelivered in [false, true] {
            let sql = statement(
                undelivered,
                matches!(connection, LedgerConnection::Postgres(_)),
            );
            macro_rules! read {
                ($db:expr) => {
                    sqlx::query_as::<_, SentRow>(sqlx::AssertSqlSafe(sql.as_str()))
                        .bind("team")
                        .bind("me")
                        .bind(100_i64)
                        .fetch_all($db)
                        .await
                };
            }
            let rows = match &mut connection {
                LedgerConnection::Sqlite(db) => read!(&mut **db),
                LedgerConnection::Postgres(db) => read!(&mut **db),
            }
            .unwrap();
            assert_eq!(rows.len(), LIMIT);
            let offered = rows
                .iter()
                .find(|row| row.command_id == "older-19")
                .unwrap();
            assert_eq!(offered.stage, "unknown");
            assert_eq!(
                offered.awaiting_outcome_at.as_deref(),
                Some("recipient-node")
            );
            let mut visible = rows.iter();
            if undelivered {
                assert!(!rows.iter().any(|row| {
                    matches!(
                        row.command_id.as_str(),
                        "delivered" | "no-delivery" | "compact-receipt"
                    )
                }));
                assert_eq!(rows[0].total - LIMIT as i64, 5);
            } else {
                assert_eq!(rows.last().unwrap().command_id, "older-9");
                let delivered = visible.next().unwrap();
                assert_eq!(delivered.command_id, "delivered");
                assert_eq!(delivered.stage, "handed_off");
                // The exact ID wins over the compact Receipt at time 51.
                assert_eq!(delivered.delivery_ms, 52);
                assert_eq!(delivered.reason, None);
                assert_eq!(delivered.total, 0);
            }
            let legacy = visible.next().unwrap();
            assert_eq!(legacy.command_id, "old-pending");
            assert_eq!(legacy.stage, "waiting");
            assert_eq!(legacy.reason.as_deref(), Some("legacy_pending"));
            let direct = visible.next().unwrap();
            assert_eq!(direct.command_id, "direct-pending");
            assert_eq!(direct.stage, "unknown");
            assert_eq!(direct.reason.as_deref(), Some("Window busy"));
            assert_eq!(direct.awaiting_outcome_at, None);
            // Both Receipts are in the shared range, but neither matches this notice.
            let admitted = visible.next().unwrap();
            assert_eq!(admitted.command_id, "only-admitted");
            assert_eq!(admitted.stage, "unknown");
            assert_eq!(admitted.reason.as_deref(), Some("unconfirmed"));
            if !undelivered {
                let untracked = visible.next().unwrap();
                assert_eq!(untracked.command_id, "no-delivery");
                assert_eq!(untracked.stage, "unknown");
                assert_eq!(untracked.reason.as_deref(), Some("unconfirmed"));
                // A Receipt exactly 1,024 sequences after the Message still counts.
                let compact = visible.next().unwrap();
                assert_eq!(compact.command_id, "compact-receipt");
                assert_eq!(compact.stage, "handed_off");
                assert_eq!(compact.delivery_ms, 54);
                assert_eq!(compact.reason, None);
                assert_eq!(compact.awaiting_outcome_at, None);
            }
            let confirmed_refusal = visible.next().unwrap();
            assert_eq!(confirmed_refusal.command_id, "confirmed-refusal");
            assert_eq!(confirmed_refusal.stage, "waiting");
            assert_eq!(confirmed_refusal.reason.as_deref(), Some("Input refused"));
            let expired_unoffered = visible.next().unwrap();
            assert_eq!(expired_unoffered.command_id, "expired-unoffered");
            assert_eq!(expired_unoffered.stage, "waiting");
            assert_eq!(
                expired_unoffered.reason.as_deref(),
                Some(LEGACY_EXPIRED_WAITING)
            );
            let expired_reserved = visible.next().unwrap();
            assert_eq!(expired_reserved.command_id, "expired-reserved");
            assert_eq!(expired_reserved.stage, "unknown");
            assert_eq!(expired_reserved.reason.as_deref(), Some("expired"));
        }
        check_waiting_count(connection).await;
    }

    async fn check_waiting_count(mut connection: LedgerConnection<'_>) {
        let setup = "ALTER TABLE azami_messages ADD COLUMN body_swept INTEGER NOT NULL DEFAULT 0;
             INSERT INTO azami_direct_deliveries VALUES
                 ('delivery:message:compact-receipt', 'destination', 'member', 28,
                     'message', 'waiting', NULL, NULL, 0, NULL, 'legacy'),
                 ('delivery:message:only-admitted', 'destination', 'member', 26,
                     'message', 'waiting', NULL, NULL, 0, NULL, 'legacy');
             UPDATE azami_direct_deliveries SET reason = 'codex_queued' WHERE message_sequence = 29;
             UPDATE azami_direct_deliveries SET input_unknown = 1 WHERE message_sequence = 19;
             UPDATE azami_direct_deliveries SET member_id = delivery_id;";
        match &mut connection {
            LedgerConnection::Sqlite(db) => {
                sqlx::raw_sql(setup).execute(&mut **db).await.map(|_| ())
            }
            LedgerConnection::Postgres(db) => {
                sqlx::raw_sql(setup).execute(&mut **db).await.map(|_| ())
            }
        }
        .unwrap();

        let waiting = waiting_message_count_sql("100");
        let sql = format!(
            "SELECT ({waiting}) FROM (SELECT 'destination' AS team_id,
                CAST($1 AS TEXT) AS member_id) seat"
        );
        for (message, expected) in [
            ("delivered", 0_i64),
            ("compact-receipt", 0),
            ("only-admitted", 1),
            ("direct-pending", 1),
            ("older-19", 1),
        ] {
            macro_rules! count {
                ($db:expr) => {
                    sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(sql.as_str()))
                        .bind(format!("delivery:message:{message}"))
                        .fetch_one($db)
                        .await
                };
            }
            let count = match &mut connection {
                LedgerConnection::Sqlite(db) => count!(&mut **db),
                LedgerConnection::Postgres(db) => count!(&mut **db),
            }
            .unwrap();
            assert_eq!(count, expected, "{message}");
        }
    }

    fn index_from(migration: &str, name: &str) -> String {
        let marker = format!("CREATE INDEX {name}");
        let start = migration.find(&marker).expect("existing migration index");
        migration[start..].split_once(';').unwrap().0.to_owned()
    }

    #[tokio::test]
    async fn sqlite_sent_lists_use_existing_indexes_and_read_only_bounded_candidates() {
        let source_index = index_from(
            include_str!("../../../migrations/sqlite/0001_v003_baseline.sql"),
            "azami_messages_source_rate",
        );
        let waiting_index = index_from(
            include_str!("../../../migrations/sqlite/0001_v003_baseline.sql"),
            "azami_direct_deliveries_waiting",
        );
        let ledger_index = index_from(
            include_str!("../../../migrations/sqlite/0001_v003_baseline.sql"),
            "azami_ledger_events_run_sequence",
        );
        let mut db = SqliteConnection::connect("sqlite::memory:").await.unwrap();
        sqlx::raw_sql(
            "CREATE TABLE azami_messages (
                sequence INTEGER PRIMARY KEY, command_id TEXT UNIQUE, source_team TEXT,
                source_member TEXT, source_operator TEXT, recipient_team TEXT,
                recipient_member TEXT, accepted_ms INTEGER, expires_ms INTEGER
             );
             CREATE TABLE azami_message_bodies (sequence INTEGER PRIMARY KEY, body BLOB);
             CREATE TABLE azami_direct_deliveries (
                delivery_id TEXT PRIMARY KEY, team_id TEXT, member_id TEXT, message_sequence INTEGER,
                kind TEXT, state TEXT, outcome_ms INTEGER, started_ms INTEGER,
                input_unknown INTEGER, reason TEXT, offer_route TEXT
             );
             CREATE TABLE azami_message_notices (command_id TEXT PRIMARY KEY, state TEXT, delivery_id TEXT);
             CREATE TABLE azami_ledger_events (
                sequence INTEGER PRIMARY KEY, event_id TEXT UNIQUE, causation_id TEXT,
                run_id TEXT, event_type TEXT, occurred_at INTEGER
             );
             CREATE TABLE azami_delivery_seats (
                team_id TEXT, member_id TEXT, session_id TEXT, node_id TEXT, window_id TEXT,
            PRIMARY KEY (team_id, member_id)
             );",
        )
        .execute(&mut db)
        .await
        .unwrap();
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "{source_index}; {waiting_index}; {ledger_index};"
        )))
        .execute(&mut db)
        .await
        .unwrap();
        sqlx::raw_sql(
            "WITH RECURSIVE keys(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM keys WHERE n<126)
             INSERT INTO azami_messages
             SELECT n, 'c'||n, 'team', CASE WHEN n=26 THEN 'other' ELSE 'me' END,
                    NULL, 'destination', 'recipient', n, 99999 FROM keys;
             INSERT INTO azami_direct_deliveries
             SELECT 'delivery:message:'||command_id, recipient_team, recipient_member, sequence,
                    'message', CASE WHEN sequence<=26 THEN 'waiting' ELSE 'handed_off' END,
                    CASE WHEN sequence=25 THEN 31 WHEN sequence>26 THEN accepted_ms+1 ELSE NULL END,
                    CASE WHEN sequence>26 THEN accepted_ms+2 ELSE NULL END,
                    sequence=25, CASE WHEN sequence=25 THEN 'Reply was lost' ELSE NULL END, 'direct'
             FROM azami_messages;
             INSERT INTO azami_message_bodies VALUES (25, CAST('Held Message' AS BLOB));
             INSERT INTO azami_direct_deliveries
             VALUES ('failure-notice', 'team', 'me', 25, 'non_delivery', 'waiting', NULL, NULL, 0, NULL, 'direct');",
        )
        .execute(&mut db)
        .await
        .unwrap();

        let mut work = [0; 2];
        for history in [126, 10_026] {
            if history == 10_026 {
                sqlx::raw_sql(
                    "WITH RECURSIVE keys(n) AS (VALUES(127) UNION ALL SELECT n+1 FROM keys WHERE n<10026)
                     INSERT INTO azami_messages
                     SELECT n, 'c'||n, 'team', 'me', NULL, 'destination', 'recipient', n, 99999 FROM keys;
                     INSERT INTO azami_direct_deliveries
                     SELECT 'delivery:message:'||command_id, recipient_team, recipient_member, sequence,
                            'message', 'handed_off', accepted_ms+1, accepted_ms+2, 0, NULL, 'direct'
                     FROM azami_messages WHERE sequence>126;",
                )
                .execute(&mut db)
                .await
                .unwrap();
            }
            let unfinished_rows: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM azami_direct_deliveries
                 WHERE state = 'waiting' AND kind = 'message' AND started_ms IS NULL",
            )
            .fetch_one(&mut db)
            .await
            .unwrap();
            assert_eq!(unfinished_rows, 26);
            for (slot, undelivered) in [false, true].into_iter().enumerate() {
                let sql = statement(undelivered, false);
                let plan = sqlx::query_as::<_, (i64, i64, i64, String)>(sqlx::AssertSqlSafe(
                    format!("EXPLAIN QUERY PLAN {sql}"),
                ))
                .bind("team")
                .bind("me")
                .bind(10_027_i64)
                .fetch_all(&mut db)
                .await
                .unwrap();
                let details: Vec<_> = plan.iter().map(|row| row.3.as_str()).collect();
                assert!(
                    details.iter().any(|line| {
                        line.contains("SEARCH e USING INDEX") && line.contains("(event_id=?)")
                    }),
                    "{details:?}"
                );
                assert!(
                    details.iter().any(|line| {
                        line.contains("azami_ledger_events_run_sequence (run_id=? AND sequence>? AND sequence<?)")
                    }),
                    "{details:?}"
                );
                if undelivered {
                    assert!(
                        details
                            .iter()
                            .any(|line| line.contains("azami_direct_deliveries_waiting")),
                        "{details:?}"
                    );
                    assert!(
                        details
                            .iter()
                            .any(|line| line.contains("SEARCH m USING INTEGER PRIMARY KEY")),
                        "{details:?}"
                    );
                } else {
                    assert!(
                        details
                            .iter()
                            .any(|line| line.contains("azami_messages_source_rate")),
                        "{details:?}"
                    );
                }
                let steps = Arc::new(AtomicUsize::new(0));
                let signal = steps.clone();
                db.lock_handle()
                    .await
                    .unwrap()
                    .set_progress_handler(1, move || {
                        signal.fetch_add(1, Ordering::Relaxed);
                        true
                    });
                // The measured operation is the same single statement as the
                // runtime read, including candidate selection and point joins.
                let rows = sqlx::query_as::<_, SentRow>(sqlx::AssertSqlSafe(sql.as_str()))
                    .bind("team")
                    .bind("me")
                    .bind(10_027_i64)
                    .fetch_all(&mut db)
                    .await
                    .unwrap();
                db.lock_handle().await.unwrap().remove_progress_handler();
                assert_eq!(rows.len(), LIMIT);
                let visits = steps.load(Ordering::Relaxed);
                assert!(visits > 0);
                if history == 126 {
                    work[slot] = visits;
                } else {
                    // Cached and uncached SQLite statements can differ by setup opcodes.
                    // A scan across the added 9,900 rows exceeds this bound.
                    assert!(
                        visits <= work[slot] + 64,
                        "{undelivered}: {visits} vs {}: {details:?}",
                        work[slot]
                    );
                }
                println!(
                    "history={history} undelivered={undelivered} queries=1 candidates={} results={} sqlite_steps={visits} plan={details:?}",
                    if undelivered {
                        unfinished_rows
                    } else {
                        LIMIT as i64
                    },
                    rows.len()
                );
                if undelivered {
                    assert_eq!(rows[0].total, 25);
                    let first = rows.into_iter().next().unwrap().into_message();
                    assert_eq!(first.message_id, "message:c25");
                    assert_eq!(first.stage, "unknown");
                    assert_eq!(first.delivery_ms, 31);
                    assert_eq!(first.reason.as_deref(), Some("Reply was lost"));
                    assert_eq!(first.preview.as_deref(), Some("Held Message"));
                } else {
                    assert_eq!(rows[0].command_id, format!("c{history}"));
                    assert_eq!(
                        rows.into_iter().next().unwrap().into_message().stage,
                        "started"
                    );
                }
            }
        }
    }
}
