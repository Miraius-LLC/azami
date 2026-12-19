CREATE TABLE azami_managed_restarts (
    command_id TEXT PRIMARY KEY NOT NULL,
    run_id TEXT NOT NULL,
    coordinator_id TEXT NOT NULL,
    coordinator_placement TEXT NOT NULL,
    member_id TEXT NOT NULL,
    placement TEXT NOT NULL,
    role_id TEXT NOT NULL,
    node_id TEXT NOT NULL,
    pane_id TEXT NOT NULL,
    parent_id TEXT NOT NULL,
    exited_session TEXT NOT NULL,
    successor_session TEXT NOT NULL,
    successor_id TEXT NOT NULL,
    expires_at BIGINT NOT NULL,
    phase TEXT NOT NULL CHECK (phase IN ('reserved', 'closed', 'claimed', 'no_start', 'unseated', 'seated'))
);

CREATE UNIQUE INDEX azami_managed_restart_launch
    ON azami_managed_restarts (node_id, parent_id, exited_session)
    WHERE phase != 'closed';

CREATE UNIQUE INDEX azami_managed_restart_placement
    ON azami_managed_restarts (run_id, placement)
    WHERE phase IN ('reserved', 'claimed');

CREATE INDEX azami_managed_restart_holds
    ON azami_managed_restarts (run_id, member_id)
    WHERE phase IN ('reserved', 'claimed');
