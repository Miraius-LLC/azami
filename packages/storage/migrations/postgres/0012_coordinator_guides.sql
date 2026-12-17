ALTER TABLE azami_message_notices DROP CONSTRAINT azami_message_notices_command_id_fkey;
ALTER TABLE azami_message_notices ADD FOREIGN KEY (command_id) REFERENCES azami_ledger_command_results (command_id);
ALTER TABLE azami_message_notices ADD COLUMN guide_team_name TEXT;
