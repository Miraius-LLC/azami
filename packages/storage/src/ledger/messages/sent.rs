//! Sent Messages, with indexed delivery status and bounded previews.

use super::*;

pub struct SentMessage {
    pub message_id: String,
    pub recipient: MessageEndpoint,
    pub preview: Option<String>,
    pub accepted_ms: i64,
    pub delivery_ms: i64,
    pub stage: &'static str,
    pub reason: Option<String>,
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
    expires_ms: i64,
    preview: Option<Vec<u8>>,
    state: Option<String>,
    outcome_ms: Option<i64>,
    started_ms: Option<i64>,
    input_unknown: bool,
    reason: Option<String>,
    awaiting_first_turn: bool,
    route: Option<String>,
    legacy: Option<String>,
    total: i64,
}

const LIMIT: usize = 20;

const RECENT: &str = "WITH selected AS MATERIALIZED (
    SELECT sequence, CAST(0 AS BIGINT) AS total
    FROM azami_messages
    WHERE source_team = $1 AND source_member = $2 AND source_operator IS NULL
    ORDER BY accepted_ms DESC LIMIT 20
)";

macro_rules! unfinished {
    ($indexed:literal, $lookup:literal) => {
        concat!(
            "WITH waiting AS MATERIALIZED (
                SELECT message_sequence FROM azami_direct_deliveries ",
            $indexed,
            "
                WHERE state = 'waiting' AND kind = 'message' AND started_ms IS NULL
            ), selected AS MATERIALIZED (
                SELECT m.sequence, COUNT(*) OVER () AS total
                FROM waiting w CROSS JOIN ",
            $lookup,
            "
                WHERE m.sequence = w.message_sequence AND m.source_team = $1
                    AND m.source_member = $2 AND m.source_operator IS NULL
                ORDER BY m.accepted_ms DESC, m.sequence DESC LIMIT 20
            )"
        )
    };
}

const SQLITE_UNFINISHED: &str = unfinished!(
    "INDEXED BY azami_direct_deliveries_waiting",
    "azami_messages m"
);
// Keep the waiting rows as the outer relation. The lateral point lookup
// prevents the planner from starting with the unbounded sender history.
const POSTGRES_UNFINISHED: &str = unfinished!(
    "",
    "LATERAL (SELECT sequence, source_team, source_member, source_operator, accepted_ms
        FROM azami_messages WHERE sequence = w.message_sequence OFFSET 0) m"
);

const DETAILS: &str = "
    SELECT m.command_id, m.recipient_team, m.recipient_member, m.accepted_ms, m.expires_ms,
           substr(b.body, 1, 240) AS preview, d.state, d.outcome_ms, d.started_ms,
           COALESCE(d.input_unknown, 0) <> 0 AS input_unknown, d.reason,
           COALESCE(s.session_id = '', FALSE) AS awaiting_first_turn,
           d.offer_route AS route, n.state AS legacy, selected.total
    FROM selected JOIN azami_messages m ON m.sequence = selected.sequence
    LEFT JOIN azami_message_bodies b ON b.sequence = m.sequence AND m.expires_ms > $3
    LEFT JOIN azami_direct_deliveries d ON d.delivery_id = 'delivery:message:' || m.command_id
    LEFT JOIN azami_message_notices n ON n.command_id = m.command_id
    LEFT JOIN azami_delivery_seats s ON s.team_id = m.recipient_team AND s.member_id = m.recipient_member
    ORDER BY m.accepted_ms DESC, m.sequence DESC";

fn statement(undelivered: bool, postgres: bool) -> String {
    let selection = match (undelivered, postgres) {
        (false, _) => RECENT,
        (true, false) => SQLITE_UNFINISHED,
        (true, true) => POSTGRES_UNFINISHED,
    };
    format!("{selection}{DETAILS}")
}

impl SentRow {
    fn into_message(self, now: i64) -> SentMessage {
        let (stage, delivery_ms, reason) = if let Some(started) = self.started_ms {
            ("started", started, None)
        } else if self.state.as_deref() == Some("handed_off") {
            (
                "handed_off",
                self.outcome_ms.unwrap_or(self.accepted_ms),
                None,
            )
        } else if self.expires_ms <= now {
            ("unknown", self.expires_ms, Some("expired".into()))
        } else if self.input_unknown {
            (
                "unknown",
                self.outcome_ms.unwrap_or(self.accepted_ms),
                self.reason,
            )
        } else if let Some(legacy) = self
            .legacy
            .as_deref()
            .filter(|_| self.route.as_deref() != Some("direct"))
        {
            match legacy {
                "pending" => ("waiting", self.accepted_ms, Some("legacy_pending".into())),
                _ => (
                    "unknown",
                    self.accepted_ms,
                    Some("legacy_status_unavailable".into()),
                ),
            }
        } else if self.state.is_none() {
            (
                "unknown",
                self.accepted_ms,
                Some("legacy_status_unavailable".into()),
            )
        } else {
            let reason = self.reason.or_else(|| {
                self.awaiting_first_turn
                    .then(|| "awaiting_first_turn".into())
            });
            (
                "waiting",
                self.outcome_ms.unwrap_or(self.accepted_ms),
                reason,
            )
        };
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
            delivery_ms,
            stage,
            reason,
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
        use crate::{ActiveMemberSeat, MemberPlacement};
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
            for seat in current_seats_at(&mut tx.0, binding).await? {
                if team.is_some_and(|team| team.0 != seat.team_id) {
                    continue;
                }
                let role = seat.role(&mut tx.0).await?;
                let team_name = seat
                    .team_name
                    .as_deref()
                    .map(azami_formation::TeamName::parse)
                    .transpose()
                    .map_err(|_| LedgerError::InvalidEvent)?;
                placements.push(MemberPlacement {
                    seat: ActiveMemberSeat {
                        run: RunId(seat.team_id),
                        member: MemberId(seat.member_id),
                        role,
                        team_name,
                    },
                    event_id: seat.placement_event_id,
                    ended: false,
                    inferred_task: None,
                });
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
            Ok::<_, MessageError>((rows, actor, now))
        }
        .await;
        tx.complete(result.is_ok()).await?;
        let (rows, actor, now) = result?;
        (scope.confirm_live)(&actor)?;
        let total = rows.first().map_or(0, |row| row.total);
        Ok(SentMessagePage {
            remaining: u64::try_from(total)
                .unwrap_or_default()
                .saturating_sub(LIMIT as u64),
            messages: rows.into_iter().map(|row| row.into_message(now)).collect(),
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

    fn index_from(migration: &str, name: &str) -> String {
        let marker = format!("CREATE INDEX {name}");
        let start = migration.find(&marker).expect("existing migration index");
        migration[start..].split_once(';').unwrap().0.to_owned()
    }

    #[tokio::test]
    async fn sqlite_sent_lists_use_existing_indexes_and_read_only_bounded_candidates() {
        let source_index = index_from(
            include_str!("../../../migrations/sqlite/0009_team_messages.sql"),
            "azami_messages_source_rate",
        );
        let waiting_index = index_from(
            include_str!("../../../migrations/sqlite/0020_direct_delivery.sql"),
            "azami_direct_deliveries_waiting",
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
             CREATE TABLE azami_message_notices (command_id TEXT PRIMARY KEY, state TEXT);
             CREATE TABLE azami_delivery_seats (
                team_id TEXT, member_id TEXT, session_id TEXT, PRIMARY KEY (team_id, member_id)
             );",
        )
        .execute(&mut db)
        .await
        .unwrap();
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "{source_index}; {waiting_index};"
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
                    let first = rows.into_iter().next().unwrap().into_message(10_027);
                    assert_eq!(first.message_id, "message:c25");
                    assert_eq!(first.stage, "unknown");
                    assert_eq!(first.delivery_ms, 31);
                    assert_eq!(first.reason.as_deref(), Some("Reply was lost"));
                    assert_eq!(first.preview.as_deref(), Some("Held Message"));
                } else {
                    assert_eq!(rows[0].command_id, format!("c{history}"));
                    assert_eq!(
                        rows.into_iter().next().unwrap().into_message(10_027).stage,
                        "started"
                    );
                }
            }
        }
    }
}
