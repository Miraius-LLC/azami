CREATE TABLE azami_worker_registrations (
    node_id TEXT PRIMARY KEY NOT NULL,
    origin TEXT NOT NULL,
    pairing_digest BLOB UNIQUE,
    pairing_expires_at_ms INTEGER NOT NULL,
    worker_digest BLOB UNIQUE,
    revoked INTEGER NOT NULL DEFAULT 0 CHECK (revoked IN (0, 1))
) STRICT;
