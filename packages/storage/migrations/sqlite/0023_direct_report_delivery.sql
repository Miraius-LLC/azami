CREATE TABLE azami_direct_deliveries_new (
    delivery_id TEXT PRIMARY KEY NOT NULL,
    kind TEXT NOT NULL,
    team_id TEXT NOT NULL,
    member_id TEXT NOT NULL,
    message_sequence INTEGER REFERENCES azami_messages (sequence),
    state TEXT NOT NULL DEFAULT 'waiting' CHECK (state IN ('waiting', 'handed_off')),
    reason TEXT,
    outcome_ms INTEGER,
    notice_body TEXT,
    offer_route TEXT,
    started_ms INTEGER,
    input_unknown INTEGER NOT NULL DEFAULT 0,
    event_sequence INTEGER REFERENCES azami_ledger_events (sequence),
    CHECK (
        (kind IN ('message', 'non_delivery') AND message_sequence IS NOT NULL AND event_sequence IS NULL)
        OR (kind IN ('report', 'task', 'cancellation', 'non_delivery') AND event_sequence IS NOT NULL AND message_sequence IS NULL)
    )
) STRICT;

INSERT INTO azami_direct_deliveries_new
    (delivery_id, kind, team_id, member_id, message_sequence, state, reason, outcome_ms,
     notice_body, offer_route, started_ms, input_unknown)
SELECT delivery_id, kind, team_id, member_id, message_sequence, state, reason, outcome_ms,
       notice_body, offer_route, started_ms, input_unknown
FROM azami_direct_deliveries;

DROP TABLE azami_direct_deliveries;
ALTER TABLE azami_direct_deliveries_new RENAME TO azami_direct_deliveries;

CREATE INDEX azami_direct_deliveries_waiting ON azami_direct_deliveries (team_id, member_id, message_sequence)
    WHERE state = 'waiting';
