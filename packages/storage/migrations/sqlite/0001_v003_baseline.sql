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
    transition TEXT NOT NULL,
    actor_kind TEXT,
    actor_operator_id TEXT
) STRICT;

CREATE INDEX azami_ledger_events_run_sequence ON azami_ledger_events (run_id, sequence);

CREATE TABLE azami_ledger_command_results (
    command_id TEXT PRIMARY KEY NOT NULL,
    run_id TEXT NOT NULL,
    first_sequence INTEGER NOT NULL REFERENCES azami_ledger_events (sequence),
    last_sequence INTEGER NOT NULL REFERENCES azami_ledger_events (sequence),
    CHECK (first_sequence <= last_sequence)
) STRICT;

CREATE INDEX azami_ledger_events_command ON azami_ledger_events (command_id)
    WHERE command_id IS NOT NULL;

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

CREATE TABLE azami_worker_registrations (
    node_id TEXT PRIMARY KEY NOT NULL,
    origin TEXT NOT NULL,
    worker_digest BLOB UNIQUE,
    revoked INTEGER NOT NULL DEFAULT 0 CHECK (revoked IN (0, 1)),
    display_name TEXT
) STRICT;

CREATE TABLE azami_report_content (
    event_sequence INTEGER PRIMARY KEY REFERENCES azami_ledger_events (sequence),
    body TEXT NOT NULL,
    redaction_state TEXT NOT NULL CHECK (redaction_state IN ('screened', 'redacted')),
    retention_class TEXT NOT NULL CHECK (retention_class = 'report')
) STRICT;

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

CREATE TABLE azami_message_preparations (
    command_id TEXT PRIMARY KEY NOT NULL,
    source_team TEXT NOT NULL,
    source_member TEXT NOT NULL,
    deadline_ms INTEGER NOT NULL,
    intent TEXT NOT NULL,
    announcement INTEGER NOT NULL DEFAULT 0,
    source_operator TEXT
) STRICT;
CREATE INDEX azami_message_preparations_source ON azami_message_preparations (source_team, source_member);
CREATE INDEX azami_message_preparations_deadline ON azami_message_preparations (deadline_ms, command_id);

CREATE TABLE azami_messages (
    sequence INTEGER PRIMARY KEY NOT NULL REFERENCES azami_ledger_events (sequence),
    command_id TEXT UNIQUE NOT NULL REFERENCES azami_ledger_command_results (command_id),
    source_team TEXT NOT NULL,
    source_member TEXT NOT NULL,
    recipient_team TEXT NOT NULL,
    recipient_member TEXT NOT NULL,
    accepted_ms INTEGER NOT NULL,
    expires_ms INTEGER NOT NULL,
    body_swept INTEGER NOT NULL DEFAULT 0 CHECK (body_swept IN (0, 1)),
    schema_version INTEGER NOT NULL CHECK (schema_version = 1),
    intent TEXT NOT NULL,
    announcement INTEGER NOT NULL DEFAULT 0,
    source_operator TEXT
) STRICT;
CREATE INDEX azami_messages_inbox ON azami_messages (recipient_team, recipient_member, sequence DESC);
CREATE INDEX azami_messages_source_rate ON azami_messages (source_team, source_member, accepted_ms DESC);
CREATE INDEX azami_messages_recipient_rate ON azami_messages (recipient_team, recipient_member, accepted_ms DESC);
CREATE INDEX azami_messages_pending_expiry ON azami_messages (expires_ms, sequence) WHERE body_swept = 0;

CREATE TABLE azami_message_bodies (
    sequence INTEGER PRIMARY KEY NOT NULL REFERENCES azami_messages (sequence),
    body BLOB NOT NULL
) STRICT;

CREATE TABLE azami_message_body_usage (
    team TEXT NOT NULL,
    member TEXT NOT NULL,
    bytes INTEGER NOT NULL CHECK (bytes >= 0),
    PRIMARY KEY (team, member)
) STRICT;
INSERT INTO azami_message_body_usage (team, member, bytes) VALUES ('', '', 0);

CREATE TABLE azami_message_notices (
    command_id TEXT PRIMARY KEY NOT NULL REFERENCES azami_ledger_command_results (command_id),
    delivery_id TEXT UNIQUE NOT NULL,
    team_id TEXT NOT NULL,
    member_id TEXT NOT NULL,
    node_id TEXT NOT NULL,
    deadline_ms BIGINT NOT NULL,
    guide_team_name TEXT,
    state TEXT NOT NULL CHECK (state IN ('pending', 'skipped_capacity', 'admitted', 'expired', 'suppressed'))
);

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

CREATE INDEX azami_ledger_events_task_reference
    ON azami_ledger_events (assignment_id COLLATE BINARY, run_id)
    WHERE event_type = 'assignment_issued' AND assignment_id IS NOT NULL;

CREATE TABLE azami_delivery_references (
    digest BLOB PRIMARY KEY NOT NULL,
    delivery_id TEXT NOT NULL,
    bind_command_id TEXT NOT NULL,
    direct_node TEXT,
    direct_window TEXT,
    direct_session TEXT,
    direct_reference TEXT
) STRICT;

CREATE TABLE azami_rebind_references (
    reference TEXT PRIMARY KEY NOT NULL,
    run_id TEXT NOT NULL,
    member_id TEXT NOT NULL,
    authority TEXT NOT NULL,
    target TEXT,
    expires_ms INTEGER NOT NULL,
    command_id TEXT UNIQUE
) STRICT;
CREATE INDEX azami_rebind_reference_expiry ON azami_rebind_references (expires_ms, reference) WHERE target IS NOT NULL;

CREATE INDEX azami_message_notices_pending ON azami_message_notices (node_id, deadline_ms, delivery_id)
    WHERE state = 'pending';

CREATE TABLE azami_continuation_lineages (
    node_id TEXT NOT NULL,
    lineage_id TEXT NOT NULL,
    head_pane TEXT NOT NULL,
    head_session TEXT NOT NULL,
    generation TEXT NOT NULL,
    use_order BIGINT NOT NULL,
    placements TEXT,
    PRIMARY KEY (node_id, lineage_id)
);

CREATE TABLE azami_continuation_branches (
    node_id TEXT NOT NULL,
    pane_id TEXT NOT NULL,
    session_id TEXT NOT NULL,
    launch TEXT NOT NULL,
    transcript TEXT NOT NULL,
    lineage_id TEXT NOT NULL,
    PRIMARY KEY (node_id, pane_id, session_id)
);

CREATE TABLE azami_continuation_uses (
    node_id TEXT NOT NULL,
    prompt_id TEXT NOT NULL,
    intent TEXT NOT NULL,
    outcome TEXT NOT NULL,
    PRIMARY KEY (node_id, prompt_id)
);

CREATE TABLE azami_continuation_notices (
    command_id TEXT PRIMARY KEY NOT NULL,
    delivery_id TEXT UNIQUE NOT NULL,
    team_id TEXT NOT NULL,
    member_id TEXT NOT NULL,
    node_id TEXT NOT NULL,
    deadline_ms BIGINT NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('pending', 'admitted', 'expired', 'suppressed')),
    affected_member TEXT NOT NULL,
    moved BOOLEAN NOT NULL
);
CREATE INDEX azami_continuation_notices_pending
    ON azami_continuation_notices (node_id, deadline_ms, delivery_id) WHERE state = 'pending';

CREATE TABLE azami_enrollment_control (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    authority BLOB,
    code_key BLOB,
    recovery INTEGER NOT NULL DEFAULT 0 CHECK (recovery BETWEEN 0 AND 2)
) STRICT;
INSERT INTO azami_enrollment_control (singleton) VALUES (1);

CREATE TABLE azami_enrollment_retired_static (
    id BLOB PRIMARY KEY NOT NULL
) STRICT;

CREATE TABLE azami_enrollment_attempts (
    id TEXT PRIMARY KEY NOT NULL,
    origin TEXT NOT NULL,
    start_id TEXT NOT NULL,
    source TEXT NOT NULL,
    replacement_node TEXT,
    code_key_id BLOB NOT NULL,
    code_index BLOB UNIQUE,
    requester_digest BLOB NOT NULL,
    state INTEGER NOT NULL,
    expires_at_ms INTEGER NOT NULL,
    record TEXT NOT NULL,
    UNIQUE (origin, start_id)
) STRICT;
CREATE INDEX azami_enrollment_attempts_by_state ON azami_enrollment_attempts (state, expires_at_ms);

CREATE TABLE azami_enrollment_digests (
    digest BLOB PRIMARY KEY NOT NULL,
    attempt_id TEXT REFERENCES azami_enrollment_attempts(id)
) STRICT;
CREATE INDEX azami_enrollment_digests_by_attempt ON azami_enrollment_digests (attempt_id);

CREATE TABLE azami_enrollment_clients (
    credential_id TEXT PRIMARY KEY NOT NULL,
    origin TEXT NOT NULL,
    digest BLOB NOT NULL UNIQUE REFERENCES azami_enrollment_digests(digest),
    revoked INTEGER NOT NULL DEFAULT 0 CHECK (revoked IN (0, 1))
) STRICT;

CREATE TABLE azami_enrollment_budget (
    kind TEXT NOT NULL,
    subject TEXT NOT NULL,
    occurred_at_ms INTEGER NOT NULL
) STRICT;
CREATE INDEX azami_enrollment_budget_by_kind ON azami_enrollment_budget (kind, occurred_at_ms);
CREATE INDEX azami_enrollment_budget_by_time ON azami_enrollment_budget (occurred_at_ms);

CREATE TABLE azami_delivery_seats (
    team_id TEXT NOT NULL,
    member_id TEXT NOT NULL,
    node_id TEXT NOT NULL,
    pane_id TEXT NOT NULL,
    session_id TEXT NOT NULL,
    placement_event_id TEXT NOT NULL,
    window_id TEXT,
    PRIMARY KEY (team_id, member_id)
) STRICT;
CREATE INDEX azami_delivery_seats_by_node ON azami_delivery_seats (node_id, pane_id);

CREATE TRIGGER azami_project_delivery_seat
AFTER INSERT ON azami_ledger_events
WHEN NEW.event_type IN ('member_seated_with_actor', 'member_unseated', 'member_reseated',
                        'member_transferred', 'member_rebound', 'run_ended')
BEGIN
    DELETE FROM azami_delivery_seats
    WHERE team_id = NEW.run_id
      AND (NEW.event_type = 'run_ended'
           OR member_id = NEW.transition -> 'member_unseated' ->> 'member'
           OR member_id = NEW.transition -> 'member_transferred' ->> 'outgoing');

    INSERT INTO azami_delivery_seats (team_id, member_id, node_id, pane_id, session_id, placement_event_id)
    SELECT NEW.run_id,
           COALESCE(NEW.transition -> 'member_transferred' ->> 'successor',
                    NEW.transition -> NEW.event_type ->> 'member'),
           NEW.transition -> NEW.event_type -> 'binding' ->> 'node_id',
           NEW.transition -> NEW.event_type -> 'binding' ->> 'pane_id',
           NEW.transition -> NEW.event_type -> 'binding' ->> 'session_id', NEW.event_id
    WHERE NEW.event_type IN ('member_seated_with_actor', 'member_reseated', 'member_transferred', 'member_rebound')
    ON CONFLICT (team_id, member_id) DO UPDATE
    SET node_id = excluded.node_id, pane_id = excluded.pane_id,
        session_id = excluded.session_id, placement_event_id = excluded.placement_event_id;
END;

-- A new placement must establish its own window identity.
CREATE TRIGGER azami_clear_delivery_window
AFTER UPDATE OF placement_event_id ON azami_delivery_seats
WHEN OLD.placement_event_id <> NEW.placement_event_id
BEGIN
    UPDATE azami_delivery_seats SET window_id = NULL
    WHERE team_id = NEW.team_id AND member_id = NEW.member_id;
END;

CREATE UNIQUE INDEX azami_direct_references_by_session
    ON azami_delivery_references (delivery_id, direct_node, direct_window, direct_session)
    WHERE direct_reference IS NOT NULL;

CREATE TABLE azami_direct_deliveries (
    delivery_id TEXT PRIMARY KEY NOT NULL,
    kind TEXT NOT NULL,
    team_id TEXT NOT NULL,
    member_id TEXT NOT NULL,
    message_sequence INTEGER REFERENCES azami_messages (sequence),
    state TEXT NOT NULL DEFAULT 'waiting' CHECK (state IN ('waiting', 'handed_off')),
    reason TEXT,
    outcome_ms INTEGER,
    notice_body TEXT,
    offer_route TEXT,
    started_ms INTEGER,
    input_unknown INTEGER NOT NULL DEFAULT 0,
    event_sequence INTEGER REFERENCES azami_ledger_events (sequence),
    CHECK (
        (kind IN ('message', 'non_delivery') AND message_sequence IS NOT NULL AND event_sequence IS NULL)
        OR (kind IN ('report', 'task', 'cancellation', 'non_delivery') AND event_sequence IS NOT NULL AND message_sequence IS NULL)
    )
) STRICT;
CREATE INDEX azami_direct_deliveries_waiting ON azami_direct_deliveries (team_id, member_id, message_sequence)
    WHERE state = 'waiting';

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
