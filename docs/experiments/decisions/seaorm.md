+++
date = "2026-12-07"
area = "Dependency"
title = "SeaORM"
status = "Declined"
experiment = "Approach considered: replace direct SQLx adapters with an ORM. See Storage boundary in `docs/adr/0005-storage-and-speed.md` and the migration checksum comparison in `packages/storage/src/compatibility.rs`."
result = "Performance: not measured."
reason = "Full-text search still uses SQL, generated entities couple models to persistence, and migration checksums depend on SQL files. Revisit if the persistence boundary or search and migration requirements change."
+++
