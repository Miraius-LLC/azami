CREATE TABLE azami_message_notices_next (
    command_id TEXT PRIMARY KEY NOT NULL REFERENCES azami_ledger_command_results (command_id),
    delivery_id TEXT UNIQUE NOT NULL,
    team_id TEXT NOT NULL,
    member_id TEXT NOT NULL,
    node_id TEXT NOT NULL,
    deadline_ms BIGINT NOT NULL,
    guide_team_name TEXT,
    state TEXT NOT NULL CHECK (state IN ('pending', 'skipped_capacity', 'admitted', 'expired', 'suppressed'))
);
INSERT INTO azami_message_notices_next
    (command_id, delivery_id, team_id, member_id, node_id, deadline_ms, state)
SELECT command_id, delivery_id, team_id, member_id, node_id, deadline_ms, state
    FROM azami_message_notices;
DROP TABLE azami_message_notices;
ALTER TABLE azami_message_notices_next RENAME TO azami_message_notices;
CREATE INDEX azami_message_notices_pending ON azami_message_notices (node_id, deadline_ms, delivery_id)
    WHERE state = 'pending';
