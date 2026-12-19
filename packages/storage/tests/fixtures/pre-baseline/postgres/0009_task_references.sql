CREATE INDEX azami_ledger_events_task_reference
    ON azami_ledger_events (assignment_id COLLATE "C", run_id)
    WHERE event_type = 'assignment_issued' AND assignment_id IS NOT NULL;
