ALTER TABLE azami_message_preparations ADD COLUMN announcement INTEGER NOT NULL DEFAULT 0;
ALTER TABLE azami_message_preparations ADD COLUMN source_operator TEXT;
ALTER TABLE azami_messages ADD COLUMN announcement INTEGER NOT NULL DEFAULT 0;
ALTER TABLE azami_messages ADD COLUMN source_operator TEXT;
