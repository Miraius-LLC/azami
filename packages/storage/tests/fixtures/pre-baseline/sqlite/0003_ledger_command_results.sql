CREATE TABLE azami_ledger_command_results (
    command_id TEXT PRIMARY KEY NOT NULL,
    run_id TEXT NOT NULL,
    first_sequence INTEGER NOT NULL REFERENCES azami_ledger_events (sequence),
    last_sequence INTEGER NOT NULL REFERENCES azami_ledger_events (sequence),
    CHECK (first_sequence <= last_sequence)
) STRICT;

CREATE INDEX azami_ledger_events_command ON azami_ledger_events (command_id)
    WHERE command_id IS NOT NULL;
