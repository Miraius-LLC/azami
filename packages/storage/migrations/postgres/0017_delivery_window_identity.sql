ALTER TABLE azami_delivery_seats ADD COLUMN window_id TEXT;

-- A new placement must establish its own window identity.
CREATE FUNCTION azami_clear_delivery_window() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    NEW.window_id := NULL;
    RETURN NEW;
END
$$;
CREATE TRIGGER azami_clear_delivery_window
BEFORE UPDATE OF placement_event_id ON azami_delivery_seats
FOR EACH ROW WHEN (OLD.placement_event_id IS DISTINCT FROM NEW.placement_event_id)
EXECUTE FUNCTION azami_clear_delivery_window();
