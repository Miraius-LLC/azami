ALTER TABLE azami_direct_deliveries
    ADD COLUMN event_sequence BIGINT,
    ALTER COLUMN message_sequence DROP NOT NULL,
    DROP CONSTRAINT azami_direct_deliveries_kind_check,
    ADD CONSTRAINT azami_direct_deliveries_body_check CHECK (
        (kind IN ('message', 'non_delivery') AND message_sequence IS NOT NULL AND event_sequence IS NULL)
        OR (kind IN ('report', 'task', 'cancellation', 'non_delivery') AND event_sequence IS NOT NULL AND message_sequence IS NULL)
    ) NOT VALID,
    ADD CONSTRAINT azami_direct_deliveries_event_fk
        FOREIGN KEY (event_sequence) REFERENCES azami_ledger_events (sequence) NOT VALID;
