## 1. Guard the migration entry

- [x] 1.1 Add the marker, target pinning, and locked validation to startup and explicit migration.
- [x] 1.2 Report unrecognized targets and document restoring a backup.

## 2. Verify the boundary

- [x] 2.1 Verify refusal without writes, fresh initialization, restart, and supported migration on SQLite and PostgreSQL.
- [x] 2.2 Verify interrupted SQLite initialization and hot-journal recovery.
- [x] 2.3 Measure the ordinary startup cost.
- [ ] 2.4 Run the workspace check before integrating into develop.
