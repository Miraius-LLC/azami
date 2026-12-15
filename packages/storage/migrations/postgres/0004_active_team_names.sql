CREATE TABLE azami_active_team_names (
    operator_id TEXT NOT NULL,
    name TEXT NOT NULL,
    run_id TEXT NOT NULL UNIQUE,
    allocation_event_id TEXT NOT NULL REFERENCES azami_ledger_events (event_id),
    CONSTRAINT azami_team_name_conflict PRIMARY KEY (operator_id, name)
);

CREATE FUNCTION azami_project_team_name() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    facts jsonb;
BEGIN
    DELETE FROM azami_active_team_names WHERE run_id = NEW.run_id;
    IF NEW.event_type <> 'run_ended' THEN
        facts := CASE NEW.event_type
            WHEN 'run_started_with_name' THEN NEW.transition::jsonb -> 'run_started_with_communication'
            WHEN 'team_renamed' THEN NEW.transition::jsonb -> 'team_renamed'
        END;
        INSERT INTO azami_active_team_names (operator_id, name, run_id, allocation_event_id)
        VALUES (facts ->> 'operator_id', facts ->> 'name', NEW.run_id, NEW.event_id);
    END IF;
    RETURN NEW;
END;
$$;

CREATE TRIGGER azami_team_name_changed AFTER INSERT ON azami_ledger_events
FOR EACH ROW WHEN (NEW.event_type IN ('run_started_with_name', 'team_renamed', 'run_ended'))
EXECUTE FUNCTION azami_project_team_name();
