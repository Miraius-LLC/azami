ALTER TABLE azami_direct_deliveries ADD COLUMN offer_route TEXT;
ALTER TABLE azami_direct_deliveries ADD COLUMN started_ms INTEGER;
ALTER TABLE azami_direct_deliveries ADD COLUMN input_unknown INTEGER NOT NULL DEFAULT 0;

ALTER TABLE azami_delivery_references ADD COLUMN direct_node TEXT;
ALTER TABLE azami_delivery_references ADD COLUMN direct_window TEXT;
ALTER TABLE azami_delivery_references ADD COLUMN direct_session TEXT;
ALTER TABLE azami_delivery_references ADD COLUMN direct_reference TEXT;
CREATE UNIQUE INDEX azami_direct_references_by_session
    ON azami_delivery_references (delivery_id, direct_node, direct_window, direct_session)
    WHERE direct_reference IS NOT NULL;
