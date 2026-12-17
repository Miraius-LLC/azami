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
