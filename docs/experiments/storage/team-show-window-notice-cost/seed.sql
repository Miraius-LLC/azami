BEGIN;

CREATE TEMP TABLE fixture_teams ON COMMIT DROP AS
SELECT 'run:g11-' || i AS team_id, 'g11-' || i AS name,
       CASE i WHEN 0 THEN 45700 WHEN 28 THEN 1697 ELSE 1689 END AS events
FROM generate_series(0, 28) AS i;

INSERT INTO azami_ledger_events
    (event_id, run_id, event_type, schema_version, occurred_at, transition, actor_kind, actor_operator_id, command_id)
SELECT team_id || '-start', team_id, 'run_started_with_name', 1, 1700000000000,
       jsonb_build_object('run_started_with_communication', jsonb_build_object(
           'start', '{"definition":{"id":"fixture","coordinator":"lead","roles":[{"id":"lead"}],"assignment_defaults":{"touching":[],"acceptance":[]}},"definition_digest":"fixture","azami_version":"fixture","policy_version":"1"}'::jsonb,
           'operator_id', 'operator', 'communication_tag', 'en', 'initial_seats', 1, 'name', name))::text,
       'operator', 'operator', team_id || '-start-command'
FROM fixture_teams;

INSERT INTO azami_ledger_events
    (event_id, run_id, event_type, schema_version, occurred_at, transition, actor_kind, actor_operator_id, command_id)
SELECT team_id || '-seat', team_id, 'member_seated_with_actor', 1, 1700000000001,
       '{"member_seated_with_actor":{"role":"lead","member":"lead-member","binding":{"node_id":"fixture-node","pane_id":"fixture-pane","session_id":"fixture-session"}}}',
       'operator', 'operator', team_id || '-start-command'
FROM fixture_teams;

INSERT INTO azami_ledger_events
    (event_id, run_id, event_type, schema_version, occurred_at, transition, command_id)
SELECT name || '-message-' || n, team_id, 'message_recorded', 1, 1700000000002 + n,
       '{"message_recorded":{"by":"lead-member"}}', name || '-message-' || n
FROM fixture_teams CROSS JOIN LATERAL generate_series(1, events - 2) AS n;

INSERT INTO azami_ledger_command_results (command_id, run_id, first_sequence, last_sequence)
SELECT command_id, run_id, min(sequence), max(sequence)
FROM azami_ledger_events GROUP BY command_id, run_id;

INSERT INTO azami_messages
    (sequence, command_id, source_team, source_member, recipient_team, recipient_member,
     accepted_ms, expires_ms, body_swept, schema_version, intent)
SELECT sequence, command_id, run_id, 'lead-member', run_id, 'lead-member',
       occurred_at, occurred_at + 86400000, 1, 1, '{}'
FROM azami_ledger_events WHERE event_type = 'message_recorded';

INSERT INTO azami_direct_deliveries
    (delivery_id, kind, team_id, member_id, message_sequence, state, outcome_ms)
SELECT 'delivery:' || command_id, 'message', recipient_team, recipient_member, sequence, 'handed_off', accepted_ms
FROM azami_messages;

COMMIT;
ANALYZE;
