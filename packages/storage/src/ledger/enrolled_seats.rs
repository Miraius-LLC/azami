//! Limit enrolled-create occupancy reads before decoding or replaying the Ledger.

use std::collections::HashSet;

use azami_formation::{MemberId, RoleId, RunId, RunTransition, SeatBinding, SeatingChange};

use super::{
    EventRow, LedgerConnection, LedgerError, LedgerEvent, LedgerTransaction, visit_team_histories,
};

// The named Team projection contains only active Teams. Active unnamed
// histories can still hold seats, so also consider their start events.
// Read binding keys from the v1 event codec to select candidates. Replay
// resolves vacated or moved seats.
#[cfg(test)]
macro_rules! histories_sql {
    ($targets:literal, $node:literal, $pane:literal $(,)?) => {
    concat!(
        "WITH targets(node_id, pane_id) AS (", $targets, "),
         active AS (
             SELECT run_id FROM azami_active_team_names
             UNION ALL
             SELECT started.run_id FROM azami_ledger_events AS started
             WHERE started.event_type IN ('run_started', 'run_started_with_communication')
               AND NOT EXISTS (
                   SELECT 1 FROM azami_active_team_names AS named
                   WHERE named.run_id = started.run_id
               )
               AND NOT EXISTS (
                   SELECT 1 FROM azami_ledger_events AS ended
                   WHERE ended.run_id = started.run_id AND ended.event_type = 'run_ended'
               )
         )
         SELECT sequence, event_id, run_id, assignment_id, event_type, schema_version,
                occurred_at, source_at, actor_member_id, actor_role_id, actor_session_id,
                node_id, command_id, causation_id, transition, actor_kind, actor_operator_id
         FROM azami_ledger_events
         WHERE run_id IN (
             SELECT active.run_id FROM active WHERE EXISTS (
                 SELECT 1 FROM azami_ledger_events AS seat
                 JOIN targets ON targets.node_id = ", $node, " AND targets.pane_id = ", $pane, "
                 WHERE seat.run_id = active.run_id
                   AND seat.event_type IN ('member_seated_with_actor', 'member_transferred', 'member_reseated', 'member_rebound')
             )
         )
         ORDER BY run_id, sequence"
    )
    };
}

#[cfg(test)]
pub(super) async fn visit_target_histories(
    connection: LedgerConnection<'_>,
    targets: &HashSet<(String, String)>,
    visit: impl FnMut(&mut Vec<LedgerEvent>) -> Result<(), LedgerError>,
) -> Result<(), LedgerError> {
    if targets.is_empty() {
        return Ok(());
    }
    let pairs = targets.iter().collect::<Vec<_>>();
    let input = serde_json::to_string(&pairs).map_err(|_| LedgerError::InvalidCommand)?;
    let mut rows = match connection {
        LedgerConnection::Sqlite(conn) => {
            const SQL: &str = histories_sql!(
                "SELECT json_extract(value, '$[0]'), json_extract(value, '$[1]') FROM json_each($1)",
                "json_extract(seat.transition, '$.' || seat.event_type || '.binding.node_id')",
                "json_extract(seat.transition, '$.' || seat.event_type || '.binding.pane_id')",
            );
            sqlx::query_as::<_, EventRow>(SQL).bind(&input).fetch(conn)
        }
        LedgerConnection::Postgres(conn) => {
            const SQL: &str = histories_sql!(
                "SELECT value ->> 0, value ->> 1 FROM json_array_elements(CAST($1 AS json))",
                "CAST(seat.transition AS jsonb) -> seat.event_type -> 'binding' ->> 'node_id'",
                "CAST(seat.transition AS jsonb) -> seat.event_type -> 'binding' ->> 'pane_id'",
            );
            sqlx::query_as::<_, EventRow>(SQL).bind(&input).fetch(conn)
        }
    };
    #[cfg(test)]
    super::member_discovery_tests::count_history_statement();
    visit_team_histories(|cx| rows.as_mut().poll_next(cx), visit).await
}

// A matching historical placement is only a candidate. Team replay still
// decides whether the binding, session and role are current. A noncanonical
// binding must reach the decoder instead of being filtered out by SQL. Check
// for ended Teams once per candidate Team, before streaming its Event rows.
macro_rules! binding_histories_sql {
    ($parse:literal, $node:literal, $pane:literal $(,)?) => {
        concat!(
            "WITH seat_payloads AS (
                 SELECT run_id, ", $parse, " AS binding
                 FROM azami_ledger_events
                 WHERE event_type IN ('member_seated_with_actor', 'member_transferred',
                                      'member_reseated', 'member_rebound')
             ), seat_keys AS (
                 SELECT run_id, ", $node, " AS node, ", $pane, " AS pane FROM seat_payloads
             ), candidate_runs AS MATERIALIZED (
                 SELECT DISTINCT run_id FROM seat_keys
                 WHERE node IS NULL OR pane IS NULL OR (node = $1 AND pane = $2)
             )
             SELECT sequence, event_id, run_id, assignment_id, event_type, schema_version,
                    occurred_at, source_at, actor_member_id, actor_role_id, actor_session_id, node_id,
                    command_id, causation_id, transition, actor_kind, actor_operator_id
             FROM azami_ledger_events
             WHERE run_id IN (
                 SELECT run_id FROM candidate_runs
                 WHERE NOT $3 OR NOT EXISTS (
                     SELECT 1 FROM azami_ledger_events AS ended
                     WHERE ended.run_id = candidate_runs.run_id AND ended.event_type = 'run_ended'
                 )
             )
             ORDER BY run_id, sequence"
        )
    };
}

pub(super) async fn visit_binding_histories(
    connection: LedgerConnection<'_>,
    binding: &azami_formation::SeatBinding,
    active_only: bool,
    visit: impl FnMut(&mut Vec<LedgerEvent>) -> Result<(), LedgerError>,
) -> Result<(), LedgerError> {
    let mut rows = match connection {
        LedgerConnection::Sqlite(conn) if active_only => {
            sqlx::query_as::<_, EventRow>(super::READ_CURRENT_BINDING_HISTORIES)
                .bind(&binding.node_id)
                .bind(&binding.pane_id)
                .bind(&binding.session_id)
                .fetch(conn)
        }
        LedgerConnection::Postgres(conn) if active_only => {
            sqlx::query_as::<_, EventRow>(super::READ_CURRENT_BINDING_HISTORIES)
                .bind(&binding.node_id)
                .bind(&binding.pane_id)
                .bind(&binding.session_id)
                .fetch(conn)
        }
        LedgerConnection::Sqlite(conn) => {
            const SQL: &str = binding_histories_sql!(
                "CASE WHEN json_valid(transition) THEN
                    CASE WHEN json_type(transition, '$.' || event_type || '.binding') = 'object'
                         THEN json_extract(transition, '$.' || event_type || '.binding') END
                 END",
                "CASE WHEN json_type(binding, '$.node_id') = 'text'
                      THEN json_extract(binding, '$.node_id') END",
                "CASE WHEN json_type(binding, '$.pane_id') = 'text'
                      THEN json_extract(binding, '$.pane_id') END",
            );
            sqlx::query_as::<_, EventRow>(SQL)
                .bind(&binding.node_id)
                .bind(&binding.pane_id)
                .bind(active_only)
                .fetch(conn)
        }
        LedgerConnection::Postgres(conn) => {
            const SQL: &str = binding_histories_sql!(
                "CASE WHEN transition IS JSON OBJECT WITH UNIQUE KEYS
                      THEN CAST(transition AS json) -> event_type -> 'binding' END",
                "CASE WHEN json_typeof(binding -> 'node_id') = 'string' THEN binding ->> 'node_id' END",
                "CASE WHEN json_typeof(binding -> 'pane_id') = 'string' THEN binding ->> 'pane_id' END",
            );
            sqlx::query_as::<_, EventRow>(SQL)
                .bind(&binding.node_id)
                .bind(&binding.pane_id)
                .bind(active_only)
                .fetch(conn)
        }
    };
    #[cfg(test)]
    super::member_discovery_tests::count_history_statement();
    visit_team_histories(|cx| rows.as_mut().poll_next(cx), visit).await
}

pub(super) async fn occupied_panes(
    connection: LedgerConnection<'_>,
    targets: &HashSet<(String, String)>,
) -> Result<HashSet<(String, String)>, LedgerError> {
    if targets.is_empty() {
        return Ok(HashSet::new());
    }
    let pairs = targets.iter().collect::<Vec<_>>();
    let input = serde_json::to_string(&pairs).map_err(|_| LedgerError::InvalidCommand)?;
    macro_rules! occupied_sql {
        ($pairs:literal) => {
            concat!(
                "WITH requested(node_id, pane_id) AS (",
                $pairs,
                ")
                 SELECT DISTINCT requested.node_id, requested.pane_id
                 FROM requested JOIN azami_delivery_seats USING (node_id, pane_id)"
            )
        };
    }
    let rows =
        match connection {
            LedgerConnection::Sqlite(conn) => sqlx::query_as(occupied_sql!(
                "SELECT json_extract(value, '$[0]'), json_extract(value, '$[1]') FROM json_each($1)"
            ))
            .bind(&input)
            .fetch_all(conn)
            .await,
            LedgerConnection::Postgres(conn) => {
                sqlx::query_as(occupied_sql!(
                    "SELECT value ->> 0, value ->> 1 FROM json_array_elements(CAST($1 AS json))"
                ))
                .bind(&input)
                .fetch_all(conn)
                .await
            }
        }
        .map_err(|_| LedgerError::Read)?;
    Ok(rows.into_iter().collect())
}

pub(super) async fn members_at_binding(
    connection: LedgerConnection<'_>,
    binding: &azami_formation::SeatBinding,
) -> Result<Vec<(String, String)>, LedgerError> {
    const SQL: &str = "SELECT team_id, member_id FROM azami_delivery_seats
        WHERE node_id = $1 AND pane_id = $2 AND session_id = $3";
    match connection {
        LedgerConnection::Sqlite(conn) => {
            sqlx::query_as(SQL)
                .bind(&binding.node_id)
                .bind(&binding.pane_id)
                .bind(&binding.session_id)
                .fetch_all(conn)
                .await
        }
        LedgerConnection::Postgres(conn) => {
            sqlx::query_as(SQL)
                .bind(&binding.node_id)
                .bind(&binding.pane_id)
                .bind(&binding.session_id)
                .fetch_all(conn)
                .await
        }
    }
    .map_err(|_| LedgerError::Read)
}

#[derive(sqlx::FromRow)]
pub(super) struct CurrentSeat {
    pub(super) team_id: String,
    pub(super) member_id: String,
    pub(super) node_id: String,
    pub(super) pane_id: String,
    pub(super) session_id: String,
    pub(super) placement_event_id: String,
    pub(super) team_name: Option<String>,
}

impl CurrentSeat {
    pub(super) fn binding(&self) -> SeatBinding {
        SeatBinding {
            node_id: self.node_id.clone(),
            pane_id: self.pane_id.clone(),
            session_id: self.session_id.clone(),
        }
    }

    pub(super) async fn role(&self, tx: &mut LedgerTransaction) -> Result<RoleId, LedgerError> {
        let mut event_id = self.placement_event_id.clone();
        let mut before = None;
        let member = MemberId(self.member_id.clone());
        loop {
            let row: EventRow = match tx.connection() {
                LedgerConnection::Sqlite(conn) => {
                    sqlx::query_as(super::READ_PLACEMENT_EVENT)
                        .bind(&self.team_id)
                        .bind(&event_id)
                        .fetch_one(conn)
                        .await
                }
                LedgerConnection::Postgres(conn) => {
                    sqlx::query_as(super::READ_PLACEMENT_EVENT)
                        .bind(&self.team_id)
                        .bind(&event_id)
                        .fetch_one(conn)
                        .await
                }
            }
            .map_err(|_| LedgerError::Read)?;
            #[cfg(test)]
            super::messages::tests::record_point_event();
            if before.is_some_and(|sequence| row.sequence >= sequence) {
                return Err(LedgerError::InvalidEvent);
            }
            let row = row.decode()?;
            match row.entry.event.transition {
                RunTransition::ChangeSeat(SeatingChange::Add {
                    role,
                    member: placed,
                    ..
                })
                | RunTransition::ChangeSeat(SeatingChange::Reseat {
                    destination: role,
                    member: placed,
                    ..
                })
                | RunTransition::ChangeSeat(SeatingChange::Transfer {
                    role,
                    successor: placed,
                    ..
                }) if placed == member => return Ok(role),
                RunTransition::MemberRebound {
                    member: placed,
                    previous_placement,
                    ..
                } if placed == member => {
                    before = Some(row.sequence);
                    event_id = previous_placement;
                }
                _ => return Err(LedgerError::InvalidEvent),
            }
        }
    }
}

macro_rules! current_seats {
    ($predicate:literal) => {
        concat!(
            "SELECT seat.team_id, seat.member_id, seat.node_id, seat.pane_id, seat.session_id,
                    seat.placement_event_id, names.name AS team_name
             FROM azami_delivery_seats seat LEFT JOIN azami_active_team_names names
                ON names.run_id = seat.team_id WHERE ",
            $predicate
        )
    };
}

pub(super) async fn current_seats_at(
    tx: &mut LedgerTransaction,
    binding: &SeatBinding,
) -> Result<Vec<CurrentSeat>, LedgerError> {
    const SQL: &str = current_seats!("node_id = $1 AND pane_id = $2 AND session_id = $3");
    match tx.connection() {
        LedgerConnection::Sqlite(conn) => {
            sqlx::query_as(SQL)
                .bind(&binding.node_id)
                .bind(&binding.pane_id)
                .bind(&binding.session_id)
                .fetch_all(conn)
                .await
        }
        LedgerConnection::Postgres(conn) => {
            sqlx::query_as(SQL)
                .bind(&binding.node_id)
                .bind(&binding.pane_id)
                .bind(&binding.session_id)
                .fetch_all(conn)
                .await
        }
    }
    .map_err(|_| LedgerError::Read)
}

pub(super) async fn current_member_seat(
    tx: &mut LedgerTransaction,
    team: &RunId,
    member: &MemberId,
) -> Result<Option<CurrentSeat>, LedgerError> {
    const SQL: &str = current_seats!("seat.team_id = $1 AND seat.member_id = $2");
    match tx.connection() {
        LedgerConnection::Sqlite(conn) => {
            sqlx::query_as(SQL)
                .bind(&team.0)
                .bind(&member.0)
                .fetch_optional(conn)
                .await
        }
        LedgerConnection::Postgres(conn) => {
            sqlx::query_as(SQL)
                .bind(&team.0)
                .bind(&member.0)
                .fetch_optional(conn)
                .await
        }
    }
    .map_err(|_| LedgerError::Read)
}

pub(super) async fn current_team_seats(
    tx: &mut LedgerTransaction,
    team: &RunId,
) -> Result<Vec<CurrentSeat>, LedgerError> {
    const SQL: &str = current_seats!("seat.team_id = $1");
    match tx.connection() {
        LedgerConnection::Sqlite(conn) => sqlx::query_as(SQL).bind(&team.0).fetch_all(conn).await,
        LedgerConnection::Postgres(conn) => sqlx::query_as(SQL).bind(&team.0).fetch_all(conn).await,
    }
    .map_err(|_| LedgerError::Read)
}
