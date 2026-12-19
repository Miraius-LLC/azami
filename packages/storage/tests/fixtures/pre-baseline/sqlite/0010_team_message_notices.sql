CREATE TABLE azami_message_notices (
    command_id TEXT PRIMARY KEY NOT NULL REFERENCES azami_messages (command_id),
    delivery_id TEXT UNIQUE NOT NULL,
    team_id TEXT NOT NULL,
    member_id TEXT NOT NULL,
    node_id TEXT NOT NULL,
    deadline_ms BIGINT NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('pending', 'skipped_capacity', 'admitted', 'expired', 'suppressed'))
);
CREATE INDEX azami_message_notices_pending ON azami_message_notices (node_id, deadline_ms, delivery_id)
    WHERE state = 'pending';
