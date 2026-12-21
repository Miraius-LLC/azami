INSERT INTO azami_ledger_events
    (event_id, run_id, event_type, schema_version, occurred_at, transition)
SELECT 'event-' || i, 'team-' || i % 20, 'message_recorded', 1, i, '{}'
FROM generate_series(1, 80000) i;
INSERT INTO azami_ledger_command_results
SELECT 'command-' || sequence, run_id, sequence, sequence
FROM azami_ledger_events WHERE sequence <= 32000;
INSERT INTO azami_messages
    (sequence, command_id, source_team, source_member, recipient_team, recipient_member,
     accepted_ms, expires_ms, schema_version, intent)
SELECT sequence, 'command-' || sequence, run_id, 'sender', run_id, 'recipient',
       sequence, 100000, 1, '{}'
FROM azami_ledger_events WHERE sequence <= 32000;
INSERT INTO azami_direct_deliveries
    (delivery_id, kind, team_id, member_id, message_sequence, state, offer_route, started_ms)
SELECT 'delivery-' || sequence, CASE WHEN sequence % 8 = 0 THEN 'non_delivery' ELSE 'message' END,
       recipient_team, recipient_member, sequence,
       CASE WHEN sequence % 4 = 0 THEN 'waiting' ELSE 'handed_off' END,
       CASE WHEN sequence % 2 = 0 THEN 'direct' ELSE 'legacy' END, sequence
FROM azami_messages;
ANALYZE;
