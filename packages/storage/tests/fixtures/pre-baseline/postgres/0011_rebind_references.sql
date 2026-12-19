CREATE TABLE azami_rebind_references (
    reference TEXT PRIMARY KEY NOT NULL,
    run_id TEXT NOT NULL,
    member_id TEXT NOT NULL,
    authority TEXT NOT NULL,
    target TEXT,
    expires_ms BIGINT NOT NULL,
    command_id TEXT UNIQUE
);
CREATE INDEX azami_rebind_reference_expiry ON azami_rebind_references (expires_ms, reference) WHERE target IS NOT NULL;
