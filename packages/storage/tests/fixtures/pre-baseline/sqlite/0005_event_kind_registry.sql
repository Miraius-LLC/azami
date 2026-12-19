CREATE TABLE azami_ledger_readers (
    id TEXT PRIMARY KEY NOT NULL,
    expires_at INTEGER NOT NULL,
    readable_events TEXT NOT NULL CHECK (json_valid(readable_events))
) STRICT;

CREATE TABLE azami_ledger_active_events (
    event_type TEXT NOT NULL,
    schema_version INTEGER NOT NULL CHECK (schema_version > 0),
    PRIMARY KEY (event_type, schema_version)
) STRICT;
