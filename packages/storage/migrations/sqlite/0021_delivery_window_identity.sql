ALTER TABLE azami_delivery_seats ADD COLUMN window_id TEXT;

-- A new placement must establish its own window identity.
CREATE TRIGGER azami_clear_delivery_window
AFTER UPDATE OF placement_event_id ON azami_delivery_seats
WHEN OLD.placement_event_id <> NEW.placement_event_id
BEGIN
    UPDATE azami_delivery_seats SET window_id = NULL
    WHERE team_id = NEW.team_id AND member_id = NEW.member_id;
END;
