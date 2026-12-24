-- Same-session plan exercise for the leading page and the warmed history suffix.
-- Run only against a private ANALYZEd restoration. Do not publish raw plans.
\set ON_ERROR_STOP on
\pset tuples_only on
\pset format unaligned
SET plan_cache_mode = auto;
PREPARE inventory(text, text, bigint, bigint) AS
WITH RECURSIVE inventory_candidates AS (
    SELECT kind, id, state, expires_at_ms, display_name FROM (
        SELECT 'node' AS kind, node_id AS id,
               CASE WHEN revoked THEN 'revoked_recovery_pending' ELSE 'active' END AS state,
               CAST(NULL AS BIGINT) AS expires_at_ms, display_name
        FROM azami_worker_registrations
        WHERE origin = $1 AND (
            (worker_digest IS NOT NULL AND NOT revoked) OR (worker_digest IS NULL AND revoked)
        )
        UNION ALL
        SELECT 'request' AS kind, id,
               CASE state WHEN 1 THEN 'pending' ELSE 'approved' END,
               expires_at_ms, CAST(NULL AS TEXT) AS display_name
        FROM azami_enrollment_attempts
        WHERE origin = $1 AND state IN (1, 2) AND expires_at_ms > $3
    ) candidates
    WHERE (kind || id) > $2
), placement(node_id, team_id, member_id, event_id) AS (
    SELECT node_id, team_id, member_id, placement_event_id
    FROM azami_delivery_seats WHERE node_id IN (SELECT id FROM inventory_candidates WHERE kind = 'node')
    UNION
    SELECT p.node_id, p.team_id, p.member_id,
           CAST(e.transition AS jsonb) -> 'member_rebound' ->> 'previous_placement'
    FROM placement p JOIN azami_ledger_events e
      ON e.run_id = p.team_id AND e.event_id = p.event_id
    WHERE e.event_type = 'member_rebound'
), coordinator_teams AS (
    SELECT p.node_id, names.name AS team_name, p.team_id AS run_id, p.member_id
    FROM placement p
    JOIN azami_ledger_events e ON e.run_id = p.team_id AND e.event_id = p.event_id
    JOIN azami_ledger_events started ON started.run_id = p.team_id
      AND started.event_type IN ('run_started', 'run_started_with_communication', 'run_started_with_name')
    LEFT JOIN azami_active_team_names names ON names.run_id = p.team_id
    WHERE CASE e.event_type
        WHEN 'member_seated_with_actor' THEN CAST(e.transition AS jsonb) -> 'member_seated_with_actor' ->> 'role'
        WHEN 'member_reseated' THEN CAST(e.transition AS jsonb) -> 'member_reseated' ->> 'destination'
        WHEN 'member_transferred' THEN CAST(e.transition AS jsonb) -> 'member_transferred' ->> 'role'
    END = COALESCE(
        CAST(started.transition AS jsonb) -> 'run_started_with_communication' -> 'start',
        CAST(started.transition AS jsonb) -> 'start'
    ) -> 'definition' ->> 'coordinator'
), inventory AS (
    SELECT * FROM inventory_candidates entry
    WHERE entry.state <> 'revoked_recovery_pending'
       OR EXISTS (SELECT 1 FROM coordinator_teams teams WHERE teams.node_id = entry.id)
    ORDER BY (kind || id) LIMIT $4
)
SELECT inventory.*, teams.team_name, teams.run_id, teams.member_id
FROM inventory LEFT JOIN coordinator_teams teams
   ON inventory.kind = 'node' AND inventory.id = teams.node_id
ORDER BY (inventory.kind || inventory.id), teams.team_name, teams.run_id;

PREPARE suffix(text, bigint, bigint) AS
SELECT sequence, event_id, run_id, assignment_id, event_type, schema_version,
       occurred_at, source_at, actor_member_id, actor_role_id, actor_session_id, node_id,
       command_id, causation_id, CASE WHEN sequence = $2 THEN '' ELSE transition END AS transition,
       actor_kind, actor_operator_id
FROM azami_ledger_events WHERE run_id = $1 AND sequence >= COALESCE((
    SELECT sequence FROM azami_ledger_events WHERE run_id = $1 AND sequence = $2
), $3)
ORDER BY sequence;

SELECT run_id, max(sequence) AS last_sequence
FROM azami_ledger_events JOIN azami_active_team_names USING (run_id)
GROUP BY run_id ORDER BY count(*) DESC, run_id LIMIT 1 \gset
SELECT format(
    'EXPLAIN (ANALYZE, FORMAT JSON) EXECUTE inventory(%L, %L, %s, 25); '
    'SELECT %L, %s, generic_plans, custom_plans FROM pg_prepared_statements WHERE name=%L;',
    :'origin', '', (extract(epoch FROM now())*1000)::bigint, 'inventory', i, 'inventory')
FROM generate_series(1, 12) AS i \gexec
SELECT format(
    'EXPLAIN (ANALYZE, FORMAT JSON) EXECUTE suffix(%L, %s, %L); '
    'SELECT %L, %s, generic_plans, custom_plans FROM pg_prepared_statements WHERE name=%L;',
    :'run_id', :'last_sequence', '-9223372036854775808', 'suffix', i, 'suffix')
FROM generate_series(1, 12) AS i \gexec

-- Storage::discover_member_seats first fetches the exact seat rows in its snapshot.
PREPARE seat_discovery(text, text, text) AS
SELECT seat.team_id, seat.member_id, seat.node_id, seat.pane_id, seat.session_id,
       seat.placement_event_id, seat.window_id, names.name AS team_name
FROM azami_delivery_seats seat LEFT JOIN azami_active_team_names names
  ON names.run_id = seat.team_id
WHERE node_id = $1 AND pane_id = $2 AND session_id = $3;

SELECT node_id, pane_id, session_id FROM azami_delivery_seats
GROUP BY node_id, pane_id, session_id ORDER BY count(*) DESC, node_id, pane_id, session_id
LIMIT 1 \gset
SELECT format(
    'EXPLAIN (ANALYZE, FORMAT JSON) EXECUTE seat_discovery(%L, %L, %L); '
    'SELECT %L, %s, generic_plans, custom_plans FROM pg_prepared_statements WHERE name=%L;',
    :'node_id', :'pane_id', :'session_id', 'seat-discovery', i, 'seat_discovery')
FROM generate_series(1, 12) AS i \gexec

-- Name miss from member_entry::named_snapshot_candidates.
PREPARE named_team(text, text) AS
SELECT active.run_id,
       (SELECT MAX(sequence) FROM azami_ledger_events WHERE run_id = active.run_id)
FROM azami_active_team_names active
WHERE ($1 IS NULL OR active.run_id = $1) AND active.name = $2
ORDER BY active.run_id;
SELECT format(
    'EXPLAIN (ANALYZE, FORMAT JSON) EXECUTE named_team(NULL, %L); '
    'SELECT %L, %s, generic_plans, custom_plans FROM pg_prepared_statements WHERE name=%L;',
    'azami-latency-no-such-team', 'named-team-miss', i, 'named_team')
FROM generate_series(1, 12) AS i \gexec
