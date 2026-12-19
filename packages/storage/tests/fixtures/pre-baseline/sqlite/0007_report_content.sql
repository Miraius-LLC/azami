CREATE TABLE azami_report_content (
    event_sequence INTEGER PRIMARY KEY REFERENCES azami_ledger_events (sequence),
    body TEXT NOT NULL,
    redaction_state TEXT NOT NULL CHECK (redaction_state IN ('screened', 'redacted')),
    retention_class TEXT NOT NULL CHECK (retention_class = 'report')
) STRICT;
