CREATE TABLE azami_delivery_seats (
    team_id TEXT NOT NULL,
    member_id TEXT NOT NULL,
    node_id TEXT NOT NULL,
    pane_id TEXT NOT NULL,
    session_id TEXT NOT NULL,
    placement_event_id TEXT NOT NULL,
    PRIMARY KEY (team_id, member_id)
) STRICT;
CREATE INDEX azami_delivery_seats_by_node ON azami_delivery_seats (node_id, pane_id);

-- Only this migration reads the old seating events. Delivery reads current seats.
WITH changes AS (
    SELECT run_id, sequence, event_id,
           COALESCE(transition -> 'member_transferred' ->> 'successor',
                    transition -> event_type ->> 'member') AS member_id,
           transition -> event_type -> 'binding' ->> 'node_id' AS node_id,
           transition -> event_type -> 'binding' ->> 'pane_id' AS pane_id,
           transition -> event_type -> 'binding' ->> 'session_id' AS session_id
    FROM azami_ledger_events
    WHERE event_type IN ('member_seated_with_actor', 'member_unseated',
                         'member_reseated', 'member_transferred', 'member_rebound')
    UNION ALL
    SELECT run_id, sequence, event_id, transition -> 'member_transferred' ->> 'outgoing', NULL, NULL, NULL
    FROM azami_ledger_events WHERE event_type = 'member_transferred'
), latest AS (
    SELECT *, row_number() OVER (PARTITION BY run_id, member_id ORDER BY sequence DESC) AS rank
    FROM changes
)
INSERT INTO azami_delivery_seats (team_id, member_id, node_id, pane_id, session_id, placement_event_id)
SELECT run_id, member_id, node_id, pane_id, session_id, event_id FROM latest
WHERE rank = 1 AND node_id IS NOT NULL
  AND NOT EXISTS (SELECT 1 FROM azami_ledger_events ended
                  WHERE ended.run_id = latest.run_id AND ended.event_type = 'run_ended');

CREATE TRIGGER azami_project_delivery_seat
AFTER INSERT ON azami_ledger_events
WHEN NEW.event_type IN ('member_seated_with_actor', 'member_unseated', 'member_reseated',
                        'member_transferred', 'member_rebound', 'run_ended')
BEGIN
    DELETE FROM azami_delivery_seats
    WHERE team_id = NEW.run_id
      AND (NEW.event_type = 'run_ended'
           OR member_id = NEW.transition -> 'member_unseated' ->> 'member'
           OR member_id = NEW.transition -> 'member_transferred' ->> 'outgoing');

    INSERT INTO azami_delivery_seats (team_id, member_id, node_id, pane_id, session_id, placement_event_id)
    SELECT NEW.run_id,
           COALESCE(NEW.transition -> 'member_transferred' ->> 'successor',
                    NEW.transition -> NEW.event_type ->> 'member'),
           NEW.transition -> NEW.event_type -> 'binding' ->> 'node_id',
           NEW.transition -> NEW.event_type -> 'binding' ->> 'pane_id',
           NEW.transition -> NEW.event_type -> 'binding' ->> 'session_id', NEW.event_id
    WHERE NEW.event_type IN ('member_seated_with_actor', 'member_reseated', 'member_transferred', 'member_rebound')
    ON CONFLICT (team_id, member_id) DO UPDATE
    SET node_id = excluded.node_id, pane_id = excluded.pane_id,
        session_id = excluded.session_id, placement_event_id = excluded.placement_event_id;
END;

CREATE TABLE azami_direct_deliveries (
    delivery_id TEXT PRIMARY KEY NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('message', 'non_delivery')),
    team_id TEXT NOT NULL,
    member_id TEXT NOT NULL,
    message_sequence INTEGER NOT NULL REFERENCES azami_messages (sequence),
    state TEXT NOT NULL DEFAULT 'waiting' CHECK (state IN ('waiting', 'handed_off')),
    reason TEXT,
    outcome_ms INTEGER,
    notice_body TEXT
) STRICT;
CREATE INDEX azami_direct_deliveries_waiting ON azami_direct_deliveries (team_id, member_id, message_sequence)
    WHERE state = 'waiting';
