CREATE TABLE azami_enrollment_control (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    authority BYTEA,
    static_worker BYTEA,
    code_key BYTEA,
    recovery INTEGER NOT NULL DEFAULT 0 CHECK (recovery BETWEEN 0 AND 2)
);
INSERT INTO azami_enrollment_control (singleton) VALUES (1);

CREATE TABLE azami_enrollment_retired_static (
    id BYTEA PRIMARY KEY NOT NULL
);

CREATE TABLE azami_enrollment_attempts (
    id TEXT PRIMARY KEY NOT NULL,
    origin TEXT NOT NULL,
    start_id TEXT NOT NULL,
    source TEXT NOT NULL,
    replacement_node TEXT,
    code_key_id BYTEA NOT NULL,
    code_index BYTEA UNIQUE,
    requester_digest BYTEA NOT NULL,
    state INTEGER NOT NULL,
    expires_at_ms BIGINT NOT NULL,
    record TEXT NOT NULL,
    UNIQUE (origin, start_id)
);
CREATE INDEX azami_enrollment_attempts_by_state ON azami_enrollment_attempts (state, expires_at_ms);

CREATE TABLE azami_enrollment_digests (
    digest BYTEA PRIMARY KEY NOT NULL,
    attempt_id TEXT REFERENCES azami_enrollment_attempts(id)
);
CREATE INDEX azami_enrollment_digests_by_attempt ON azami_enrollment_digests (attempt_id);
INSERT INTO azami_enrollment_digests (digest)
    SELECT worker_digest FROM azami_worker_registrations WHERE worker_digest IS NOT NULL;

CREATE TABLE azami_enrollment_clients (
    credential_id TEXT PRIMARY KEY NOT NULL,
    origin TEXT NOT NULL,
    digest BYTEA NOT NULL UNIQUE REFERENCES azami_enrollment_digests(digest),
    revoked BOOLEAN NOT NULL DEFAULT FALSE
);

CREATE TABLE azami_enrollment_budget (
    kind TEXT NOT NULL,
    subject TEXT NOT NULL,
    occurred_at_ms BIGINT NOT NULL
);
CREATE INDEX azami_enrollment_budget_by_kind ON azami_enrollment_budget (kind, occurred_at_ms);
CREATE INDEX azami_enrollment_budget_by_time ON azami_enrollment_budget (occurred_at_ms);
