CREATE TABLE azami_enrollment_control (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    authority BLOB,
    static_worker BLOB,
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
INSERT INTO azami_enrollment_digests (digest)
    SELECT worker_digest FROM azami_worker_registrations WHERE worker_digest IS NOT NULL;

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
