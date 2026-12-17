CREATE TABLE azami_task_references (
    task_id TEXT NOT NULL,
    run_id TEXT NOT NULL,
    PRIMARY KEY (task_id, run_id)
);

CREATE TABLE azami_task_reference_backfill (
    singleton BIGINT PRIMARY KEY CHECK (singleton = 1),
    target_sequence BIGINT NOT NULL,
    indexed_sequence BIGINT NOT NULL
);

INSERT INTO azami_task_reference_backfill
VALUES (1, COALESCE((SELECT MAX(sequence) FROM azami_ledger_events), 0), 0);

CREATE FUNCTION azami_index_task_reference() RETURNS trigger
LANGUAGE plpgsql
SET search_path FROM CURRENT
AS $$
BEGIN
    INSERT INTO azami_task_references (task_id, run_id)
    VALUES (NEW.assignment_id, NEW.run_id)
    ON CONFLICT DO NOTHING;
    RETURN NEW;
END;
$$;

CREATE TRIGGER azami_task_reference_on_issue
AFTER INSERT ON azami_ledger_events
FOR EACH ROW
WHEN (NEW.event_type = 'assignment_issued' AND NEW.assignment_id IS NOT NULL)
EXECUTE FUNCTION azami_index_task_reference();
