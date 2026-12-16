INSERT INTO azami_ledger_events
    (event_id, run_id, assignment_id, event_type, schema_version, occurred_at, transition)
SELECT 'event:' || i, 'run:team-' || (i % 8), 'task:' || (i % 257),
    'report_recorded', 1, i,
    json_build_object('message', CASE WHEN (i / 8) % 2 = 0 THEN md5(i::text)
    ELSE repeat('synthetic work record ', 230) ||
        (SELECT string_agg(md5(i::text || ':' || j), '' ORDER BY j)
         FROM generate_series(1, 180) AS j) END)::text
FROM generate_series(1, 40000) AS i;
VACUUM (ANALYZE) azami_ledger_events;
