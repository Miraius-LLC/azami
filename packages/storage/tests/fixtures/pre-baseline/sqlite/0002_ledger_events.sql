CREATE TABLE azami_ledger_events (
    sequence INTEGER PRIMARY KEY AUTOINCREMENT,
    event_id TEXT NOT NULL UNIQUE,
    run_id TEXT NOT NULL,
    assignment_id TEXT,
    event_type TEXT NOT NULL,
    schema_version INTEGER NOT NULL,
    occurred_at INTEGER NOT NULL,
    source_at INTEGER,
    actor_member_id TEXT,
    actor_role_id TEXT,
    actor_session_id TEXT,
    node_id TEXT,
    command_id TEXT,
    causation_id TEXT,
    transition TEXT NOT NULL
) STRICT;

CREATE INDEX azami_ledger_events_run_sequence ON azami_ledger_events (run_id, sequence);
