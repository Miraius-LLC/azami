CREATE TABLE azami_worker_registrations (
    node_id TEXT PRIMARY KEY NOT NULL,
    origin TEXT NOT NULL,
    pairing_digest BYTEA UNIQUE,
    pairing_expires_at_ms BIGINT NOT NULL,
    worker_digest BYTEA UNIQUE,
    revoked BOOLEAN NOT NULL DEFAULT FALSE
);
