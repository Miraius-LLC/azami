ALTER TABLE azami_worker_registrations RENAME TO azami_worker_registrations_legacy;

CREATE TABLE azami_worker_registrations (
    node_id TEXT PRIMARY KEY NOT NULL,
    origin TEXT NOT NULL,
    worker_digest BLOB UNIQUE,
    revoked INTEGER NOT NULL DEFAULT 0 CHECK (revoked IN (0, 1)),
    display_name TEXT
) STRICT;

INSERT INTO azami_worker_registrations (node_id, origin, worker_digest, revoked, display_name)
SELECT node_id, origin, worker_digest, revoked, display_name
FROM azami_worker_registrations_legacy;

DROP TABLE azami_worker_registrations_legacy;

ALTER TABLE azami_enrollment_control DROP COLUMN static_worker;
