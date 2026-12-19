ALTER TABLE azami_worker_registrations
    DROP COLUMN pairing_digest,
    DROP COLUMN pairing_expires_at_ms;

ALTER TABLE azami_enrollment_control DROP COLUMN static_worker;
