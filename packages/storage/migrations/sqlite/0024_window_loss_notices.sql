CREATE TABLE azami_pending_window_notices (
    command_id TEXT PRIMARY KEY NOT NULL,
    team_id TEXT NOT NULL,
    member_id TEXT NOT NULL,
    observed_ms INTEGER NOT NULL,
    task_count INTEGER NOT NULL CHECK (task_count > 0),
    task_ids TEXT NOT NULL,
    reason TEXT NOT NULL CHECK (reason IN ('waiting_for_coordinator', 'waiting_for_placement'))
) STRICT;
CREATE INDEX azami_pending_window_notices_team
    ON azami_pending_window_notices (team_id, observed_ms, command_id);
