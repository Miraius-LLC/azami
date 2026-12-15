CREATE TABLE azami_message_preparations (
    command_id TEXT PRIMARY KEY NOT NULL,
    source_team TEXT NOT NULL,
    source_member TEXT NOT NULL,
    deadline_ms INTEGER NOT NULL,
    intent TEXT NOT NULL
) STRICT;
CREATE INDEX azami_message_preparations_source ON azami_message_preparations (source_team, source_member);
CREATE INDEX azami_message_preparations_deadline ON azami_message_preparations (deadline_ms, command_id);

CREATE TABLE azami_messages (
    sequence INTEGER PRIMARY KEY NOT NULL REFERENCES azami_ledger_events (sequence),
    command_id TEXT UNIQUE NOT NULL REFERENCES azami_ledger_command_results (command_id),
    source_team TEXT NOT NULL,
    source_member TEXT NOT NULL,
    recipient_team TEXT NOT NULL,
    recipient_member TEXT NOT NULL,
    accepted_ms INTEGER NOT NULL,
    expires_ms INTEGER NOT NULL,
    body_swept INTEGER NOT NULL DEFAULT 0 CHECK (body_swept IN (0, 1)),
    schema_version INTEGER NOT NULL CHECK (schema_version = 1),
    intent TEXT NOT NULL
) STRICT;
CREATE INDEX azami_messages_inbox ON azami_messages (recipient_team, recipient_member, sequence DESC);
CREATE INDEX azami_messages_source_rate ON azami_messages (source_team, source_member, accepted_ms DESC);
CREATE INDEX azami_messages_recipient_rate ON azami_messages (recipient_team, recipient_member, accepted_ms DESC);
CREATE INDEX azami_messages_pending_expiry ON azami_messages (expires_ms, sequence) WHERE body_swept = 0;

CREATE TABLE azami_message_bodies (
    sequence INTEGER PRIMARY KEY NOT NULL REFERENCES azami_messages (sequence),
    body BLOB NOT NULL
) STRICT;

CREATE TABLE azami_message_body_usage (
    team TEXT NOT NULL,
    member TEXT NOT NULL,
    bytes INTEGER NOT NULL CHECK (bytes >= 0),
    PRIMARY KEY (team, member)
) STRICT;
INSERT INTO azami_message_body_usage (team, member, bytes) VALUES ('', '', 0);
