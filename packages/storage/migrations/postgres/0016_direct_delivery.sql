CREATE TABLE azami_delivery_seats (
    team_id TEXT NOT NULL,
    member_id TEXT NOT NULL,
    node_id TEXT NOT NULL,
    pane_id TEXT NOT NULL,
    session_id TEXT NOT NULL,
    placement_event_id TEXT NOT NULL,
    PRIMARY KEY (team_id, member_id)
);
CREATE INDEX azami_delivery_seats_by_node ON azami_delivery_seats (node_id, pane_id);

-- Only this migration reads the old seating events. Delivery reads current seats.
WITH changes AS (
    SELECT run_id, sequence, event_id,
           COALESCE(transition::jsonb -> 'member_transferred' ->> 'successor',
                    transition::jsonb -> event_type ->> 'member') AS member_id,
           transition::jsonb -> event_type -> 'binding' ->> 'node_id' AS node_id,
           transition::jsonb -> event_type -> 'binding' ->> 'pane_id' AS pane_id,
           transition::jsonb -> event_type -> 'binding' ->> 'session_id' AS session_id
    FROM azami_ledger_events
    WHERE event_type IN ('member_seated_with_actor', 'member_unseated',
                         'member_reseated', 'member_transferred', 'member_rebound')
    UNION ALL
    SELECT run_id, sequence, event_id, transition::jsonb -> 'member_transferred' ->> 'outgoing', NULL, NULL, NULL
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

CREATE FUNCTION azami_project_delivery_seat() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    facts jsonb := NEW.transition::jsonb -> NEW.event_type;
BEGIN
    DELETE FROM azami_delivery_seats
    WHERE team_id = NEW.run_id
      AND (NEW.event_type = 'run_ended'
           OR (NEW.event_type = 'member_unseated' AND member_id = facts ->> 'member')
           OR (NEW.event_type = 'member_transferred' AND member_id = facts ->> 'outgoing'));

    IF NEW.event_type IN ('member_seated_with_actor', 'member_reseated', 'member_transferred', 'member_rebound') THEN
        INSERT INTO azami_delivery_seats (team_id, member_id, node_id, pane_id, session_id, placement_event_id)
        VALUES (NEW.run_id, COALESCE(facts ->> 'successor', facts ->> 'member'),
                facts -> 'binding' ->> 'node_id', facts -> 'binding' ->> 'pane_id',
                facts -> 'binding' ->> 'session_id', NEW.event_id)
        ON CONFLICT (team_id, member_id) DO UPDATE
        SET node_id = excluded.node_id, pane_id = excluded.pane_id,
        session_id = excluded.session_id, placement_event_id = excluded.placement_event_id;
    END IF;
    RETURN NEW;
END
$$;
CREATE TRIGGER azami_project_delivery_seat
AFTER INSERT ON azami_ledger_events
FOR EACH ROW
WHEN (NEW.event_type IN ('member_seated_with_actor', 'member_unseated', 'member_reseated',
                         'member_transferred', 'member_rebound', 'run_ended'))
EXECUTE FUNCTION azami_project_delivery_seat();

CREATE TABLE azami_direct_deliveries (
    delivery_id TEXT PRIMARY KEY NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('message', 'non_delivery')),
    team_id TEXT NOT NULL,
    member_id TEXT NOT NULL,
    message_sequence BIGINT NOT NULL REFERENCES azami_messages (sequence),
    state TEXT NOT NULL DEFAULT 'waiting' CHECK (state IN ('waiting', 'handed_off')),
    reason TEXT,
    outcome_ms BIGINT,
    notice_body TEXT
);
CREATE INDEX azami_direct_deliveries_waiting ON azami_direct_deliveries (team_id, member_id, message_sequence)
    WHERE state = 'waiting';
