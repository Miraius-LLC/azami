//! Limit enrolled-create occupancy reads before decoding or replaying the Ledger.

use std::collections::HashSet;

use azami_formation::{
    DeliveryId, MemberId, RoleId, RunId, RunTransition, SeatBinding, SeatingChange, Task,
};

use super::{
    EventRow, GatedEventKind, LedgerActor, LedgerConnection, LedgerError, LedgerEvent,
    LedgerTransaction, LedgerWriteTx, NewLedgerEvent, RunEvent, SCHEMA_VERSION,
    visit_team_histories,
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
macro_rules! binding_candidates_sql {
    ($parse:literal, $node:literal, $pane:literal, $query:literal) => {
        concat!(
            "WITH seat_payloads AS (
                 SELECT run_id, ",
            $parse,
            " AS binding
                 FROM azami_ledger_events
                 WHERE event_type IN ('member_seated_with_actor', 'member_transferred',
                                      'member_reseated', 'member_rebound')
             ), seat_keys AS (
                 SELECT run_id, ",
            $node,
            " AS node, ",
            $pane,
            " AS pane FROM seat_payloads
             ), candidate_runs AS MATERIALIZED (
                 SELECT DISTINCT run_id FROM seat_keys
                 WHERE node IS NULL OR pane IS NULL OR (node = $1 AND pane = $2)
             ) ",
            $query
        )
    };
}

macro_rules! sqlite_binding_candidates {
    ($query:literal) => {
        binding_candidates_sql!(
            "CASE WHEN json_valid(transition) THEN
                CASE WHEN json_type(transition, '$.' || event_type || '.binding') = 'object'
                     THEN json_extract(transition, '$.' || event_type || '.binding') END
             END",
            "CASE WHEN json_type(binding, '$.node_id') = 'text'
                  THEN json_extract(binding, '$.node_id') END",
            "CASE WHEN json_type(binding, '$.pane_id') = 'text'
                  THEN json_extract(binding, '$.pane_id') END",
            $query
        )
    };
}

macro_rules! postgres_binding_candidates {
    ($query:literal) => {
        binding_candidates_sql!(
            "CASE WHEN transition IS JSON OBJECT WITH UNIQUE KEYS
                  THEN CAST(transition AS json) -> event_type -> 'binding' END",
            "CASE WHEN json_typeof(binding -> 'node_id') = 'string' THEN binding ->> 'node_id' END",
            "CASE WHEN json_typeof(binding -> 'pane_id') = 'string' THEN binding ->> 'pane_id' END",
            $query
        )
    };
}

macro_rules! binding_history_query {
    ($backend:ident) => {
        $backend!(
            "SELECT sequence, event_id, run_id, assignment_id, event_type, schema_version,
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

pub(super) async fn binding_snapshot_candidates(
    connection: LedgerConnection<'_>,
    binding: &azami_formation::SeatBinding,
) -> Result<Vec<(String, i64)>, LedgerError> {
    macro_rules! fetch {
        ($conn:expr, $backend:ident) => {
            sqlx::query_as($backend!("SELECT run_id,
                (SELECT MAX(sequence) FROM azami_ledger_events WHERE run_id = candidate_runs.run_id)
                FROM candidate_runs ORDER BY run_id"))
                .bind(&binding.node_id).bind(&binding.pane_id).fetch_all($conn).await
        };
    }
    match connection {
        LedgerConnection::Sqlite(conn) => fetch!(conn, sqlite_binding_candidates),
        LedgerConnection::Postgres(conn) => fetch!(conn, postgres_binding_candidates),
    }
    .map_err(|_| LedgerError::Read)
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
            const SQL: &str = binding_history_query!(sqlite_binding_candidates);
            sqlx::query_as::<_, EventRow>(SQL)
                .bind(&binding.node_id)
                .bind(&binding.pane_id)
                .bind(active_only)
                .fetch(conn)
        }
        LedgerConnection::Postgres(conn) => {
            const SQL: &str = binding_history_query!(postgres_binding_candidates);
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
    pub(super) window_id: Option<String>,
    pub(super) placement_event_id: String,
    pub(super) team_name: Option<String>,
    #[sqlx(skip)]
    placement: Option<Box<EventRow>>,
}

struct SeatWithPlacement(CurrentSeat);

macro_rules! seat_with_placement_row {
    ($row:ty) => {
        impl sqlx::FromRow<'_, $row> for SeatWithPlacement {
            fn from_row(row: &$row) -> Result<Self, sqlx::Error> {
                use sqlx::Row as _;

                let mut seat = CurrentSeat::from_row(row)?;
                if row.try_get::<Option<i64>, _>(0)?.is_some() {
                    seat.placement = Some(Box::new(EventRow::from_row(row)?));
                }
                Ok(Self(seat))
            }
        }
    };
}

seat_with_placement_row!(sqlx::sqlite::SqliteRow);
seat_with_placement_row!(sqlx::postgres::PgRow);

impl CurrentSeat {
    pub(super) fn binding(&self) -> SeatBinding {
        SeatBinding {
            window_id: self
                .window_id
                .clone()
                .filter(|_| self.session_id.is_empty()),
            node_id: self.node_id.clone(),
            pane_id: self.pane_id.clone(),
            session_id: self.session_id.clone(),
        }
    }

    pub(super) async fn into_member_placement(
        mut self,
        tx: &mut LedgerTransaction,
    ) -> Result<crate::MemberPlacement, LedgerError> {
        Ok(crate::MemberPlacement {
            seat: crate::ActiveMemberSeat {
                role: self.role(tx).await?,
                run: RunId(self.team_id),
                member: MemberId(self.member_id),
                team_name: self
                    .team_name
                    .as_deref()
                    .map(azami_formation::TeamName::parse)
                    .transpose()
                    .map_err(|_| LedgerError::InvalidEvent)?,
            },
            event_id: self.placement_event_id,
            ended: false,
            inferred_task: None,
        })
    }

    pub(super) async fn role(&mut self, tx: &mut LedgerTransaction) -> Result<RoleId, LedgerError> {
        let mut before = None;
        let member = MemberId(self.member_id.clone());
        let mut row = match self.placement.take() {
            Some(row) => *row,
            None => self.read_placement(tx, &self.placement_event_id).await?,
        };
        loop {
            if before.is_some_and(|sequence| row.sequence >= sequence) {
                return Err(LedgerError::InvalidEvent);
            }
            let event = row.decode()?;
            match event.entry.event.transition {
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
                    before = Some(event.sequence);
                    row = self.read_placement(tx, &previous_placement).await?;
                }
                _ => return Err(LedgerError::InvalidEvent),
            }
        }
    }

    async fn read_placement(
        &self,
        tx: &mut LedgerTransaction,
        event_id: &str,
    ) -> Result<EventRow, LedgerError> {
        let row = match tx.connection() {
            LedgerConnection::Sqlite(conn) => {
                sqlx::query_as(super::READ_PLACEMENT_EVENT)
                    .bind(&self.team_id)
                    .bind(event_id)
                    .fetch_one(conn)
                    .await
            }
            LedgerConnection::Postgres(conn) => {
                sqlx::query_as(super::READ_PLACEMENT_EVENT)
                    .bind(&self.team_id)
                    .bind(event_id)
                    .fetch_one(conn)
                    .await
            }
        }
        .map_err(|_| LedgerError::Read)?;
        #[cfg(test)]
        {
            super::messages::tests::record_point_event();
            super::member_discovery_tests::count_placement_event();
        }
        Ok(row)
    }
}

macro_rules! current_seats {
    ($predicate:literal) => {
        concat!(
            "SELECT seat.team_id, seat.member_id, seat.node_id, seat.pane_id, seat.session_id,
                    seat.placement_event_id, seat.window_id, names.name AS team_name
             FROM azami_delivery_seats seat LEFT JOIN azami_active_team_names names
                ON names.run_id = seat.team_id WHERE ",
            $predicate
        )
    };
}

// Keep EventRow's positional projection first, then the seat's named fields.
macro_rules! current_seats_with_placement {
    ($predicate:literal) => {
        concat!(
            "SELECT p.sequence, p.event_id, p.run_id, p.assignment_id, p.event_type,
                    p.schema_version, p.occurred_at, p.source_at, p.actor_member_id,
                    p.actor_role_id, p.actor_session_id, p.node_id AS placement_node_id,
                    p.command_id, p.causation_id, p.transition, p.actor_kind, p.actor_operator_id,
                    seat.team_id, seat.member_id, seat.node_id, seat.pane_id, seat.session_id,
                    seat.placement_event_id, seat.window_id, names.name AS team_name
             FROM azami_delivery_seats seat LEFT JOIN azami_active_team_names names
                ON names.run_id = seat.team_id
             LEFT JOIN azami_ledger_events p
                ON p.run_id = seat.team_id AND p.event_id = seat.placement_event_id WHERE ",
            $predicate
        )
    };
}

pub(super) async fn current_message_seats_at(
    tx: &mut LedgerTransaction,
    binding: &SeatBinding,
) -> Result<Vec<CurrentSeat>, LedgerError> {
    const SQL: &str = current_seats_with_placement!(
        "seat.node_id = $1 AND seat.pane_id = $2 AND seat.session_id = $3"
    );
    macro_rules! read {
        ($conn:expr) => {
            sqlx::query_as::<_, SeatWithPlacement>(SQL)
                .bind(&binding.node_id)
                .bind(&binding.pane_id)
                .bind(&binding.session_id)
                .fetch_all($conn)
                .await
        };
    }
    let rows = match tx.connection() {
        LedgerConnection::Sqlite(conn) => read!(conn),
        LedgerConnection::Postgres(conn) => read!(conn),
    }
    .map_err(|_| LedgerError::Read)?;
    Ok(rows.into_iter().map(|row| row.0).collect())
}

pub(super) async fn current_message_member_seat(
    tx: &mut LedgerTransaction,
    team: &RunId,
    member: &MemberId,
) -> Result<Option<CurrentSeat>, LedgerError> {
    const SQL: &str = current_seats_with_placement!("seat.team_id = $1 AND seat.member_id = $2");
    macro_rules! read {
        ($conn:expr) => {
            sqlx::query_as::<_, SeatWithPlacement>(SQL)
                .bind(&team.0)
                .bind(&member.0)
                .fetch_optional($conn)
                .await
        };
    }
    let row = match tx.connection() {
        LedgerConnection::Sqlite(conn) => read!(conn),
        LedgerConnection::Postgres(conn) => read!(conn),
    }
    .map_err(|_| LedgerError::Read)?;
    Ok(row.map(|row| row.0))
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

pub(super) async fn current_pane_seats(
    tx: &mut LedgerTransaction,
    node: &str,
    pane: &str,
) -> Result<Vec<CurrentSeat>, LedgerError> {
    const SQL: &str = current_seats!("seat.node_id = $1 AND seat.pane_id = $2");
    macro_rules! read {
        ($connection:expr) => {
            sqlx::query_as(SQL)
                .bind(node)
                .bind(pane)
                .fetch_all($connection)
                .await
        };
    }
    match tx.connection() {
        LedgerConnection::Sqlite(conn) => read!(conn),
        LedgerConnection::Postgres(conn) => read!(conn),
    }
    .map_err(|_| LedgerError::Read)
}

pub(super) fn only_replaced_source_seats(
    seats: &[CurrentSeat],
    observation: &super::ObservedCreateSource,
) -> bool {
    let destination = &observation.binding;
    !seats.is_empty()
        && seats.iter().all(|seat| {
            seat.node_id == destination.node_id
                && seat.pane_id == destination.pane_id
                && !seat.session_id.is_empty()
                && seat.session_id != destination.session_id
                && seat
                    .window_id
                    .as_ref()
                    .is_some_and(|window| !observation.current_windows.contains(window))
        })
}

pub(super) async fn seats_before_window_change(
    tx: &mut LedgerTransaction,
    destination: &SeatBinding,
    replacement_window: Option<&str>,
    replaced: Option<&SeatBinding>,
) -> Result<Vec<CurrentSeat>, LedgerError> {
    // One window can have another address for its earlier agent.
    const SQL: &str = current_seats!(
        "seat.node_id = $1 AND (seat.pane_id = $2 OR seat.pane_id = $5) AND seat.session_id <> ''
        AND (seat.session_id <> $3 OR seat.window_id <> $4) ORDER BY seat.team_id, seat.member_id"
    );
    let replaced_pane = replaced.map_or(&destination.pane_id, |old| &old.pane_id);
    macro_rules! read {
        ($conn:expr) => {
            sqlx::query_as(SQL)
                .bind(&destination.node_id)
                .bind(&destination.pane_id)
                .bind(&destination.session_id)
                .bind(replacement_window)
                .bind(replaced_pane)
                .fetch_all($conn)
                .await
        };
    }
    match tx.connection() {
        LedgerConnection::Sqlite(conn) => read!(conn),
        LedgerConnection::Postgres(conn) => read!(conn),
    }
    .map_err(|_| LedgerError::Read)
}

/// Whether a new conversation or its window already holds a seat that the
/// replaced conversation does not, including one that waits for a conversation.
pub(super) async fn takeover_has_competing_seat(
    tx: &mut LedgerTransaction,
    conversation: &SeatBinding,
    window: Option<&str>,
    replaced: &SeatBinding,
) -> Result<bool, LedgerError> {
    const SQL: &str = "SELECT EXISTS (SELECT 1 FROM azami_delivery_seats
        WHERE node_id = $1 AND (session_id = $2
            OR (pane_id IN ($3, $4) OR window_id = $5) AND session_id <> $6))";
    macro_rules! read {
        ($conn:expr) => {
            sqlx::query_scalar(SQL)
                .bind(&conversation.node_id)
                .bind(&conversation.session_id)
                .bind(&conversation.pane_id)
                .bind(&replaced.pane_id)
                .bind(window)
                .bind(&replaced.session_id)
                .fetch_one($conn)
                .await
        };
    }
    match tx.connection() {
        LedgerConnection::Sqlite(conn) => read!(conn),
        LedgerConnection::Postgres(conn) => read!(conn),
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
    const SQL: &str = "SELECT team_id, member_id, node_id, pane_id, session_id,
                        placement_event_id, window_id, CAST(NULL AS TEXT) AS team_name
                       FROM azami_delivery_seats WHERE team_id = $1";
    match tx.connection() {
        LedgerConnection::Sqlite(conn) => sqlx::query_as(SQL).bind(&team.0).fetch_all(conn).await,
        LedgerConnection::Postgres(conn) => sqlx::query_as(SQL).bind(&team.0).fetch_all(conn).await,
    }
    .map_err(|_| LedgerError::Read)
}

pub(super) async fn current_team_seats_with_placement(
    tx: &mut LedgerTransaction,
    team: &RunId,
) -> Result<Vec<CurrentSeat>, LedgerError> {
    const SQL: &str = current_seats_with_placement!("seat.team_id = $1");
    let rows: Vec<SeatWithPlacement> = match tx.connection() {
        LedgerConnection::Sqlite(conn) => sqlx::query_as(SQL).bind(&team.0).fetch_all(conn).await,
        LedgerConnection::Postgres(conn) => sqlx::query_as(SQL).bind(&team.0).fetch_all(conn).await,
    }
    .map_err(|_| LedgerError::Read)?;
    Ok(rows.into_iter().map(|row| row.0).collect())
}

pub(super) async fn record_window(
    connection: LedgerConnection<'_>,
    team: &RunId,
    member: &MemberId,
    placement: &str,
    window: &str,
) -> Result<(), LedgerError> {
    const SQL: &str = "UPDATE azami_delivery_seats AS seat SET window_id = $1
        WHERE team_id = $2 AND member_id = $3 AND placement_event_id = $4
          AND NOT EXISTS (
              SELECT 1 FROM azami_delivery_seats AS occupied
              WHERE occupied.node_id = seat.node_id AND occupied.window_id = $1
                AND occupied.placement_event_id <> seat.placement_event_id
          )";
    macro_rules! update {
        ($conn:expr) => {
            sqlx::query(SQL)
                .bind(window)
                .bind(&team.0)
                .bind(&member.0)
                .bind(placement)
                .execute($conn)
                .await
                .map(|result| result.rows_affected())
        };
    }
    let updated = match connection {
        LedgerConnection::Sqlite(conn) => update!(conn),
        LedgerConnection::Postgres(conn) => update!(conn),
    }
    .map_err(|_| LedgerError::Write)?;
    if updated != 1 {
        return Err(LedgerError::SeatBindingChanged);
    }
    Ok(())
}

#[derive(sqlx::FromRow)]
pub struct ObservedSeat {
    pub pane_id: String,
    pub window_id: Option<String>,
    pub session_id: String,
    pub has_attachment: bool,
}

impl crate::Storage {
    /// Read the Node's seat placements together before reconciling an initial snapshot.
    ///
    /// # Errors
    /// Returns a Ledger read error.
    pub async fn observation_seats(&self, node: &str) -> Result<Vec<ObservedSeat>, LedgerError> {
        const SQL: &str = "SELECT pane_id, window_id, session_id,
            EXISTS (SELECT 1 FROM azami_ledger_events WHERE event_id = 'seat-session:' || placement_event_id) AS has_attachment
            FROM azami_delivery_seats WHERE node_id = $1";
        let mut tx = self.begin_ledger_read().await?;
        let seats = match tx.connection() {
            LedgerConnection::Sqlite(conn) => sqlx::query_as(SQL).bind(node).fetch_all(conn).await,
            LedgerConnection::Postgres(conn) => {
                sqlx::query_as(SQL).bind(node).fetch_all(conn).await
            }
        }
        .map_err(|_| LedgerError::Read);
        tx.finish(seats).await
    }
    /// Count current seats per Team for one Node, without reading Ledger Events.
    ///
    /// # Errors
    /// Returns an error if the seat projection cannot be read.
    pub async fn worker_enrollment_teams(
        &self,
        node: &str,
    ) -> Result<Vec<(String, u64)>, LedgerError> {
        const SQL: &str = "SELECT team_id, COUNT(*) FROM azami_delivery_seats
            WHERE node_id = $1 GROUP BY team_id ORDER BY team_id";
        let counts: Vec<(String, i64)> = match &self.pool {
            crate::Pool::Sqlite(pool) => sqlx::query_as(SQL).bind(node).fetch_all(pool).await,
            crate::Pool::Postgres(pool) => sqlx::query_as(SQL).bind(node).fetch_all(pool).await,
        }
        .map_err(|_| LedgerError::Read)?;
        counts
            .into_iter()
            .map(|(team, count)| {
                u64::try_from(count)
                    .map(|count| (team, count))
                    .map_err(|_| LedgerError::Read)
            })
            .collect()
    }

    /// List the current window placements that still need a conversation on this Node.
    ///
    /// # Errors
    /// Returns an error if the seat projection cannot be read.
    pub async fn observed_window_seats(
        &self,
        node: &str,
    ) -> Result<Vec<(String, String, String)>, LedgerError> {
        const SQL: &str = "SELECT DISTINCT pane_id, window_id, session_id FROM azami_delivery_seats
            WHERE node_id = $1 AND window_id IS NOT NULL";
        let mut tx = self.begin_ledger_read().await?;
        let pending = match tx.connection() {
            LedgerConnection::Sqlite(conn) => sqlx::query_as(SQL).bind(node).fetch_all(conn).await,
            LedgerConnection::Postgres(conn) => {
                sqlx::query_as(SQL).bind(node).fetch_all(conn).await
            }
        }
        .map_err(|_| LedgerError::Read);
        tx.finish(pending).await
    }

    /// Attach a conversation observed for a current pending window.
    ///
    /// # Errors
    /// Returns an error for rejected Worker credentials or Ledger failures.
    pub async fn attach_window_session<G: Send, R: Send>(
        &self,
        binding: &SeatBinding,
        session: &str,
        credential: (&str, &[u8; 32]),
        checked_snapshot: bool,
        confirm: impl Future<Output = Option<G>> + Send,
        mut reserve: impl FnMut(&SeatBinding) -> Option<(String, bool, R)> + Send,
    ) -> Result<Vec<(RunId, DeliveryId, Task, R)>, LedgerError> {
        let Some(window) = binding
            .window_id
            .as_deref()
            .filter(|_| binding.awaiting_session())
        else {
            return Err(LedgerError::InvalidCommand);
        };
        if session.is_empty() {
            return Err(LedgerError::InvalidCommand);
        }

        if !checked_snapshot {
            let mut read = self.begin_ledger_read().await?;
            let pending = window_seats(read.connection(), binding, window, session).await;
            if read.finish(pending).await?.is_empty() {
                return Ok(Vec::new());
            }
        }

        // Use the committed view inside the writer for attachment and delivery.
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let result = async {
            let pending = window_seats(tx.connection(), binding, window, session).await?;
            if pending.is_empty() {
                return Ok((None, Vec::new()));
            }
            crate::workers::require_worker(&mut tx, &binding.node_id, credential.0, credential.1)
                .await?;
            let Some(guard) = confirm.await else {
                return Ok((None, Vec::new()));
            };
            super::require_active(
                &mut tx,
                GatedEventKind::MemberSessionAttached.name(),
                SCHEMA_VERSION,
            )
            .await?;
            let at = super::database_time_ms(&mut tx).await?;
            let destination = SeatBinding {
                session_id: session.to_owned(),
                ..binding.clone()
            };
            let offer_destination = SeatBinding {
                window_id: None,
                ..destination.clone()
            };
            let mut offers = Vec::new();
            for (team, member, placement, needs_attachment) in pending {
                let run = RunId(team);
                let member = MemberId(member);
                let mut projection = super::load_reoffer_run(&mut tx, &run).await?;
                if needs_attachment {
                    attach_session(
                        &mut tx,
                        &mut projection,
                        &member,
                        &placement,
                        &destination,
                        at,
                    )
                    .await?;
                }
                for (delivery, task) in projection.first_turn_deliveries(&member) {
                    if super::messages::direct::first_input::reserved(&mut tx, &delivery)
                        .await
                        .map_err(|_| LedgerError::Read)?
                    {
                        continue;
                    }
                    let Some((generation, fenced, reservation)) = reserve(&offer_destination)
                    else {
                        break;
                    };
                    super::require_active(
                        &mut tx,
                        GatedEventKind::DeliveryOfferReserved.name(),
                        SCHEMA_VERSION,
                    )
                    .await?;
                    let fenced = fenced
                        && super::ledger_event_is_active(
                            tx.connection(),
                            GatedEventKind::DeliveryFencedOfferReserved.name(),
                            super::FENCED_OFFER_VERSION,
                        )
                        .await?;
                    let transition = if fenced {
                        RunTransition::ReserveFencedDeliveryOffer {
                            delivery: delivery.clone(),
                            generation,
                            previous_generation: None,
                        }
                    } else {
                        RunTransition::ReserveDeliveryOffer {
                            delivery: delivery.clone(),
                            generation,
                        }
                    };
                    let event = RunEvent {
                        run: run.clone(),
                        transition,
                    };
                    projection
                        .apply(&event)
                        .map_err(LedgerError::DeliveryTransition)?;
                    super::append_worker_event_in_write(
                        &mut tx,
                        &NewLedgerEvent {
                            event_id: format!("first-turn-offer:{}", delivery.0),
                            occurred_at: at,
                            source_at: None,
                            actor: LedgerActor::default(),
                            node_id: Some(binding.node_id.clone()),
                            command_id: None,
                            causation_id: Some(format!("seat-session:{placement}")),
                            event,
                        },
                    )
                    .await?;
                    offers.push((run.clone(), delivery, task, reservation));
                }
            }
            Ok((Some(guard), offers))
        }
        .await;
        tx.finish(result).await.map(|(_guard, offers)| offers)
    }
}

async fn window_seats(
    connection: LedgerConnection<'_>,
    binding: &SeatBinding,
    window: &str,
    session: &str,
) -> Result<Vec<(String, String, String, bool)>, LedgerError> {
    const SELECT: &str = "SELECT team_id, member_id, placement_event_id, session_id = ''
        FROM azami_delivery_seats
        WHERE node_id = $1 AND pane_id = $2 AND window_id = $3
          AND (session_id = '' OR (session_id = $4 AND EXISTS
               (SELECT 1 FROM azami_ledger_events WHERE event_id = 'seat-session:' || placement_event_id)))";
    macro_rules! read {
        ($conn:expr) => {
            sqlx::query_as(SELECT)
                .bind(&binding.node_id)
                .bind(&binding.pane_id)
                .bind(window)
                .bind(session)
                .fetch_all($conn)
                .await
        };
    }
    match connection {
        LedgerConnection::Sqlite(conn) => read!(conn),
        LedgerConnection::Postgres(conn) => read!(conn),
    }
    .map_err(|_| LedgerError::Read)
}

async fn attach_session(
    tx: &mut LedgerWriteTx,
    projection: &mut azami_formation::Run,
    member: &MemberId,
    placement: &str,
    destination: &SeatBinding,
    at: i64,
) -> Result<(), LedgerError> {
    let run = projection.id().clone();
    let window_id = destination
        .window_id
        .clone()
        .ok_or(LedgerError::InvalidCommand)?;
    let session_id = &destination.session_id;
    let event = RunEvent {
        run: run.clone(),
        transition: RunTransition::MemberSessionAttached {
            member: member.clone(),
            window_id,
            session_id: session_id.clone(),
        },
    };
    projection
        .apply(&event)
        .map_err(LedgerError::DeliveryTransition)?;
    super::append_worker_event_in_write(
        tx,
        &NewLedgerEvent {
            event_id: format!("seat-session:{placement}"),
            occurred_at: at,
            source_at: None,
            actor: LedgerActor::default(),
            node_id: Some(destination.node_id.clone()),
            command_id: None,
            causation_id: Some(placement.to_owned()),
            event,
        },
    )
    .await?;

    const UPDATE: &str = "UPDATE azami_delivery_seats SET session_id = $1
        WHERE team_id = $2 AND member_id = $3 AND placement_event_id = $4 AND session_id = ''";
    macro_rules! update {
        ($conn:expr) => {
            sqlx::query(UPDATE)
                .bind(session_id)
                .bind(&run.0)
                .bind(&member.0)
                .bind(placement)
                .execute($conn)
                .await
                .map(|result| result.rows_affected())
        };
    }
    let updated = match tx.connection() {
        LedgerConnection::Sqlite(conn) => update!(conn),
        LedgerConnection::Postgres(conn) => update!(conn),
    }
    .map_err(|_| LedgerError::Write)?;
    if updated != 1 {
        return Err(LedgerError::SeatBindingChanged);
    }
    Ok(())
}
