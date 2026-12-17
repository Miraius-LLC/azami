-- Synthetic metadata for the notice table rebuild. No Message bodies are needed.
INSERT INTO azami_ledger_events
    (sequence, event_id, run_id, event_type, schema_version, occurred_at, command_id, transition)
VALUES
    (1, 'fixture-pending', 'run:fixture', 'message_recorded', 1, 1, 'fixture-pending', '{"message_recorded":{"by":"member-1"}}'),
    (2, 'fixture-expired', 'run:fixture', 'message_recorded', 1, 1, 'fixture-expired', '{"message_recorded":{"by":"member-1"}}');

INSERT INTO azami_ledger_command_results (command_id, run_id, first_sequence, last_sequence)
SELECT command_id, run_id, sequence, sequence
FROM azami_ledger_events;

INSERT INTO azami_messages
    (sequence, command_id, source_team, source_member, recipient_team, recipient_member, accepted_ms, expires_ms, schema_version, intent)
SELECT sequence, command_id, run_id, 'member-1', run_id, 'member-2', 1, 1000, 1, '{}'
FROM azami_ledger_events;

INSERT INTO azami_message_notices
    (command_id, delivery_id, team_id, member_id, node_id, deadline_ms, state)
VALUES
    ('fixture-pending', 'delivery:fixture-pending', 'run:fixture', 'member-2', 'fixture-node', 1000, 'pending'),
    ('fixture-expired', 'delivery:fixture-expired', 'run:fixture', 'member-2', 'fixture-node', 100, 'expired');
