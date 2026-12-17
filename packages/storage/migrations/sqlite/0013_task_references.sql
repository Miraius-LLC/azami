CREATE TABLE azami_task_references (
    task_id TEXT NOT NULL,
    run_id TEXT NOT NULL,
    PRIMARY KEY (task_id, run_id)
) STRICT;

CREATE TABLE azami_task_reference_backfill (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    target_sequence INTEGER NOT NULL,
    indexed_sequence INTEGER NOT NULL
) STRICT;

INSERT INTO azami_task_reference_backfill
VALUES (1, COALESCE((SELECT MAX(sequence) FROM azami_ledger_events), 0), 0);

CREATE TRIGGER azami_task_reference_on_issue
AFTER INSERT ON azami_ledger_events
WHEN NEW.event_type = 'assignment_issued' AND NEW.assignment_id IS NOT NULL
BEGIN
    INSERT INTO azami_task_references (task_id, run_id)
    VALUES (NEW.assignment_id, NEW.run_id)
    ON CONFLICT DO NOTHING;
END;
