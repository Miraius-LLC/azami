CREATE TABLE azami_active_team_names (
    operator_id TEXT NOT NULL,
    name TEXT NOT NULL,
    run_id TEXT NOT NULL UNIQUE,
    allocation_event_id TEXT NOT NULL REFERENCES azami_ledger_events (event_id),
    PRIMARY KEY (operator_id, name)
) STRICT;

CREATE TRIGGER azami_team_name_allocated AFTER INSERT ON azami_ledger_events
WHEN NEW.event_type IN ('run_started_with_name', 'team_renamed')
BEGIN
    DELETE FROM azami_active_team_names WHERE run_id = NEW.run_id;
    SELECT RAISE(ABORT, 'azami_team_name_conflict')
    WHERE EXISTS (
        SELECT 1 FROM azami_active_team_names
        WHERE operator_id = COALESCE(
            json_extract(NEW.transition, '$.run_started_with_communication.operator_id'),
            json_extract(NEW.transition, '$.team_renamed.operator_id')
        ) AND name = COALESCE(
            json_extract(NEW.transition, '$.run_started_with_communication.name'),
            json_extract(NEW.transition, '$.team_renamed.name')
        )
    );
    INSERT INTO azami_active_team_names (operator_id, name, run_id, allocation_event_id)
    VALUES (
        COALESCE(json_extract(NEW.transition, '$.run_started_with_communication.operator_id'),
                 json_extract(NEW.transition, '$.team_renamed.operator_id')),
        COALESCE(json_extract(NEW.transition, '$.run_started_with_communication.name'),
                 json_extract(NEW.transition, '$.team_renamed.name')),
        NEW.run_id, NEW.event_id
    );
END;

CREATE TRIGGER azami_team_name_released AFTER INSERT ON azami_ledger_events
WHEN NEW.event_type = 'run_ended'
BEGIN
    DELETE FROM azami_active_team_names WHERE run_id = NEW.run_id;
END;
