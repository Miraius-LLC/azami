SELECT changed.run_id,
       (SELECT MAX(latest.sequence) FROM azami_ledger_events AS latest
        WHERE latest.run_id = changed.run_id)
FROM (
    SELECT DISTINCT run_id FROM azami_ledger_events
    WHERE node_id = $1
      AND event_type IN ($2, $3, 'delivery_successor_registered', 'delivery_rebound_registered')
      AND sequence > $4
) AS changed
WHERE NOT EXISTS (
    SELECT 1 FROM azami_ledger_events AS ended
    WHERE ended.run_id = changed.run_id AND ended.event_type = $5
)
ORDER BY changed.run_id
